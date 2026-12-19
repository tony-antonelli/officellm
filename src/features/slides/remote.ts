import { useCallback, useEffect, useRef, useState } from 'react';
import runtimeCss from '../../../resources/slides/runtime.css?raw';
import { remoteApi, type RemoteRoom } from '../../shared/api/client';
import { rewriteRefs } from './assets';
import { pathOf, atPath } from './canvas';
import { assetLink, SLIDE_H, SLIDE_W, type DeckData, type Slide } from './deck';
import { motion } from './motion';

export type RemotePhase = 'off' | 'opening' | 'waiting' | 'on' | 'lost' | 'signin' | 'error';
export type RemoteView = { at: number; step: number; steps: number; black: boolean };

const KEEP = 150 * 1024;
const WIDE = 1280;
const FONT = 400 * 1024;
const LIMIT = 3 * 1024 * 1024;
const BEAT = 10_000;
const SILENT = 30_000;
const STOP = new Set([4001, 4008, 4010]);

const dataUrl = (b: Blob) => new Promise<string>((resolve, reject) => {
  const r = new FileReader();
  r.onload = () => resolve(String(r.result));
  r.onerror = () => reject(r.error);
  r.readAsDataURL(b);
});

function pixels(url: string) {
  return new Promise<HTMLImageElement>((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error('image'));
    img.src = url;
  });
}

async function shrink(blob: Blob): Promise<string> {
  if (blob.size <= KEEP) return dataUrl(blob);
  const url = URL.createObjectURL(blob);
  try {
    const img = await pixels(url);
    const k = Math.min(1, WIDE / (img.naturalWidth || WIDE));
    const canvas = document.createElement('canvas');
    canvas.width = Math.max(1, Math.round((img.naturalWidth || WIDE) * k));
    canvas.height = Math.max(1, Math.round((img.naturalHeight || WIDE) * k));
    const ctx = canvas.getContext('2d', { willReadFrequently: true })!;
    ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
    const px = ctx.getImageData(0, 0, canvas.width, canvas.height).data;
    let clear = false;
    for (let i = 3; i < px.length; i += 64) if (px[i] < 250) { clear = true; break; }
    return clear ? canvas.toDataURL('image/png') : canvas.toDataURL('image/jpeg', 0.8);
  } finally {
    URL.revokeObjectURL(url);
  }
}

const packed = new Map<string, Promise<string>>();
const PACKED_MAX = 60;

function pack(file: string, link: string): Promise<string> {
  const hit = packed.get(link);
  if (hit) return hit;
  const made = fetch(link).then(async (r) => {
    if (!r.ok) return '';
    const blob = await r.blob();
    if (/\.(woff2?|ttf|otf)$/i.test(file)) return blob.size <= FONT ? dataUrl(blob) : '';
    if (!/\.(png|jpe?g|gif|svg|webp|avif)$/i.test(file)) return '';
    const type = blob.type.startsWith('image/') ? blob.type : /\.svg$/i.test(file) ? 'image/svg+xml' : 'image/png';
    return shrink(new Blob([blob], { type }));
  }).catch(() => '');
  packed.set(link, made);
  if (packed.size > PACKED_MAX) packed.delete(packed.keys().next().value!);
  return made;
}

async function inline(text: string, dir: string, data: DeckData) {
  const links = new Map<string, string>();
  rewriteRefs(text, (file, ref) => { links.set(file, assetLink(file, dir, data.assets)); return ref; });
  const ready = new Map(await Promise.all([...links].map(async ([file, link]) => [file, await pack(file, link)] as const)));
  let room = LIMIT - text.length;
  for (const [file, url] of ready) {
    if (url.length > room) ready.set(file, '');
    else room -= url.length;
  }
  return rewriteRefs(text, (file) => ready.get(file) || 'data:,');
}

export function remoteSlide(html: string) {
  const doc = new DOMParser().parseFromString(`<!doctype html><html><head></head><body>${html}</body></html>`, 'text/html');
  const root = doc.querySelector('.slide');
  if (root) motion.plan(root).steps.forEach((g, i) => atPath(doc.body, pathOf(g[0]))?.setAttribute('data-ol-at', String(i)));
  doc.querySelectorAll('.notes, script, iframe, object, embed').forEach((el) => el.remove());
  return doc.body.innerHTML;
}

export function useRemote({ active, data, dir, slides, view, onNext, onPrev }: {
  active: boolean; data: DeckData; dir: string; slides: Slide[]; view: RemoteView; onNext: () => void; onPrev: () => void;
}) {
  const [phase, setPhase] = useState<RemotePhase>('off');
  const [url, setUrl] = useState('');
  const [round, setRound] = useState(0);
  const socket = useRef<WebSocket | null>(null);
  const joined = useRef(false);
  const job = useRef(0);
  const now = useRef({ data, dir, slides, view, onNext, onPrev });
  now.current = { data, dir, slides, view, onNext, onPrev };

  const send = useCallback((m: unknown) => {
    if (joined.current && socket.current?.readyState === WebSocket.OPEN) socket.current.send(JSON.stringify(m));
  }, []);

  const sendState = useCallback(() => {
    const { slides: list, view: v } = now.current;
    send({ type: 'state', ...v, total: list.length, notes: list[v.at]?.notes ?? '', lang: document.documentElement.lang === 'en' ? 'en' : 'vi' });
  }, [send]);

  const sendSlide = useCallback(async () => {
    const { slides: list, view: v, dir: d, data: deck } = now.current;
    const slide = list[v.at];
    if (!slide || !joined.current) return;
    const turn = ++job.current;
    const html = await inline(remoteSlide(slide.html), d, deck);
    if (turn === job.current) send({ type: 'slide', at: v.at, html });
  }, [send]);

  const sendAll = useCallback(async () => {
    const { data: deck, dir: d } = now.current;
    sendState();
    const css = await inline(deck.theme, d, deck);
    send({ type: 'theme', css: `html,body{margin:0;width:${SLIDE_W}px;height:${SLIDE_H}px;overflow:hidden;background:#fff}${runtimeCss}${css}` });
    await sendSlide();
  }, [send, sendSlide, sendState]);

  useEffect(() => {
    if (!active) { setPhase('off'); setUrl(''); return; }
    let over = false;
    let timer = 0;
    let wait = 500;
    let room: RemoteRoom | null = null;
    setPhase('opening');
    setUrl('');

    const connect = () => {
      if (over || !room) return;
      const ws = new WebSocket(room.socket);
      let heard = Date.now();
      const beat = window.setInterval(() => {
        if (ws.readyState !== WebSocket.OPEN) return;
        if (Date.now() - heard > SILENT) ws.close();
        else ws.send('ping');
      }, BEAT);
      let gone = false;
      const lost = (code: number) => {
        if (gone) return;
        gone = true;
        window.clearInterval(beat);
        if (socket.current === ws) { socket.current = null; joined.current = false; }
        if (over) return;
        if (STOP.has(code)) { setPhase('error'); return; }
        setPhase('lost');
        timer = window.setTimeout(connect, wait);
        wait = Math.min(wait * 2, 8000);
      };
      socket.current = ws;
      ws.onopen = () => ws.send(JSON.stringify({ type: 'hello', secret: room!.host }));
      ws.onclose = (e) => lost(e.code);
      ws.onmessage = (e) => {
        heard = Date.now();
        if (typeof e.data !== 'string' || e.data === 'pong') return;
        const m = JSON.parse(e.data) as { type: string; control?: boolean; on?: boolean };
        if (m.type === 'ready' || m.type === 'control') {
          wait = 500;
          joined.current = m.type === 'ready' ? !!m.control : !!m.on;
          setPhase(joined.current ? 'on' : 'waiting');
          if (joined.current) void sendAll();
        } else if (m.type === 'next') now.current.onNext();
        else if (m.type === 'prev') now.current.onPrev();
        else if (m.type === 'sync') void sendAll();
      };
    };

    remoteApi.open().then((r) => {
      if (over) return;
      if (!r) { setPhase('signin'); return; }
      room = r;
      setUrl(r.url);
      connect();
    }).catch(() => { if (!over) setPhase('error'); });

    return () => {
      over = true;
      window.clearTimeout(timer);
      const ws = socket.current;
      socket.current = null;
      joined.current = false;
      if (ws?.readyState === WebSocket.OPEN) ws.send(JSON.stringify({ type: 'bye' }));
      ws?.close();
    };
  }, [active, round, sendAll]);

  const html = slides[view.at]?.html;
  const notes = slides[view.at]?.notes;
  useEffect(() => { sendState(); }, [view.at, view.step, view.steps, view.black, notes, slides.length, sendState]);
  useEffect(() => { void sendSlide(); }, [view.at, html, data.assets, sendSlide]);
  useEffect(() => { if (joined.current) void sendAll(); }, [data.theme, sendAll]);

  return { phase, url, renew: useCallback(() => setRound((n) => n + 1), []) };
}
