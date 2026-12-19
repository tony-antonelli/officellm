import { DurableObject } from 'cloudflare:workers';
import type { Bindings } from './env';

export type DeviceSeat = { role: 'device'; id: string; name: string; os: string; session: string };
export type PhoneSeat = { role: 'phone'; id: string; session: string };
type Seat = (DeviceSeat | PhoneSeat | { role: 'gone' }) & { since?: number };
type Device = { id: string; name: string; os: string; enabled: boolean; seen: number };
type Message = { type?: unknown; to?: unknown; id?: unknown; body?: unknown };

const MAX_DEVICES = 20;
const MAX_PHONES = 10;
const MAX_FROM_PHONE = 100 * 1024;
const MAX_FROM_DEVICE = 1024 * 1024;
const STALE_MS = 60_000;
const SWEEP_MS = 30_000;

export const DEVICE_CLOSE = { off: 1000, signedOut: 4003, full: 4009, replaced: 4010, stale: 4011 } as const;

export class DeviceHub extends DurableObject<Bindings> {
  constructor(ctx: DurableObjectState, env: Bindings) {
    super(ctx, env);
    this.ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair('ping', 'pong'));
  }

  async fetch(req: Request): Promise<Response> {
    const url = new URL(req.url);
    if (url.pathname === '/kick' && req.method === 'POST') {
      const session = url.searchParams.get('session');
      for (const ws of this.open()) {
        const seat = this.seat(ws);
        if (seat.role !== 'gone' && (!session || seat.session === session)) await this.drop(ws, DEVICE_CLOSE.signedOut, 'signed out');
      }
      if (!session) {
        await this.ctx.storage.deleteAlarm();
        await this.ctx.storage.deleteAll();
      }
      return new Response(null, { status: 204 });
    }
    const seat = JSON.parse(decodeURIComponent(req.headers.get('x-seat') ?? 'null')) as DeviceSeat | PhoneSeat | null;
    if (!seat) return new Response('missing seat', { status: 400 });
    const [client, server] = Object.values(new WebSocketPair());
    if (seat.role === 'phone' && this.open('phone').length >= MAX_PHONES) {
      server.accept();
      server.close(DEVICE_CLOSE.full, 'full');
      return new Response(null, { status: 101, webSocket: client });
    }
    this.ctx.acceptWebSocket(server);
    server.serializeAttachment({ ...seat, since: Date.now() } satisfies Seat);
    if (seat.role === 'device') {
      for (const ws of this.open('device')) {
        if (ws !== server && (this.seat(ws) as DeviceSeat).id === seat.id) this.retire(ws, DEVICE_CLOSE.replaced, 'replaced');
      }
      await this.remember({ id: seat.id, name: seat.name, os: seat.os, enabled: true, seen: Date.now() });
      this.send(server, { type: 'ready', web: (this.env.WEB_URL ?? '').replace(/\/+$/, '') });
      await this.announce();
    } else {
      this.send(server, { type: 'devices', devices: await this.list() });
    }
    await this.watch();
    return new Response(null, { status: 101, webSocket: client });
  }

  async webSocketMessage(ws: WebSocket, raw: string | ArrayBuffer) {
    if (typeof raw !== 'string') return;
    const seat = this.seat(ws);
    if (seat.role === 'gone' || raw.length > (seat.role === 'phone' ? MAX_FROM_PHONE : MAX_FROM_DEVICE)) return;
    let msg: Message;
    try {
      msg = JSON.parse(raw);
    } catch {
      return;
    }
    if (!msg || typeof msg !== 'object') return;
    if (msg.type === 'msg' && typeof msg.to === 'string') {
      const target = this.open(seat.role === 'phone' ? 'device' : 'phone').find((s) => (this.seat(s) as DeviceSeat | PhoneSeat).id === msg.to);
      if (target) this.send(target, { type: 'msg', from: seat.id, body: msg.body });
      else this.send(ws, { type: 'missing', id: msg.to });
      return;
    }
    if (seat.role === 'device' && msg.type === 'off') {
      const saved = (await this.saved())[seat.id];
      if (saved) await this.remember({ ...saved, enabled: false, seen: Date.now() });
      await this.drop(ws, DEVICE_CLOSE.off, 'off');
      return;
    }
    if (seat.role === 'phone' && msg.type === 'forget' && typeof msg.id === 'string') {
      const all = await this.saved();
      if (!all[msg.id] || this.online(msg.id)) return;
      delete all[msg.id];
      await this.ctx.storage.put('devices', all);
      await this.announce();
    }
  }

  async webSocketClose(ws: WebSocket, code: number) {
    try {
      ws.close(code === 1005 || code === 1006 ? 1000 : code, 'bye');
    } catch {}
    await this.left(ws);
  }

  async webSocketError(ws: WebSocket) {
    await this.left(ws);
  }

  async alarm() {
    for (const ws of this.open('device')) if (this.stale(ws)) await this.drop(ws, DEVICE_CLOSE.stale, 'stale');
    await this.watch();
  }

  private async drop(ws: WebSocket, code: number, why: string) {
    await this.left(ws);
    try {
      ws.close(code, why);
    } catch {}
  }

  private retire(ws: WebSocket, code: number, why: string) {
    ws.serializeAttachment({ role: 'gone' } satisfies Seat);
    try {
      ws.close(code, why);
    } catch {}
  }

  private async left(ws: WebSocket) {
    const seat = this.seat(ws);
    if (seat.role === 'gone') return;
    ws.serializeAttachment({ role: 'gone' } satisfies Seat);
    if (seat.role === 'phone') {
      for (const d of this.open('device')) this.send(d, { type: 'left', id: seat.id });
      return;
    }
    const saved = (await this.saved())[seat.id];
    if (saved) await this.remember({ ...saved, seen: Date.now() });
    await this.announce();
  }

  private async watch() {
    if (!this.open('device').length) return;
    if ((await this.ctx.storage.getAlarm()) === null) await this.ctx.storage.setAlarm(Date.now() + SWEEP_MS);
  }

  private stale(ws: WebSocket) {
    const heard = this.ctx.getWebSocketAutoResponseTimestamp(ws)?.getTime() ?? 0;
    return Date.now() - Math.max(heard, this.seat(ws).since ?? 0) > STALE_MS;
  }

  private online(id: string) {
    return this.open('device').some((ws) => (this.seat(ws) as DeviceSeat).id === id && !this.stale(ws));
  }

  private async saved() {
    return (await this.ctx.storage.get<Record<string, Device>>('devices')) ?? {};
  }

  private async remember(d: Device) {
    const all = await this.saved();
    all[d.id] = d;
    const extra = Object.values(all).filter((x) => x.id !== d.id && !this.online(x.id)).sort((a, b) => a.seen - b.seen);
    while (Object.keys(all).length > MAX_DEVICES && extra.length) delete all[extra.shift()!.id];
    await this.ctx.storage.put('devices', all);
  }

  private async list() {
    return Object.values(await this.saved())
      .map((d) => ({ ...d, online: this.online(d.id) }))
      .sort((a, b) => Number(b.online) - Number(a.online) || b.seen - a.seen);
  }

  private async announce() {
    const devices = await this.list();
    for (const ws of this.open('phone')) this.send(ws, { type: 'devices', devices });
  }

  private seat(ws: WebSocket) {
    return ws.deserializeAttachment() as Seat;
  }

  private open(role?: 'device' | 'phone') {
    return this.ctx.getWebSockets().filter((ws) => ws.readyState === WebSocket.OPEN && this.seat(ws).role !== 'gone' && (!role || this.seat(ws).role === role));
  }

  private send(ws: WebSocket, msg: unknown) {
    try {
      ws.send(JSON.stringify(msg));
    } catch {}
  }
}

const hub = (env: Bindings, user: string) => env.DEVICES.get(env.DEVICES.idFromName(user));

export const joinDevices = (env: Bindings, user: string, seat: DeviceSeat | PhoneSeat) =>
  hub(env, user).fetch('https://devices/join', { headers: { upgrade: 'websocket', 'x-seat': encodeURIComponent(JSON.stringify(seat)) } });

export const kickDevices = (env: Bindings, user: string, session?: string) =>
  hub(env, user).fetch(`https://devices/kick${session ? `?session=${session}` : ''}`, { method: 'POST' });
