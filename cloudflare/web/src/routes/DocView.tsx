import { useEffect, useRef, useState } from 'react';
import * as pdfjs from 'pdfjs-dist';
import workerUrl from 'pdfjs-dist/build/pdf.worker.mjs?url';
import type { PDFDocumentProxy } from 'pdfjs-dist';
import { t } from '../i18n';

pdfjs.GlobalWorkerOptions.workerSrc = workerUrl;

type Size = { w: number; h: number };
const GAP = 16;
const PAD = 24;
const MIN = 0.25;
const MAX = 4;

function Page({ doc, n, size, scale, onSeen }: { doc: PDFDocumentProxy; n: number; size: Size; scale: number; onSeen: (n: number, on: boolean) => void }) {
  const box = useRef<HTMLDivElement>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const [near, setNear] = useState(false);

  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const io = new IntersectionObserver(([e]) => { setNear(e.isIntersecting); onSeen(n, e.intersectionRatio > 0); }, { rootMargin: '600px 0px', threshold: [0, 0.01] });
    io.observe(el);
    return () => io.disconnect();
  }, [n]);

  useEffect(() => {
    if (!near) return;
    let task: { cancel: () => void; promise: Promise<void> } | null = null;
    let live = true;
    void doc.getPage(n).then((page) => {
      if (!live || !canvas.current) return;
      const ratio = Math.min(window.devicePixelRatio || 1, 2);
      const vp = page.getViewport({ scale: scale * ratio });
      const c = canvas.current;
      c.width = Math.floor(vp.width);
      c.height = Math.floor(vp.height);
      task = page.render({ canvasContext: c.getContext('2d')!, viewport: vp });
      task.promise.catch(() => {});
    });
    return () => { live = false; task?.cancel(); };
  }, [near, scale, doc, n]);

  return (
    <div ref={box} data-page={n} className="relative mx-auto bg-white shadow-[0_1px_3px_rgb(15_23_42/.08),0_8px_24px_-8px_rgb(15_23_42/.18)]" style={{ width: size.w * scale, height: size.h * scale }}>
      {near && <canvas ref={canvas} className="block h-full w-full" />}
    </div>
  );
}

export function DocView({ src }: { src: string }) {
  const scroller = useRef<HTMLDivElement>(null);
  const [doc, setDoc] = useState<PDFDocumentProxy | null>(null);
  const [sizes, setSizes] = useState<Size[]>([]);
  const [scale, setScale] = useState(1);
  const [fit, setFit] = useState(true);
  const [page, setPage] = useState(1);
  const [error, setError] = useState(false);
  const seen = useRef(new Set<number>());

  useEffect(() => {
    let live = true;
    const task = pdfjs.getDocument({ url: src });
    task.promise.then(async (d) => {
      const list: Size[] = [];
      for (let i = 1; i <= d.numPages; i++) {
        const vp = (await d.getPage(i)).getViewport({ scale: 1 });
        list.push({ w: vp.width, h: vp.height });
      }
      if (live) { setSizes(list); setDoc(d); }
    }).catch(() => { if (live) setError(true); });
    return () => { live = false; void task.destroy(); };
  }, [src]);

  useEffect(() => {
    if (!fit || !sizes.length) return;
    const el = scroller.current;
    if (!el) return;
    const widest = Math.max(...sizes.map((s) => s.w));
    const apply = () => setScale(Math.max(MIN, Math.min(1.6, (el.clientWidth - PAD * 2) / widest)));
    apply();
    const ro = new ResizeObserver(apply);
    ro.observe(el);
    return () => ro.disconnect();
  }, [fit, sizes]);

  const onSeen = (n: number, on: boolean) => {
    if (on) seen.current.add(n); else seen.current.delete(n);
    const top = scroller.current?.scrollTop ?? 0;
    let best = 1;
    let acc = PAD;
    for (let i = 0; i < sizes.length; i++) {
      if (acc + sizes[i].h * scale / 2 > top) { best = i + 1; break; }
      acc += sizes[i].h * scale + GAP;
      best = i + 1;
    }
    setPage(best);
  };

  const zoom = (f: number) => { setFit(false); setScale((s) => Math.max(MIN, Math.min(MAX, Math.round(s * f * 100) / 100))); };

  useEffect(() => {
    const el = scroller.current;
    if (!el) return;
    const wheel = (e: WheelEvent) => {
      if (!e.ctrlKey && !e.metaKey) return;
      e.preventDefault();
      zoom(e.deltaY < 0 ? 1.1 : 1 / 1.1);
    };
    const scroll = () => onSeen(0, false);
    el.addEventListener('wheel', wheel, { passive: false });
    el.addEventListener('scroll', scroll, { passive: true });
    return () => { el.removeEventListener('wheel', wheel); el.removeEventListener('scroll', scroll); };
  });

  if (error) return <div className="grid h-full place-items-center text-sm text-muted">{t.goneBody}</div>;
  return (
    <div className="relative h-full bg-sunken">
      <div ref={scroller} className="h-full overflow-auto">
        {!doc ? (
          <div className="grid h-full place-items-center text-sm text-muted">{t.loading}</div>
        ) : (
          <div className="flex w-max min-w-full flex-col items-center" style={{ padding: PAD, gap: GAP }}>
            {sizes.map((s, i) => <Page key={i} doc={doc} n={i + 1} size={s} scale={scale} onSeen={onSeen} />)}
          </div>
        )}
      </div>
      {doc && (
        <div className="pointer-events-auto absolute bottom-4 left-1/2 flex -translate-x-1/2 items-center gap-1 rounded-full border border-line bg-white/95 px-2 py-1 text-sm shadow-lg backdrop-blur">
          <span className="px-2 tabular-nums text-ink-2">{page} / {sizes.length}</span>
          <span className="h-4 w-px bg-line" />
          <button onClick={() => zoom(1 / 1.15)} className="grid h-7 w-7 place-items-center rounded-full hover:bg-sunken" aria-label="Zoom out">−</button>
          <button onClick={() => setFit(true)} className="min-w-14 rounded-full px-2 py-1 tabular-nums hover:bg-sunken">{Math.round(scale * 100)}%</button>
          <button onClick={() => zoom(1.15)} className="grid h-7 w-7 place-items-center rounded-full hover:bg-sunken" aria-label="Zoom in">+</button>
        </div>
      )}
    </div>
  );
}
