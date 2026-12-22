import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ReactNode, type RefObject } from 'react';
import { createPortal } from 'react-dom';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { presentApi } from '../../shared/api/client';
import { useT } from '../../shared/i18n';
import { IBack, IClose, IForward, IPhone } from '../../shared/ui/Icons';
import { fromAudience, tellAudience } from './audienceLink';
import { SLIDE_H, SLIDE_W, transitionOf, type DeckData } from './deck';
import { playable } from './hidden';
import { slideMedia, type MediaCmd, type MediaState, type SlideMedia } from './media';
import type { Stage } from './motion';
import type { RemotePhase, RemoteView } from './remote';
import SlideFrame from './SlideFrame';
import { useWheelStep } from './useWheelStep';
import VideoLayer from './VideoLayer';

const NEXT_W = 300;
const IS_MAC = /macintosh/i.test(navigator.userAgent);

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

const mmss = (ms: number) => {
  const s = Math.floor(ms / 1000);
  const h = Math.floor(s / 3600);
  const two = (n: number) => String(n).padStart(2, '0');
  return `${h ? `${h}:` : ''}${two(Math.floor(s / 60) % 60)}:${two(s % 60)}`;
};

function Elapsed({ title }: { title: string }) {
  const [from] = useState(() => Date.now());
  const [now, setNow] = useState(from);
  useEffect(() => {
    const id = window.setInterval(() => setNow(Date.now()), 500);
    return () => window.clearInterval(id);
  }, []);
  return <time title={title}>{mmss(now - from)}</time>;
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
  const [layer, setLayer] = useState<SlideMedia | null>(null);
  // null while the app looks for a second monitor; true when the slides are on it and this window is the presenter view.
  const [dual, setDual] = useState<boolean | null>(null);
  const dualRef = useRef(false);
  const loadedAt = useRef(-1);
  const far = useRef<MediaState[]>([]);
  const pane = useRef<HTMLDivElement>(null);
  const [paneSize, setPaneSize] = useState({ w: 640, h: 360 });
  const fromEnd = useRef(false);
  const atRef = useRef(at);
  atRef.current = at;

  const live = useRef({ data, dir, black, onClose, key: (_: string) => {}, step: (_: 1 | -1) => {} });

  const sendView = useCallback(() => {
    if (!dualRef.current || loadedAt.current !== atRef.current) return;
    tellAudience('view', { at: atRef.current, step: stage.current?.at() ?? 0, black: live.current.black });
  }, []);

  useEffect(() => {
    let over = false;
    const subs = [
      fromAudience('ready', () => { tellAudience('deck', { data: live.current.data, dir: live.current.dir }); sendView(); }),
      fromAudience('key', (k) => live.current.key(k)),
      fromAudience('step', (d) => live.current.step(d)),
      fromAudience('fail', () => setToast('media')),
      fromAudience('media', (m) => { if (m.at !== loadedAt.current) return; far.current = m.list; media.current?.mirror(m.list); }),
      fromAudience('closed', () => { if (!over && dualRef.current) live.current.onClose(atRef.current); }),
    ];
    const opening = Promise.all(subs).then(() => (over ? false : presentApi.open())).catch(() => false);
    void opening.then((on) => { if (over) return; dualRef.current = on; setDual(on); sendView(); });
    return () => {
      over = true;
      subs.forEach((s) => void s.then((off) => off()).catch(() => {}));
      void opening.then(() => presentApi.close()).catch(() => {});
    };
  }, [sendView]);

  useEffect(() => { if (dual) tellAudience('deck', { data, dir }); }, [dual, data, dir]);

  useLayoutEffect(() => {
    const el = pane.current;
    if (!dual || !el) return;
    const fit = () => setPaneSize({ w: el.clientWidth, h: el.clientHeight });
    fit();
    const ro = new ResizeObserver(fit);
    ro.observe(el);
    return () => ro.disconnect();
  }, [dual]);

  useLayoutEffect(() => {
    const el = root.current;
    el?.focus();
    if (dual !== false) return;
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
  }, [dual]);

  useEffect(() => {
    const exit = () => { if (!document.fullscreenElement) onClose(atRef.current); };
    document.addEventListener('fullscreenchange', exit);
    return () => document.removeEventListener('fullscreenchange', exit);
  }, [onClose]);

  const onDoc = useCallback((d: Document | null) => {
    media.current?.stop();
    media.current = d && slideMedia(d, () => setToast('media'));
    far.current = [];
    setLayer(media.current);
    if (!d) return;
    setTransition(transitionOf(d));
    if (!dualRef.current) media.current?.sync();
  }, []);

  const onStage = useCallback((s: Stage | null) => {
    stage.current = s;
    s?.open(fromEnd.current);
    fromEnd.current = false;
    if (!s) return;
    loadedAt.current = atRef.current;
    setSteps({ at: s.at(), count: s.count });
  }, []);

  const go = useCallback((i: number, end = false) => {
    if (i < 0 || i >= slides.length) return;
    fromEnd.current = end;
    setBlack(false);
    setAt(i);
    setSteps({ at: 0, count: 0 });
  }, [slides.length]);

  const next = useCallback(() => {
    if (stage.current?.next()) { if (!dualRef.current) media.current?.sync(); setSteps({ at: stage.current.at(), count: stage.current.count }); return; }
    go(atRef.current + 1);
  }, [go]);

  const prev = useCallback(() => {
    if (stage.current?.prev()) { if (!dualRef.current) media.current?.sync(); setSteps({ at: stage.current.at(), count: stage.current.count }); return; }
    go(atRef.current - 1, true);
  }, [go]);

  useEffect(() => {
    control.current = { next: () => { setBlack(false); next(); }, prev: () => { setBlack(false); prev(); } };
    return () => { control.current = null; };
  }, [control, next, prev]);
  useEffect(() => { onView({ at, step: steps.at, steps: steps.count, black }); }, [at, steps, black, onView]);

  live.current = { ...live.current, data, dir, black, onClose, step: (d) => (d > 0 ? next() : prev()) };
  useEffect(() => { if (!dualRef.current) media.current?.hold(black); }, [black]);
  useEffect(sendView, [at, steps, black, sendView]);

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
    const press = (key: string) => {
      if (['ArrowRight', 'ArrowDown', 'PageDown', ' ', 'Enter'].includes(key)) next();
      else if (['ArrowLeft', 'ArrowUp', 'PageUp', 'Backspace'].includes(key)) prev();
      else if (key === 'Home') go(0);
      else if (key === 'End') go(slides.length - 1);
      else if (key === 'Escape') onClose(atRef.current);
      else if (key.toLowerCase() === 'k') { if (dualRef.current) tellAudience('toggle', null); else media.current?.toggle(); }
      else if (key.toLowerCase() === 'n') setNotes((v) => !v);
      else if (key.toLowerCase() === 'b' || key === '.') setBlack((v) => !v);
      else return false;
      return true;
    };
    live.current.key = press;
    const k = (e: KeyboardEvent) => {
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      if (press(e.key)) e.preventDefault();
    };
    window.addEventListener('keydown', k, true);
    return () => window.removeEventListener('keydown', k, true);
  }, [next, prev, go, onClose, slides.length]);

  useWheelStep(root, (d) => (d > 0 ? next() : prev()), '.presenter-notes, .presenter-hud, .pv-notes');

  const readFar = useCallback(() => far.current, []);
  const sendFar = useCallback((i: number, cmd: MediaCmd) => tellAudience('media', { at: atRef.current, i, cmd }), []);

  const slide = slides[at];
  const width = Math.min(size.w, size.h * (SLIDE_W / SLIDE_H));
  if (!slide) return null;

  const paneW = Math.max(160, Math.min(paneSize.w, paneSize.h * (SLIDE_W / SLIDE_H)));
  const frameW = dual ? paneW : width;
  const upcoming = slides[at + 1];
  const frame = (
    <div className={`presenter-stage tr-${transition}`} key={at}>
      <SlideFrame slide={slide} theme={data.theme} dir={dir} assets={data.assets} width={frameW} mode="present" onDoc={onDoc} onStage={onStage} />
      <div className="vid-layer" style={{ width: frameW, height: frameW * (SLIDE_H / SLIDE_W) }}>
        <VideoLayer media={layer} scale={frameW / SLIDE_W} read={dual ? readFar : undefined} send={dual ? sendFar : undefined} />
      </div>
    </div>
  );
  const toastEl = toast && <div className={`remote-toast ${toast === 'on' ? 'on' : 'off'}`} role="status"><i />{toast === 'media' ? t.videoFailed : toast === 'on' ? t.remoteOn : t.remoteOff}</div>;

  if (dual === null) return createPortal(<div className="presenter" ref={root} tabIndex={-1} />, document.body);
  if (dual) {
    return createPortal(
      <div className={`presenter-view ${IS_MAC ? 'mac' : ''}`} ref={root} tabIndex={-1} onContextMenu={(e) => { e.preventDefault(); prev(); }}>
        <header data-tauri-drag-region>
          <Elapsed title={t.elapsed} />
          <span className="spacer" data-tauri-drag-region />
          {phone === 'on' && <span className="remote-state"><IPhone size={14} /><i />{t.remoteOnShort}</span>}
          <button className={black ? 'on' : ''} onClick={() => setBlack((v) => !v)} title={t.blackKey}>{t.black}</button>
          <button onClick={() => onClose(at)} title={t.exitKey}><IClose size={14} /> {t.endShow}</button>
        </header>
        <div className="pv-main" ref={pane} onClick={next}>
          {frame}
          {black && <div className="presenter-black" />}
        </div>
        <aside>
          <span className="pv-label">{upcoming ? t.nextSlide : t.lastSlide}</span>
          {upcoming && <button className="pv-next" onClick={next} title={t.next}><SlideFrame slide={upcoming} theme={data.theme} dir={dir} assets={data.assets} width={NEXT_W} mode="thumb" /></button>}
          <span className="pv-label">{t.notes}</span>
          <div className="pv-notes">{slide.notes ? noteParts(slide.notes) : <span className="muted">{t.noNotes}</span>}</div>
        </aside>
        <footer>
          <button onClick={prev} title={t.prev} aria-label={t.prev}><IBack size={18} /></button>
          <span>{at + 1} / {slides.length}</span>
          <button onClick={next} title={t.next} aria-label={t.next}><IForward size={18} /></button>
        </footer>
        {toastEl}
      </div>,
      document.body,
    );
  }

  return createPortal(
    <div className="presenter" ref={root} tabIndex={-1}
      onClick={(e) => { if ((e.target as HTMLElement).closest('.presenter-hud')) return; next(); }}
      onContextMenu={(e) => { e.preventDefault(); prev(); }}>
      {frame}
      {black && <div className="presenter-black" />}
      {notes && (
        <div className="presenter-notes">
          <strong>{t.notes}</strong>
          <p>{slide.notes ? noteParts(slide.notes) : t.noNotes}</p>
        </div>
      )}
      {toastEl}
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
