import { useEffect, useRef, useState } from 'react';
import { projectsApi } from '../../shared/api/client';
import type { Template, TemplatePreview } from '../../shared/types';
import SlideFrame from '../slides/SlideFrame';
import type { Slide } from '../slides/deck';
import ReelThumb from '../reels/ReelThumb';

const NO_ASSETS = {};
const EVERY = 1700;
const cache = new Map<string, Promise<TemplatePreview | null>>();

const load = (tp: Template) => {
  const key = `${tp.id}@${tp.version}`;
  let p = cache.get(key);
  if (!p) {
    p = projectsApi.templatePreview(tp.id).catch(() => null);
    cache.set(key, p);
  }
  return p;
};

export default function TemplateCard({ tp, on, title, onClick }: {
  tp: Template; on: boolean; title: string; onClick: () => void;
}) {
  const [preview, setPreview] = useState<TemplatePreview | null | undefined>(undefined);
  const [width, setWidth] = useState(0);
  const [hover, setHover] = useState(false);
  const [at, setAt] = useState(0);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let alive = true;
    void load(tp).then((p) => { if (alive) setPreview(p); });
    return () => { alive = false; };
  }, [tp.id, tp.version]);

  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const ro = new ResizeObserver(([e]) => setWidth(Math.floor(e.contentRect.width)));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const count = preview?.slides.length ?? 0;
  useEffect(() => {
    if (!hover || count < 2) { setAt(0); return; }
    setAt(1);
    const h = window.setInterval(() => setAt((i) => (i + 1) % count), EVERY);
    return () => window.clearInterval(h);
  }, [hover, count]);

  const html = preview?.slides[at]?.split('{{TEN_DU_AN}}').join(title) ?? '';
  const slide: Slide = { file: `${tp.id}-${at}`, html, notes: '', title: '', missing: false, hidden: false };

  return (
    <button role="radio" aria-checked={on} className={`np-tpl ${on ? 'on' : ''}`} onClick={onClick}
      onMouseEnter={() => setHover(true)} onMouseLeave={() => setHover(false)} onFocus={() => setHover(true)} onBlur={() => setHover(false)}>
      <div className="np-tpl-shot" ref={box}>
        {preview === undefined && <span className="np-tpl-wait" />}
        {preview && width > 0 && tp.kind === 'reels' && <ReelThumb preview={preview} title={title} playing={hover} />}
        {preview && width > 0 && tp.kind !== 'reels' && (
          <SlideFrame key={at} slide={slide} theme={preview.theme} dir="" assets={NO_ASSETS} width={width} mode={hover ? 'stage' : 'thumb'} className="np-tpl-frame" />
        )}
        {preview && count > 1 && hover && tp.kind !== 'reels' && (
          <span className="np-tpl-dots">{preview.slides.map((_, i) => <i key={i} className={i === at ? 'on' : ''} />)}</span>
        )}
      </div>
      <span className="np-tpl-name">{tp.name}</span>
      <span className="np-tpl-sub">{tp.description}</span>
    </button>
  );
}
