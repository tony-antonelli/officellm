import { DurableObject } from 'cloudflare:workers';
import type { Bindings } from './env';

type Role = 'new' | 'host' | 'control';
type Seat = { role: Role };
type Room = { host: string; pass: string; phone: string | null };

const LIFE_MS = 12 * 60 * 60 * 1000;
const MAX_SOCKETS = 8;
const MAX_HELLO = 400;
const MAX_HOST = 4 * 1024 * 1024;
const MAX_COMMAND = 200;
const COMMANDS = new Set(['next', 'prev', 'sync']);
const PHONE = /^[A-Za-z0-9_-]{8,64}$/;

export const CLOSE = { denied: 4001, ended: 4008, taken: 4009, replaced: 4010 } as const;

export class RemoteRoom extends DurableObject<Bindings> {
  constructor(ctx: DurableObjectState, env: Bindings) {
    super(ctx, env);
    this.ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair('ping', 'pong'));
  }

  async fetch(req: Request): Promise<Response> {
    const url = new URL(req.url);
    const room = await this.ctx.storage.get<Room>('room');
    if (url.pathname === '/create' && req.method === 'POST') {
      if (room) return new Response('exists', { status: 409 });
      const { host, pass } = (await req.json()) as { host: string; pass: string };
      await this.ctx.storage.put('room', { host, pass, phone: null } satisfies Room);
      await this.ctx.storage.setAlarm(Date.now() + LIFE_MS);
      return new Response(null, { status: 204 });
    }
    const [client, server] = Object.values(new WebSocketPair());
    if (!room) {
      server.accept();
      server.close(CLOSE.ended, 'ended');
      return new Response(null, { status: 101, webSocket: client });
    }
    if (this.seats().length >= MAX_SOCKETS) return Response.json({ error: 'busy' }, { status: 429 });
    this.ctx.acceptWebSocket(server);
    server.serializeAttachment({ role: 'new' } satisfies Seat);
    return new Response(null, { status: 101, webSocket: client });
  }

  async webSocketMessage(ws: WebSocket, message: string | ArrayBuffer) {
    if (typeof message !== 'string') return;
    const { role } = ws.deserializeAttachment() as Seat;
    if (role === 'new') return this.hello(ws, message);
    if (role === 'host') {
      if (message === '{"type":"bye"}') return this.end();
      if (message.length <= MAX_HOST) this.send('control', message);
      return;
    }
    if (message.length > MAX_COMMAND) return;
    const type = this.read(message)?.type;
    if (typeof type === 'string' && COMMANDS.has(type)) this.send('host', JSON.stringify({ type }));
  }

  async webSocketClose(ws: WebSocket, code: number) {
    try {
      ws.close(code === 1005 || code === 1006 ? 1000 : code, 'bye');
    } catch {}
    this.left(ws);
  }

  async webSocketError(ws: WebSocket) {
    this.left(ws);
  }

  async alarm() {
    await this.end();
  }

  private async hello(ws: WebSocket, message: string) {
    const msg = message.length <= MAX_HELLO ? this.read(message) : null;
    const room = await this.ctx.storage.get<Room>('room');
    const deny = (code: number, why: string) => ws.close(code, why);
    if (!room) return deny(CLOSE.ended, 'ended');
    if (msg?.type !== 'hello') return deny(CLOSE.denied, 'denied');
    if (msg.secret === room.host) {
      this.seat(ws, 'host');
      ws.send(JSON.stringify({ type: 'ready', control: this.seats('control').length > 0 }));
      this.send('control', JSON.stringify({ type: 'host', on: true }));
      return;
    }
    if (msg.secret !== room.pass || typeof msg.phone !== 'string' || !PHONE.test(msg.phone)) return deny(CLOSE.denied, 'denied');
    if (room.phone && room.phone !== msg.phone) return deny(CLOSE.taken, 'taken');
    if (!room.phone) await this.ctx.storage.put('room', { ...room, phone: msg.phone } satisfies Room);
    this.seat(ws, 'control');
    ws.send(JSON.stringify({ type: 'ready', host: this.seats('host').length > 0 }));
    this.send('host', JSON.stringify({ type: 'control', on: true }));
  }

  private seat(ws: WebSocket, role: Role) {
    for (const old of this.seats(role)) {
      old.serializeAttachment({ role: 'new' } satisfies Seat);
      old.close(CLOSE.replaced, 'replaced');
    }
    ws.serializeAttachment({ role } satisfies Seat);
  }

  private left(ws: WebSocket) {
    const { role } = ws.deserializeAttachment() as Seat;
    if (role === 'new' || this.seats(role, ws).length) return;
    if (role === 'control') this.send('host', JSON.stringify({ type: 'control', on: false }));
    else this.send('control', JSON.stringify({ type: 'host', on: false }));
  }

  private async end() {
    for (const ws of this.ctx.getWebSockets()) {
      ws.serializeAttachment({ role: 'new' } satisfies Seat);
      try {
        ws.close(CLOSE.ended, 'ended');
      } catch {}
    }
    await this.ctx.storage.deleteAlarm();
    await this.ctx.storage.deleteAll();
  }

  private seats(role?: Role, except?: WebSocket) {
    return this.ctx.getWebSockets().filter((s) =>
      s !== except && s.readyState === WebSocket.OPEN && (!role || (s.deserializeAttachment() as Seat).role === role));
  }

  private send(role: Role, text: string) {
    for (const ws of this.seats(role)) {
      try {
        ws.send(text);
      } catch {}
    }
  }

  private read(text: string): Record<string, unknown> | null {
    try {
      const v = JSON.parse(text);
      return v && typeof v === 'object' ? v : null;
    } catch {
      return null;
    }
  }
}
