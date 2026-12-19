import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { connectHost, type Host, type HostPhase } from '../../../src/features/slides/host';
import { readNotes } from '../../../src/features/slides/notes';
import { dataUrl, shrink } from '../../../src/features/slides/shrink';
import { openRemote } from './api';
import { lang } from './i18n';

export type Phase = 'off' | 'opening' | HostPhase;
export type View = { at: number; step: number; steps: number };
type Page = { html: string; notes: string; steps: number };
export type Deck = { css: string; pages: Page[] };

const FONT = 400 * 1024;
const LIMIT = 3 * 1024 * 1024;
const INLINE = /data:([a-z0-9.+-]+\/[a-z0-9.+-]+)[a-z0-9=;-]*;base64,[A-Za-z0-9+/=]+/gi;

export function readDeck(text: string): Deck {
  const doc = new DOMParser().parseFromString(text, 'text/html');
  const css = [...doc.head.querySelectorAll('style')].map((el) => el.textContent ?? '').join('\n');
  const pages = [...doc.querySelectorAll('.ol-frame')].map((frame) => {
    const notes = readNotes(frame.querySelector('aside.notes')?.outerHTML ?? '');
    frame.querySelectorAll('.notes, script, iframe, object, embed').forEach((el) => el.remove());
    const steps = [...frame.querySelectorAll('[data-step]')]
      .map((el, i) => ({ el, i, n: parseFloat(el.getAttribute('data-step') ?? '') || 0 }))
      .sort((a, b) => a.n - b.n || a.i - b.i);
    steps.forEach((s, i) => s.el.setAttribute('data-ol-at', String(i)));
    return { html: frame.innerHTML, notes, steps: steps.length };
  });
  return { css, pages };
}

async function lighten(text: string) {
  const found = [...new Set([...text.matchAll(INLINE)].map((m) => m[0]))];
  const ready = new Map<string, string>();
  let room = LIMIT - text.replace(INLINE, '').length;
  for (const url of found) {
    const blob = await fetch(url).then((r) => r.blob());
    const light = blob.type.startsWith('image/') ? await shrink(blob).catch(() => '')
      : /font|octet-stream/.test(blob.type) && blob.size <= FONT ? await dataUrl(blob) : '';
    ready.set(url, light && light.length <= room ? light : 'data:,');
    room -= ready.get(url)!.length;
  }
  return text.replace(INLINE, (url) => ready.get(url) ?? 'data:,');
}

export function useShareRemote({ token, wanted, deck, view, onGo }: {
  token: string; wanted: boolean; deck: Deck | null; view: View; onGo: (dir: 1 | -1) => void;
}) {
  const [phase, setPhase] = useState<Phase>('off');
  const [url, setUrl] = useState('');
  const [round, setRound] = useState(0);
  const host = useRef<Host | null>(null);
  const job = useRef(0);
  const light = useMemo(() => new Map<number | 'css', Promise<string>>(), [deck]);
  const now = useRef({ deck, view, onGo, light });
  now.current = { deck, view, onGo, light };

  const pack = useCallback((key: number | 'css', text: string) => {
    const cache = now.current.light;
    const made = cache.get(key) ?? lighten(text);
    cache.set(key, made);
    return made;
  }, []);

  const sendState = useCallback(() => {
    const { deck: d, view: v } = now.current;
    if (d) host.current?.send({ type: 'state', ...v, black: false, total: d.pages.length, notes: d.pages[v.at]?.notes ?? '', lang });
  }, []);

  const sendSlide = useCallback(async () => {
    const { deck: d, view: { at } } = now.current;
    const page = d?.pages[at];
    if (!page || !host.current?.joined()) return;
    const turn = ++job.current;
    const html = await pack(at, page.html);
    if (turn === job.current) host.current?.send({ type: 'slide', at, html });
  }, [pack]);

  const sendAll = useCallback(async () => {
    const d = now.current.deck;
    if (!d) return;
    sendState();
    const css = await pack('css', d.css);
    host.current?.send({ type: 'theme', css: `${css}\nhtml,body{margin:0;width:1920px;height:1080px;overflow:hidden;background:#fff}` });
    await sendSlide();
  }, [pack, sendSlide, sendState]);

  useEffect(() => {
    if (!wanted) return;
    let over = false;
    setPhase('opening');
    setUrl('');
    openRemote(token).then((r) => {
      if (over) return;
      setUrl(r.url);
      host.current = connectHost(r, {
        phase: setPhase,
        join: () => void sendAll(),
        next: () => now.current.onGo(1),
        prev: () => now.current.onGo(-1),
      });
    }).catch(() => { if (!over) setPhase('error'); });
    const leave = () => host.current?.close();
    window.addEventListener('pagehide', leave);
    return () => {
      over = true;
      window.removeEventListener('pagehide', leave);
      host.current?.close();
      host.current = null;
    };
  }, [wanted, round, token, sendAll]);

  useEffect(() => { sendState(); }, [view.at, view.step, view.steps, deck, sendState]);
  useEffect(() => { void sendSlide(); }, [view.at, deck, sendSlide]);

  return { phase, url, renew: useCallback(() => setRound((n) => n + 1), []) };
}
