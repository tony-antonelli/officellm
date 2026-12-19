export type HostPhase = 'waiting' | 'on' | 'lost' | 'error';
export type HostRoom = { host: string; socket: string };
export type HostEvents = { phase: (p: HostPhase) => void; join: () => void; next: () => void; prev: () => void };

const BEAT = 10_000;
const SILENT = 30_000;
const STOP = new Set([4001, 4008, 4010]);

export function connectHost(room: HostRoom, on: HostEvents) {
  let socket: WebSocket | null = null;
  let joined = false;
  let over = false;
  let timer = 0;
  let wait = 500;

  const connect = () => {
    if (over) return;
    const ws = new WebSocket(room.socket);
    let heard = Date.now();
    let gone = false;
    const beat = window.setInterval(() => {
      if (ws.readyState !== WebSocket.OPEN) return;
      if (Date.now() - heard > SILENT) ws.close();
      else ws.send('ping');
    }, BEAT);
    socket = ws;
    ws.onopen = () => ws.send(JSON.stringify({ type: 'hello', secret: room.host }));
    ws.onclose = (e) => {
      if (gone) return;
      gone = true;
      window.clearInterval(beat);
      if (socket === ws) { socket = null; joined = false; }
      if (over) return;
      if (STOP.has(e.code)) { on.phase('error'); return; }
      on.phase('lost');
      timer = window.setTimeout(connect, wait);
      wait = Math.min(wait * 2, 8000);
    };
    ws.onmessage = (e) => {
      heard = Date.now();
      if (over || typeof e.data !== 'string' || e.data === 'pong') return;
      const m = JSON.parse(e.data) as { type: string; control?: boolean; on?: boolean };
      if (m.type === 'ready' || m.type === 'control') {
        wait = 500;
        joined = m.type === 'ready' ? !!m.control : !!m.on;
        on.phase(joined ? 'on' : 'waiting');
        if (joined) on.join();
      } else if (m.type === 'next') on.next();
      else if (m.type === 'prev') on.prev();
      else if (m.type === 'sync') on.join();
    };
  };
  connect();

  return {
    joined: () => joined,
    send: (m: unknown) => { if (joined && socket?.readyState === WebSocket.OPEN) socket.send(JSON.stringify(m)); },
    close: () => {
      over = true;
      window.clearTimeout(timer);
      const ws = socket;
      socket = null;
      joined = false;
      if (ws?.readyState === WebSocket.OPEN) ws.send(JSON.stringify({ type: 'bye' }));
      ws?.close();
    },
  };
}

export type Host = ReturnType<typeof connectHost>;
