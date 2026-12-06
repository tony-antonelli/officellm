import { DurableObject } from 'cloudflare:workers';
import type { Bindings } from './env';

export type Peer = { id: string; name: string; avatarUrl: string | null; device: string; file: string | null; line: number; page: number; since: number };

const MAX_FILE = 300;
const MAX_LINE = 1_000_000;
const MAX_PAGE = 100_000;

export class ProjectRoom extends DurableObject<Bindings> {
  constructor(ctx: DurableObjectState, env: Bindings) {
    super(ctx, env);
    this.ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair('ping', 'pong'));
  }

  async fetch(req: Request): Promise<Response> {
    const url = new URL(req.url);
    if (url.pathname === '/notify' && req.method === 'POST') {
      this.broadcast(await req.text());
      return new Response(null, { status: 204 });
    }
    if (url.pathname === '/kick' && req.method === 'POST') {
      const user = url.searchParams.get('user') ?? '';
      for (const ws of this.ctx.getWebSockets(user)) ws.close(4003, 'removed');
      this.presence();
      return new Response(null, { status: 204 });
    }
    if (req.headers.get('upgrade')?.toLowerCase() !== 'websocket') return new Response('expected websocket', { status: 426 });
    const raw = req.headers.get('x-room-peer');
    if (!raw) return new Response('missing peer', { status: 400 });
    const peer = JSON.parse(raw) as Peer;
    const pair = new WebSocketPair();
    const [client, server] = Object.values(pair);
    this.ctx.acceptWebSocket(server, [peer.id]);
    server.serializeAttachment({ ...peer, file: null, line: 0, page: 0, since: Date.now() } satisfies Peer);
    this.presence();
    return new Response(null, { status: 101, webSocket: client });
  }

  async webSocketMessage(ws: WebSocket, message: string | ArrayBuffer) {
    if (typeof message !== 'string') return;
    let msg: { type?: unknown; file?: unknown; line?: unknown; page?: unknown };
    try {
      msg = JSON.parse(message);
    } catch {
      return;
    }
    if (msg.type !== 'focus') return;
    const peer = ws.deserializeAttachment() as Peer;
    const file = typeof msg.file === 'string' && msg.file.length <= MAX_FILE ? msg.file : null;
    const line = Number.isInteger(msg.line) && (msg.line as number) > 0 && (msg.line as number) <= MAX_LINE ? (msg.line as number) : 0;
    const page = Number.isInteger(msg.page) && (msg.page as number) > 0 && (msg.page as number) <= MAX_PAGE ? (msg.page as number) : 0;
    if (peer.file === file && peer.line === line && (peer.page ?? 0) === page) return;
    ws.serializeAttachment({ ...peer, file, line, page });
    this.presence();
  }

  async webSocketClose(ws: WebSocket, code: number) {
    try {
      ws.close(code === 1005 ? 1000 : code, 'bye');
    } catch {}
    this.presence(ws);
  }

  async webSocketError(ws: WebSocket) {
    this.presence(ws);
  }

  private open(except?: WebSocket) {
    return this.ctx.getWebSockets().filter((s) => s !== except && s.readyState === WebSocket.OPEN);
  }

  private broadcast(text: string, except?: WebSocket) {
    for (const ws of this.open(except)) {
      try {
        ws.send(text);
      } catch {}
    }
  }

  private presence(except?: WebSocket) {
    const people = this.open(except).map((s) => s.deserializeAttachment() as Peer);
    this.broadcast(JSON.stringify({ type: 'presence', people }), except);
  }
}
