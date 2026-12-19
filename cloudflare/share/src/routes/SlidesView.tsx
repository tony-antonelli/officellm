import { useCallback, useEffect, useRef, useState } from 'react';
import { presentUrl } from '../api';
import { t } from '../i18n';
import { readDeck, useShareRemote, type Deck, type View } from '../remote';
import { RemoteDialog } from './RemoteDialog';

const EMPTY: Deck = { css: '', pages: [] };
const whole = (v: unknown, max: number) => (Number.isInteger(v) ? Math.max(0, Math.min(max, v as number)) : 0);

export function SlidesView({ token, src }: { token: string; src: string }) {
  const [deck, setDeck] = useState<Deck | null>(null);
  const [view, setView] = useState<View>({ at: 0, step: 0, steps: 0 });
  const [setup, setSetup] = useState(false);
  const [wanted, setWanted] = useState(false);
  const [toast, setToast] = useState<'on' | 'off' | null>(null);
  const [showing, setShowing] = useState<number | null>(null);
  const stage = useRef<HTMLDivElement>(null);
  const frame = useRef<HTMLIFrameElement>(null);

  useEffect(() => {
    let live = true;
    fetch(src).then((r) => r.text()).then((html) => { 
      if (!live) return;
      const next = readDeck(html);
      setDeck(next);
      setView({ at: 0, step: 0, steps: next.pages[0]?.steps ?? 0 });
    }).catch(() => { if (live) setDeck(EMPTY); });
    return () => { live = false; };
  }, [src]);
  const count = deck ? deck.pages.length : null;

  const onGo = useCallback((dir: 1 | -1) => {
    const win = frame.current?.contentWindow;
    if (win) { win.postMessage({ ol: 'go', dir }, '*'); return; }
    setView((v) => {
      const page = deck?.pages[v.at + dir];
      return page ? { at: v.at + dir, step: 0, steps: page.steps } : v;
    });
  }, [deck]);
  const remote = useShareRemote({ token, wanted, deck, view, onGo });

  const wasOn = useRef(false);
  useEffect(() => {
    if (remote.phase === 'on' && !wasOn.current) { wasOn.current = true; setToast('on'); }
    else if (remote.phase !== 'on' && wasOn.current) { wasOn.current = false; setToast('off'); }
  }, [remote.phase]);
  useEffect(() => {
    if (!toast) return;
    const id = window.setTimeout(() => setToast(null), 3500);
    return () => window.clearTimeout(id);
  }, [toast]);

  useEffect(() => {
    const done = () => { if (!document.fullscreenElement) setShowing(null); };
    document.addEventListener('fullscreenchange', done);
    return () => document.removeEventListener('fullscreenchange', done);
  }, []);

  useEffect(() => {
    if (showing === null) return;
    const esc = (e: KeyboardEvent) => { if (e.key === 'Escape') setShowing(null); };
    window.addEventListener('keydown', esc);
    frame.current?.focus();
    return () => window.removeEventListener('keydown', esc);
  }, [showing]);

  const closeSetup = useCallback(() => setSetup(false), []);
  const present = (n: number) => {
    setSetup(false);
    setView({ at: n - 1, step: 0, steps: deck?.pages[n - 1]?.steps ?? 0 });
    setShowing(n);
    stage.current?.requestFullscreen?.().catch(() => {});
  };
  const stop = () => {
    if (document.fullscreenElement) void document.exitFullscreen();
    setShowing(null);
  };

  useEffect(() => {
    if (showing === null) return;
    const hear = (e: MessageEvent) => {
      if (e.source !== frame.current?.contentWindow || !e.data) return;
      if (e.data.ol === 'exit') stop();
      if (e.data.ol !== 'state') return;
      const steps = whole(e.data.steps, 999);
      setView({ at: whole(e.data.at, Math.max(0, (count ?? 1) - 1)), step: whole(e.data.step, steps), steps });
    };
    window.addEventListener('message', hear);
    return () => window.removeEventListener('message', hear);
  }, [showing, count]);

  return (
    <div className="h-full overflow-auto bg-sunken">
      <div className="mx-auto max-w-6xl px-4 py-5 sm:px-6">
        <div className="mb-4 flex items-center gap-3">
          <p className="flex-1 text-sm text-muted">{count === null ? t.loading : t.slides(count)}</p>
          <button onClick={() => { setWanted(true); setSetup(true); }} disabled={!count} className="hidden items-center gap-2 rounded-lg border border-line bg-white px-4 py-2 text-sm font-medium hover:bg-sunken disabled:opacity-50 sm:inline-flex">
            {remote.phase === 'on' && <i className="h-2 w-2 rounded-full bg-green-500" />}
            {remote.phase === 'on' ? t.remoteOn : t.remote}
          </button>
          <button onClick={() => present(1)} disabled={!count} className="rounded-lg bg-accent px-4 py-2 text-sm font-semibold text-white hover:bg-accent-hover disabled:opacity-50">▶ {t.present}</button>
        </div>
        <ol className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
          {Array.from({ length: count ?? 0 }, (_, i) => (
            <li key={i}>
              <button onClick={() => present(i + 1)} className="group block w-full text-left">
                <div className="relative aspect-video overflow-hidden rounded-xl border border-line bg-white shadow-sm transition group-hover:border-accent group-hover:shadow-md">
                  <iframe title={t.slide(i + 1)} src={`${src}#${i + 1}`} tabIndex={-1} className="pointer-events-none absolute inset-0 h-full w-full border-0" />
                </div>
                <span className="mt-1.5 block text-xs text-muted">{t.slide(i + 1)}</span>
              </button>
            </li>
          ))}
        </ol>
      </div>
      {setup && <RemoteDialog phase={remote.phase} url={remote.url} onRenew={remote.renew} onStart={() => present(view.at + 1)} onClose={closeSetup} />}
      <div ref={stage} className={showing === null ? 'hidden' : 'fixed inset-0 z-50 bg-black'}>
        {showing !== null && (
          <>
            <iframe ref={frame} title={t.present} src={`${presentUrl(src)}#${showing}`} className="h-full w-full border-0" />
            <button onClick={stop} className="absolute right-3 top-3 rounded-md bg-white/10 px-2.5 py-1 text-xs text-white/80 opacity-0 transition hover:bg-white/20 hover:opacity-100 focus:opacity-100">{t.exit}</button>
            {toast ? (
              <div role="status" className="pointer-events-none absolute bottom-6 right-6 flex items-center gap-2 rounded-full bg-zinc-900/90 px-3.5 py-2 text-sm text-white">
                <i className={`h-2 w-2 rounded-full ${toast === 'on' ? 'bg-green-500' : 'bg-amber-500'}`} />{toast === 'on' ? t.remoteOn : t.remoteOff}
              </div>
            ) : remote.phase === 'on' && <span role="img" aria-label={t.remoteOn} title={t.remoteOn} className="absolute bottom-3.5 right-3.5 h-2 w-2 rounded-full bg-green-500 ring-2 ring-black/35" />}
          </>
        )}
      </div>
    </div>
  );
}
