import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { useT } from '../../shared/i18n';
import { IBack, IClose, IForward } from '../../shared/ui/Icons';
import { SLIDE_H, SLIDE_W, stepsOf, transitionOf, type DeckData } from './deck';
import SlideFrame from './SlideFrame';
import { useWheelStep } from './useWheelStep';

export default function Presenter({ data, dir, start, onClose }: {
  data: DeckData; dir: string; start: number; onClose: (at: number) => void;
}) {
  const t = useT().slides;
  const root = useRef<HTMLDivElement>(null);
  const slides = data.slides.filter((s) => !s.missing);
  const [at, setAt] = useState(Math.max(0, Math.min(start, slides.length - 1)));
  const [size, setSize] = useState({ w: window.innerWidth, h: window.innerHeight });
  const [notes, setNotes] = useState(false);
  const [black, setBlack] = useState(false);
  const [transition, setTransition] = useState('fade');
  const doc = useRef<Document | null>(null);
  const step = useRef(0);
  const fromEnd = useRef(false);
  const atRef = useRef(at);
  atRef.current = at;

  useLayoutEffect(() => {
    const el = root.current;
    el?.focus();
    const native = 'isTauri' in window || '__TAURI_INTERNALS__' in window;
    let restore = false;
    if (native) {
      const w = getCurrentWindow();
      void w.isFullscreen().then((on) => { if (!on) { restore = true; return w.setFullscreen(true); } }).catch(() => {});
    } else el?.requestFullscreen?.().catch(() => {});
    const fit = () => setSize({ w: window.innerWidth, h: window.innerHeight });
    window.addEventListener('resize', fit);
    return () => {
      window.removeEventListener('resize', fit);
      if (native && restore) void getCurrentWindow().setFullscreen(false).catch(() => {});
      if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
    };
  }, []);

  useEffect(() => {
    const exit = () => { if (!document.fullscreenElement) onClose(atRef.current); };
    document.addEventListener('fullscreenchange', exit);
    return () => document.removeEventListener('fullscreenchange', exit);
  }, [onClose]);

  const onDoc = useCallback((d: Document | null) => {
    doc.current = d;
    if (!d) return;
    const list = stepsOf(d);
    step.current = fromEnd.current ? list.length : 0;
    fromEnd.current = false;
    list.forEach((el, i) => el.classList.toggle('ol-shown', i < step.current));
    setTransition(transitionOf(d));
  }, []);

  const go = useCallback((i: number, end = false) => {
    if (i < 0 || i >= slides.length) return;
    fromEnd.current = end;
    setBlack(false);
    setAt(i);
  }, [slides.length]);

  const next = useCallback(() => {
    const d = doc.current;
    const list = d ? stepsOf(d) : [];
    if (step.current < list.length) { list[step.current].classList.add('ol-shown'); step.current += 1; return; }
    go(atRef.current + 1);
  }, [go]);

  const prev = useCallback(() => {
    const d = doc.current;
    const list = d ? stepsOf(d) : [];
    if (step.current > 0) { step.current -= 1; list[step.current].classList.remove('ol-shown'); return; }
    go(atRef.current - 1, true);
  }, [go]);

  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      const key = e.key;
      if (['ArrowRight', 'ArrowDown', 'PageDown', ' ', 'Enter'].includes(key)) { e.preventDefault(); next(); }
      else if (['ArrowLeft', 'ArrowUp', 'PageUp', 'Backspace'].includes(key)) { e.preventDefault(); prev(); }
      else if (key === 'Home') go(0);
      else if (key === 'End') go(slides.length - 1);
      else if (key === 'Escape') { e.preventDefault(); onClose(atRef.current); }
      else if (key.toLowerCase() === 'n') setNotes((v) => !v);
      else if (key.toLowerCase() === 'b' || key === '.') setBlack((v) => !v);
    };
    window.addEventListener('keydown', k, true);
    return () => window.removeEventListener('keydown', k, true);
  }, [next, prev, go, onClose, slides.length]);

  useWheelStep(root, (d) => (d > 0 ? next() : prev()), '.presenter-notes, .presenter-hud');

  const slide = slides[at];
  const width = Math.min(size.w, size.h * (SLIDE_W / SLIDE_H));
  if (!slide) return null;

  return createPortal(
    <div className="presenter" ref={root} tabIndex={-1}
      onClick={(e) => { if ((e.target as HTMLElement).closest('.presenter-hud')) return; next(); }}
      onContextMenu={(e) => { e.preventDefault(); prev(); }}>
      <div className={`presenter-stage tr-${transition}`} key={at}>
        <SlideFrame slide={slide} theme={data.theme} dir={dir} width={width} mode="present" onDoc={onDoc} />
      </div>
      {black && <div className="presenter-black" />}
      {notes && (
        <div className="presenter-notes">
          <strong>{t.notes}</strong>
          <p>{slide.notes || t.noNotes}</p>
        </div>
      )}
      <div className="presenter-hud">
        <button onClick={prev} title={t.prev}><IBack size={16} /></button>
        <span>{at + 1} / {slides.length}</span>
        <button onClick={next} title={t.next}><IForward size={16} /></button>
        <button className={notes ? 'on' : ''} onClick={() => setNotes((v) => !v)} title={t.notesKey}>{t.notes}</button>
        <button onClick={() => onClose(at)} title={t.exitKey}><IClose size={16} /></button>
      </div>
    </div>,
    document.body,
  );
}
