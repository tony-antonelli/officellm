import { useEffect, useMemo, useRef, useState, type CSSProperties } from 'react';
import type { Assets } from './assets';
import { SLIDE_H, SLIDE_W, slideDocument, type Slide } from './deck';
import { loadMedia, coverVideos, releaseVideos, restoreVideos } from './media';
import { hideNotes } from './notes';
import { motion, type Stage } from './motion';

export type FrameMode = 'thumb' | 'stage' | 'present';

const NEAR = '600px 0px';

export default function SlideFrame({ slide, theme, dir, assets, width, mode, playKey = 0, onDoc, onStage, className = '', style, lazy = false }: {
  slide: Slide; theme: string; dir: string; assets: Assets; width: number; mode: FrameMode; playKey?: number; lazy?: boolean;
  onDoc?: (doc: Document | null) => void; onStage?: (stage: Stage | null) => void; className?: string; style?: CSSProperties;
}) {
  const frame = useRef<HTMLIFrameElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const [loaded, setLoaded] = useState(0);
  const [near, setNear] = useState(!lazy);

  useEffect(() => {
    if (!lazy || !box.current) return;
    const io = new IntersectionObserver(([e]) => {
      setNear(e.isIntersecting);
      if (!e.isIntersecting) setLoaded(0);
    }, { rootMargin: NEAR });
    io.observe(box.current);
    return () => io.disconnect();
  }, [lazy]);
  const html = useMemo(() => hideNotes(slide.html), [slide.html]);
  const doc = useMemo(() => slideDocument({ ...slide, html }, theme, dir, assets), [html, theme, dir, assets]);
  const docRef = useRef(onDoc);
  docRef.current = onDoc;
  const stageRef = useRef(onStage);
  stageRef.current = onStage;
  const scale = width / SLIDE_W;

  const shownDoc = useRef<Document | null>(null);
  useEffect(() => () => { docRef.current?.(null); if (shownDoc.current) releaseVideos(shownDoc.current); }, []);

  useEffect(() => {
    const d = frame.current?.contentDocument;
    if (!loaded || !d?.body) return;
    d.body.classList.toggle('ol-static', mode === 'thumb');
    if (shownDoc.current && shownDoc.current !== d) releaseVideos(shownDoc.current);
    shownDoc.current = d;
    if (mode === 'thumb') restoreVideos(d);
    else coverVideos(d);
    loadMedia(d);
    const root = d.querySelector('.slide');
    const stage = root ? motion.stage(root) : null;
    if (stage && mode === 'thumb') stage.still();
    if (stage && mode === 'stage') stage.playAll();
    stageRef.current?.(stage);
    docRef.current?.(d);
  }, [loaded, mode, playKey]);

  return (
    <div ref={box} className={`sl-frame ${className}`} style={{ width, height: width * (SLIDE_H / SLIDE_W), ...style }}>
      {near && <iframe
        ref={frame}
        title={slide.title || slide.file}
        sandbox="allow-same-origin"
        srcDoc={doc}
        tabIndex={-1}
        onLoad={() => setLoaded((n) => n + 1)}
        style={{ width: SLIDE_W, height: SLIDE_H, transform: `scale(${scale})` }}
      />}
    </div>
  );
}
