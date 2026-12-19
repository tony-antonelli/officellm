import { useCallback, useEffect, useRef, useState } from 'react';
import runtimeCss from '../../../resources/slides/runtime.css?raw';
import { remoteApi } from '../../shared/api/client';
import { rewriteRefs } from './assets';
import { pathOf, atPath } from './canvas';
import { assetLink, SLIDE_H, SLIDE_W, type DeckData, type Slide } from './deck';
import { connectHost, type Host, type HostPhase } from './host';
import { motion } from './motion';
import { dataUrl, shrink } from './shrink';

export type RemotePhase = 'off' | 'opening' | 'signin' | HostPhase;
export type RemoteView = { at: number; step: number; steps: number; black: boolean };

const FONT = 400 * 1024;
const LIMIT = 3 * 1024 * 1024;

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
  const host = useRef<Host | null>(null);
  const job = useRef(0);
  const now = useRef({ data, dir, slides, view, onNext, onPrev });
  now.current = { data, dir, slides, view, onNext, onPrev };

  const send = useCallback((m: unknown) => host.current?.send(m), []);

  const sendState = useCallback(() => {
    const { slides: list, view: v } = now.current;
    send({ type: 'state', ...v, total: list.length, notes: list[v.at]?.notes ?? '', lang: document.documentElement.lang === 'en' ? 'en' : 'vi' });
  }, [send]);

  const sendSlide = useCallback(async () => {
    const { slides: list, view: v, dir: d, data: deck } = now.current;
    const slide = list[v.at];
    if (!slide || !host.current?.joined()) return;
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
    setPhase('opening');
    setUrl('');
    remoteApi.open().then((r) => {
      if (over) return;
      if (!r) { setPhase('signin'); return; }
      setUrl(r.url);
      host.current = connectHost(r, {
        phase: setPhase,
        join: () => void sendAll(),
        next: () => now.current.onNext(),
        prev: () => now.current.onPrev(),
      });
    }).catch(() => { if (!over) setPhase('error'); });
    return () => {
      over = true;
      host.current?.close();
      host.current = null;
    };
  }, [active, round, sendAll]);

  const html = slides[view.at]?.html;
  const notes = slides[view.at]?.notes;
  useEffect(() => { sendState(); }, [view.at, view.step, view.steps, view.black, notes, slides.length, sendState]);
  useEffect(() => { void sendSlide(); }, [view.at, html, data.assets, sendSlide]);
  useEffect(() => { if (host.current?.joined()) void sendAll(); }, [data.theme, sendAll]);

  return { phase, url, renew: useCallback(() => setRound((n) => n + 1), []) };
}
