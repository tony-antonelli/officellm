import { useEffect, useRef, useState } from 'react';
import { t } from '../i18n';

const countSlides = (html: string) => (html.match(/class="ol-frame"/g) ?? []).length;

export function SlidesView({ src }: { src: string }) {
  const [count, setCount] = useState<number | null>(null);
  const [showing, setShowing] = useState<number | null>(null);
  const stage = useRef<HTMLDivElement>(null);
  const frame = useRef<HTMLIFrameElement>(null);

  useEffect(() => {
    let live = true;
    fetch(src).then((r) => r.text()).then((html) => { if (live) setCount(countSlides(html)); }).catch(() => { if (live) setCount(0); });
    return () => { live = false; };
  }, [src]);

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

  const present = (n: number) => {
    setShowing(n);
    stage.current?.requestFullscreen?.().catch(() => {});
  };
  const stop = () => {
    if (document.fullscreenElement) void document.exitFullscreen();
    setShowing(null);
  };

  return (
    <div className="h-full overflow-auto bg-sunken">
      <div className="mx-auto max-w-6xl px-4 py-5 sm:px-6">
        <div className="mb-4 flex items-center gap-3">
          <p className="flex-1 text-sm text-muted">{count === null ? t.loading : t.slides(count)}</p>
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
      <div ref={stage} className={showing === null ? 'hidden' : 'fixed inset-0 z-50 bg-black'}>
        {showing !== null && (
          <>
            <iframe ref={frame} title={t.present} src={`${src}#${showing}`} className="h-full w-full border-0" />
            <button onClick={stop} className="absolute right-3 top-3 rounded-md bg-white/10 px-2.5 py-1 text-xs text-white/80 opacity-0 transition hover:bg-white/20 hover:opacity-100 focus:opacity-100">{t.exit}</button>
          </>
        )}
      </div>
    </div>
  );
}
