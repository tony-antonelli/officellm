import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { useT } from '../../shared/i18n';
import { IBack, IClose, IForward, IPhone } from '../../shared/ui/Icons';
import { SLIDE_H, SLIDE_W, transitionOf, type DeckData } from './deck';
import { playable } from './hidden';
import { slideMedia, type SlideMedia } from './media';
import type { Stage } from './motion';
import type { RemotePhase, RemoteView } from './remote';
import SlideFrame from './SlideFrame';
import { useWheelStep } from './useWheelStep';

export type PresenterControl = { next: () => void; prev: () => void };

function noteParts(text: string): ReactNode[] {
  if (!text) return [];
  const out: ReactNode[] = [];
  const re = /==([^\n]+?)==/g;
  let last = 0;
  let m: RegExpExecArray | null;
  while ((m = re.exec(text))) {
    if (m.index > last) out.push(text.slice(last, m.index));
    out.push(<mark key={m.index}>{m[1]}</mark>);
    last = m.index + m[0].length;
  }
  if (last < text.length) out.push(text.slice(last));
  return out;
}

export default function Presenter({ data, dir, start, phone, control, onView, onClose }: {
  data: DeckData; dir: string; start: number; phone: RemotePhase; control: RefObject<PresenterControl | null>;
  onView: (v: RemoteView) => void; onClose: (at: number) => void;
}) {
  const t = useT().slides;
  const root = useRef<HTMLDivElement>(null);
  const slides = playable(data.slides);
  const [at, setAt] = useState(Math.max(0, Math.min(start, slides.length - 1)));
  const [size, setSize] = useState({ w: window.innerWidth, h: window.innerHeight });
  const [notes, setNotes] = useState(false);
  const [black, setBlack] = useState(false);
  const [transition, setTransition] = useState('fade');
  const [steps, setSteps] = useState({ at: 0, count: 0 });
  const [toast, setToast] = useState<'on' | 'off' | 'media' | null>(null);
  const stage = useRef<Stage | null>(null);
  const media = useRef<SlideMedia | null>(null);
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
    media.current?.stop();
    media.current = d && slideMedia(d, () => setToast('media'));
    if (!d) return;
    setTransition(transitionOf(d));
    media.current?.sync();
  }, []);

  const onStage = useCallback((s: Stage | null) => {
    stage.current = s;
    s?.open(fromEnd.current);
    fromEnd.current = false;
    if (s) setSteps({ at: s.at(), count: s.count });
  }, []);

  const go = useCallback((i: number, end = false) => {
    if (i < 0 || i >= slides.length) return;
    fromEnd.current = end;
    setBlack(false);
    setAt(i);
    setSteps({ at: 0, count: 0 });
  }, [slides.length]);

  const next = useCallback(() => {
    if (stage.current?.next()) { media.current?.sync(); setSteps({ at: stage.current.at(), count: stage.current.count }); return; }
    go(atRef.current + 1);
  }, [go]);

  const prev = useCallback(() => {
    if (stage.current?.prev()) { media.current?.sync(); setSteps({ at: stage.current.at(), count: stage.current.count }); return; }
    go(atRef.current - 1, true);
  }, [go]);

  useEffect(() => {
    control.current = { next: () => { setBlack(false); next(); }, prev: () => { setBlack(false); prev(); } };
    return () => { control.current = null; };
  }, [control, next, prev]);
  useEffect(() => { onView({ at, step: steps.at, steps: steps.count, black }); }, [at, steps, black, onView]);

  useEffect(() => { media.current?.hold(black); }, [black]);

  const wasOn = useRef(phone === 'on');
  useEffect(() => {
    if (phone === 'on' && !wasOn.current) { wasOn.current = true; setToast('on'); }
    else if ((phone === 'waiting' || phone === 'lost') && wasOn.current) { wasOn.current = false; setToast('off'); }
  }, [phone]);
  useEffect(() => {
    if (!toast) return;
    const id = window.setTimeout(() => setToast(null), toast === 'media' ? 8000 : 3500);
    return () => window.clearTimeout(id);
  }, [toast]);

  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      const key = e.key;
      if (['ArrowRight', 'ArrowDown', 'PageDown', ' ', 'Enter'].includes(key)) { e.preventDefault(); next(); }
      else if (['ArrowLeft', 'ArrowUp', 'PageUp', 'Backspace'].includes(key)) { e.preventDefault(); prev(); }
      else if (key === 'Home') go(0);
      else if (key === 'End') go(slides.length - 1);
      else if (key === 'Escape') { e.preventDefault(); onClose(atRef.current); }
      else if (key.toLowerCase() === 'k') media.current?.toggle();
      else if (key.toLowerCase() === 'n') setNotes((v) => !v);
      else if (key.toLowerCase() === 'b' || key === '.') setBlack((v) => !v);
    };
    window.addEventListener('keydown', k, true);
    return () => window.removeEventListener('keydown', k, true);
  }, [next, prev, go, onClose, slides.length]);

  useWheelStep(root, (d) => (d > 0 ? next() : prev()), '.presenter-notes, .presenter-hud');

  const onVideo = (e: { clientX: number; clientY: number }) => {
    const r = root.current?.querySelector('iframe')?.getBoundingClientRect();
    if (!r?.width || black) return false;
    const k = SLIDE_W / r.width;
    const el = media.current?.at((e.clientX - r.left) * k, (e.clientY - r.top) * k);
    return !!el && !el.ended && !!media.current?.toggle(el);
  };

  const slide = slides[at];
  const width = Math.min(size.w, size.h * (SLIDE_W / SLIDE_H));
  if (!slide) return null;

  return createPortal(
    <div className="presenter" ref={root} tabIndex={-1}
      onClick={(e) => { if ((e.target as HTMLElement).closest('.presenter-hud') || (!(e.target as HTMLElement).closest('.presenter-notes') && onVideo(e))) return; next(); }}
      onContextMenu={(e) => { e.preventDefault(); prev(); }}>
      <div className={`presenter-stage tr-${transition}`} key={at}>
        <SlideFrame slide={slide} theme={data.theme} dir={dir} assets={data.assets} width={width} mode="present" onDoc={onDoc} onStage={onStage} />
      </div>
      {black && <div className="presenter-black" />}
      {notes && (
        <div className="presenter-notes">
          <strong>{t.notes}</strong>
          <p>{slide.notes ? noteParts(slide.notes) : t.noNotes}</p>
        </div>
      )}
      {toast && <div className={`remote-toast ${toast === 'on' ? 'on' : 'off'}`} role="status"><i />{toast === 'media' ? t.videoFailed : toast === 'on' ? t.remoteOn : t.remoteOff}</div>}
      {!toast && phone === 'on' && <span className="remote-dot" role="img" aria-label={t.remoteOn} title={t.remoteOn} />}
      <div className="presenter-hud">
        <button onClick={prev} title={t.prev}><IBack size={16} /></button>
        <span>{at + 1} / {slides.length}</span>
        <button onClick={next} title={t.next}><IForward size={16} /></button>
        <button className={notes ? 'on' : ''} onClick={() => setNotes((v) => !v)} title={t.notesKey}>{t.notes}</button>
        {phone === 'on' && <span className="remote-state"><IPhone size={14} /><i />{t.remoteOnShort}</span>}
        <button onClick={() => onClose(at)} title={t.exitKey}><IClose size={16} /></button>
      </div>
    </div>,
    document.body,
  );
}
