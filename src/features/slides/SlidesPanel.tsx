import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type MouseEvent as RMouseEvent } from 'react';
import { save } from '@tauri-apps/plugin-dialog';
import { buildApi, filesApi } from '../../shared/api/client';
import { newLocalId } from '../../shared/format';
import { useT } from '../../shared/i18n';
import type { BuildState, Comment, Manifest, Peer } from '../../shared/types';
import Viewers from '../sync/Viewers';
import { IChevron, ICode, ICopy, IEdit, IExport, IEye, IEyeOff, IMinus, IPlay, IPlus, IPointer, IRefresh, IRegion, ITrash } from '../../shared/ui/Icons';
import { useTabActive, useTabActiveRef } from '../../shared/ui/TabContext';
import type { SlideAttachment } from '../chat/attachments';
import {
  BLANK_SLIDE, cleanHtml, EMPTY_DECK, lineOf, loadAssets, parseDeck, saveDeck, selectorOf, SLIDE_H, SLIDE_W, textOf, uniqueSlideFile,
  type DeckData, type Slide,
} from './deck';
import { sameAssets } from './assets';
import { applyEdit, type Edit } from './canvas';
import EditLayer from './EditLayer';
import { hiddenFiles, playable, playIndex } from './hidden';
import { writeNotes } from './notes';
import NotesBox from './NotesBox';
import Presenter, { type PresenterControl } from './Presenter';
import { useRemote, type RemoteView } from './remote';
import RemoteCard from './RemoteCard';
import MarginComments, { type MarginDraft, type MarginLayout } from '../collab/MarginComments';
import { originalOf, coverVideos, restoreVideos, slideMedia, type SlideMedia } from './media';
import SlideFrame from './SlideFrame';
import VideoLayer from './VideoLayer';
import { useTabHold } from '../../shared/tabHold';
import { useWheelStep } from './useWheelStep';

type Tool = 'none' | 'select' | 'region' | 'edit';
type Box = { x: number; y: number; w: number; h: number };
type Menu = { x: number; y: number; index: number };

const THUMB_W = 132;
const INLINE = new Set(['SPAN', 'EM', 'STRONG', 'B', 'I', 'A', 'SMALL', 'SUB', 'SUP', 'CODE', 'MARK', 'BR', 'TSPAN']);
const MEDIA = new Set(['IMG', 'SVG', 'CANVAS', 'VIDEO', 'PICTURE']);

function pick(el: Element | null): Element | null {
  let cur = el;
  while (cur && INLINE.has(cur.tagName.toUpperCase()) && cur.parentElement && !cur.parentElement.classList.contains('slide')) cur = cur.parentElement;
  while (cur && cur.closest('svg') && cur.tagName.toUpperCase() !== 'SVG') cur = cur.parentElement;
  if (!cur || cur.tagName === 'BODY' || cur.tagName === 'HTML') return null;
  return cur;
}

function boxOf(el: Element): Box {
  const r = el.getBoundingClientRect();
  return { x: r.left, y: r.top, w: r.width, h: r.height };
}

const intersects = (a: Box, b: Box) => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;

function regionElements(doc: Document, box: Box): Element[] {
  const root = doc.querySelector('.slide');
  if (!root) return [];
  const hits = [...root.querySelectorAll('*')].filter((el) => {
    if (el.closest('.notes')) return false;
    const b = boxOf(el);
    if (!b.w || !b.h || !intersects(b, box)) return false;
    const tag = el.tagName.toUpperCase();
    if (MEDIA.has(tag)) return true;
    if (el.closest('svg')) return false;
    const own = [...el.childNodes].some((n) => n.nodeType === 3 && n.textContent?.trim());
    return own && !INLINE.has(tag);
  });
  return hits.filter((el) => !hits.some((o) => o !== el && o.contains(el))).slice(0, 10);
}

export type SlideComment = { file: string; line: number; quote: string };

const HISTORY = 50;

const base64 = (b: Blob) => new Promise<string>((resolve, reject) => {
  const r = new FileReader();
  r.onload = () => resolve(String(r.result).split(',')[1] || '');
  r.onerror = () => reject(r.error);
  r.readAsDataURL(b);
});

const norm = (t: string) => t.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, ' ').trim();
const MARGIN = 300;

const Waiting = ({ text }: { text: string }) => <span className="sl-waiting" role="status"><span className="spinner sm" />{text}</span>;

export default function SlidesPanel({ path, m, build, onAttach, onSource, canComment, notes, onChanged, onPageNumber, goTo, viewers = [], viewPage = 0, onJump, joining = false, readOnly = false, syncedAt = 0 }: {
  path: string; m: Manifest; build: BuildState | null;
  onPageNumber?: (n: number) => void; goTo?: { page: number; nonce: number } | null; viewers?: Peer[]; viewPage?: number; onJump?: (p: Peer) => void; joining?: boolean; readOnly?: boolean; syncedAt?: number;
  onAttach: (a: SlideAttachment) => void; onSource: (file: string, line?: number) => void;
  canComment?: boolean; notes?: Comment[]; onChanged?: () => void;
}) {
  const t = useT();
  const s = t.slides;
  const main = m.main || 'deck.json';
  const [data, setData] = useState<DeckData>(EMPTY_DECK);
  const textsRef = useRef(data.texts);
  textsRef.current = data.texts;
  const [loaded, setLoaded] = useState(false);
  const [current, setCurrent] = useState(0);
  const [tool, setTool] = useState<Tool>('none');
  const side = useRef<HTMLElement>(null);
  useEffect(() => {
    if (tool !== 'region' && tool !== 'select') return;
    const out = (e: PointerEvent) => { if (!side.current?.contains(e.target as Node)) setTool('none'); };
    window.addEventListener('pointerdown', out, true);
    return () => window.removeEventListener('pointerdown', out, true);
  }, [tool]);
  const [hover, setHover] = useState<Box | null>(null);
  const [drag, setDrag] = useState<{ x0: number; y0: number; box: Box } | null>(null);
  const [menu, setMenu] = useState<Menu | null>(null);
  const [presenting, setPresenting] = useState(false);
  const [playKey, setPlayKey] = useState(0);
  const [note, setNote] = useState('');
  const [picked, setPicked] = useState<(SlideComment & { box: Box }) | null>(null);
  const [draft, setDraft] = useState<MarginDraft | null>(null);
  const [layout, setLayout] = useState<MarginLayout | null>(null);
  const [margin, setMargin] = useState<HTMLDivElement | null>(null);
  const [docTick, setDocTick] = useState(0);
  const [dragFrom, setDragFrom] = useState<number | null>(null);
  const [dropAt, setDropAt] = useState<number | null>(null);
  const [stageW, setStageW] = useState(640);
  const stageRef = useRef<HTMLDivElement>(null);
  const boxRef = useRef<HTMLDivElement>(null);
  const stripRef = useRef<HTMLOListElement>(null);
  const docRef = useRef<Document | null>(null);
  const mediaRef = useRef<SlideMedia | null>(null);
  const [media, setMedia] = useState<SlideMedia | null>(null);
  const currentFile = useRef<string | null>(null);
  const live = useTabActiveRef();
  const latest = useRef<Record<string, string>>({});
  const written = useRef<Record<string, string>>({});
  const history = useRef<{ file: string; text: string }[]>([]);
  const shown = useRef<Slide | null>(null);
  const [busy, setBusy] = useState(false);
  const [exportAt, setExportAt] = useState<{ x: number; y: number } | null>(null);
  const visible = useTabActive();
  const [setup, setSetup] = useState(false);
  const [phoneOn, setPhoneOn] = useState(false);
  const [shownView, setShownView] = useState<RemoteView | null>(null);
  const control = useRef<PresenterControl | null>(null);
  useTabHold(busy || presenting || phoneOn);

  const flash = (text: string) => { setNote(text); window.setTimeout(() => setNote(''), 3500); };

  const loads = useRef(0);
  const load = useCallback(() => {
    const turn = ++loads.current;
    return filesApi.sources(path).then(async (files) => {
      const next = parseDeck(files, main);
      const assets = await loadAssets(path, next);
      if (turn !== loads.current) return;
      latest.current = {};
      setData((was) => ({ ...next, assets: sameAssets(was.assets, assets) ? was.assets : assets }));
      setLoaded(true);
      const keep = currentFile.current ? next.slides.findIndex((x) => x.file === currentFile.current) : -1;
      setCurrent((c) => (keep >= 0 ? keep : Math.max(0, Math.min(c, next.slides.length - 1))));
    }).catch((e) => { setLoaded(true); flash(String(e)); });
  }, [path, main]);

  useEffect(() => { void load(); }, [load, joining]);
  useEffect(() => {
    if (!syncedAt) return;
    let alive = true;
    filesApi.sources(path).then((files) => {
      const known = textsRef.current;
      if (alive && (files.length !== Object.keys(known).length || files.some((f) => known[f.file] !== f.text))) void load();
    }).catch(() => {});
    return () => { alive = false; };
  }, [syncedAt]);
  useEffect(() => { if (build && build.status !== 'building') void load(); }, [build?.status, build?.version, build?.finishedAt]);

  const slides = data.slides;
  const slide = slides[current];
  useEffect(() => { currentFile.current = slide?.file || null; }, [slide?.file]);
  useEffect(() => { onPageNumber?.(current + 1); }, [current]);
  useEffect(() => {
    const strip = stripRef.current;
    const thumb = strip?.querySelector<HTMLElement>('.sl-thumb.on');
    if (!strip || !thumb) return;
    const sr = strip.getBoundingClientRect();
    const tr = thumb.getBoundingClientRect();
    if (tr.top < sr.top) strip.scrollTop += tr.top - sr.top - 10;
    else if (tr.bottom > sr.bottom) strip.scrollTop += tr.bottom - sr.bottom + 10;
  }, [current, loaded, slides.length]);
  useEffect(() => { if (goTo && goTo.page >= 1 && goTo.page <= slides.length) setCurrent(goTo.page - 1); }, [goTo?.nonce]);
  useEffect(() => { setPlayKey((k) => k + 1); setPicked(null); setDraft(null); }, [current]);

  const ready = useMemo(() => playable(slides), [slides]);
  const readyAt = playIndex(slides, current);
  const hiddenCount = slides.filter((x) => x.hidden).length;
  const canHide = !!data.deck && !joining && !readOnly;
  const step = (d: number) => {
    const to = ready[readyAt + d];
    if (to) setCurrent(slides.findIndex((x) => x.file === to.file));
  };
  const remote = useRemote({
    active: phoneOn, data, dir: path, slides: ready,
    view: (presenting && shownView) || { at: readyAt, step: 0, steps: 0, black: false },
    onNext: () => (control.current ? control.current.next() : step(1)),
    onPrev: () => (control.current ? control.current.prev() : step(-1)),
  });
  const start = () => { setSetup(false); if (remote.phase !== 'on') setPhoneOn(false); setPresenting(true); };
  const onPresenterView = useCallback((v: RemoteView) => {
    setShownView(v);
    const file = ready[v.at]?.file;
    if (!file) return;
    const i = slides.findIndex((x) => x.file === file);
    if (i >= 0) setCurrent(i);
  }, [ready, slides]);
  const present = () => { if (remote.phase === 'on') return start(); setPhoneOn(true); setSetup(true); };
  const closeSetup = useCallback(() => { setSetup(false); if (remote.phase !== 'on') setPhoneOn(false); }, [remote.phase]);

  const [zoom, setZoom] = useState(1);
  const [fitW, setFitW] = useState(640);
  const reserve = !!canComment && (!!draft || (notes ?? []).some((c) => c.path === slide?.file));
  useLayoutEffect(() => {
    const el = stageRef.current;
    if (!el) return;
    const fit = () => {
      const w = el.clientWidth - 32 - (reserve ? MARGIN : 0);
      const h = el.clientHeight - 32;
      setFitW(Math.max(160, Math.floor(Math.min(w, h * (SLIDE_W / SLIDE_H)))));
    };
    fit();
    const ro = new ResizeObserver(fit);
    ro.observe(el);
    return () => ro.disconnect();
  }, [loaded, visible, reserve]);
  useEffect(() => { setStageW(Math.round(fitW * zoom)); }, [fitW, zoom]);
  const zoomBy = useCallback((f: number) => setZoom((z) => Math.min(4, Math.max(0.25, Math.round(z * f * 100) / 100))), []);
  useEffect(() => {
    const el = stageRef.current;
    if (!el) return;
    const wheel = (e: WheelEvent) => {
      if (!e.ctrlKey && !e.metaKey) return;
      e.preventDefault();
      zoomBy(e.deltaY < 0 ? 1.1 : 1 / 1.1);
    };
    el.addEventListener('wheel', wheel, { passive: false });
    return () => el.removeEventListener('wheel', wheel);
  }, [zoomBy, loaded]);

  useEffect(() => { if (presenting || !visible || tool !== 'none') mediaRef.current?.stop(); }, [presenting, visible, tool]);

  const scale = stageW / SLIDE_W;
  const editing = tool === 'edit';
  const stageSlide = (() => {
    const prev = shown.current;
    if (editing && prev && slide && prev.file === slide.file && written.current[slide.file] === slide.html) return prev;
    shown.current = slide ?? null;
    return slide;
  })();

  const applyCanvas = useCallback(async (e: Edit) => {
    if (!slide || slide.missing) return false;
    const file = slide.file;
    const before = latest.current[file] ?? data.texts[file] ?? slide.html;
    const next = applyEdit(before, e);
    if (next === null) { flash(s.editStale); written.current[file] = ''; void load(); return false; }
    if (next === before) return true;
    history.current = [...history.current, { file, text: before }].slice(-HISTORY);
    latest.current[file] = next;
    written.current[file] = next;
    try { latest.current[file] = (await filesApi.writeSource(path, file, next, before)).text; } catch (err) { flash(String(err)); return false; }
    void load();
    return true;
  }, [slide, data.texts, path, load]);

  const saveNotes = useCallback(async (file: string, text: string) => {
    const before = latest.current[file] ?? textsRef.current[file];
    if (before === undefined) return false;
    const next = writeNotes(before, text);
    if (next === before) return true;
    history.current = [...history.current, { file, text: before }].slice(-HISTORY);
    latest.current[file] = next;
    if (written.current[file] === before) written.current[file] = next;
    try { latest.current[file] = (await filesApi.writeSource(path, file, next, before)).text; } catch (err) { flash(String(err)); return false; }
    void load();
    return true;
  }, [path, load]);

  const undoCanvas = useCallback(async () => {
    const last = history.current.pop();
    if (!last) return;
    written.current[last.file] = '';
    const now = latest.current[last.file] ?? textsRef.current[last.file];
    latest.current[last.file] = last.text;
    const i = slides.findIndex((x) => x.file === last.file);
    if (i >= 0 && i !== current) setCurrent(i);
    try { latest.current[last.file] = (await filesApi.writeSource(path, last.file, last.text, now)).text; } catch (err) { flash(String(err)); }
    void load();
  }, [slides, current, path, load]);

  const slideNotes = useMemo(() => (notes ?? []).filter((c) => c.path === slide?.file), [notes, slide?.file]);
  const relayout = () => {
    const d = docRef.current;
    const tops: Record<string, number | null> = {};
    const els = d ? [...(d.querySelector('.slide')?.querySelectorAll('*') ?? [])].filter((el) => !el.closest('.notes')) : [];
    for (const c of slideNotes) {
      const key = norm(c.quote || '').split(' ').filter(Boolean).slice(0, 6).join(' ');
      const hit = key ? els.find((el) => !el.children.length && norm(el.textContent || '').includes(key)) ?? els.find((el) => norm(el.textContent || '').includes(key) && ![...el.children].some((k) => norm(k.textContent || '').includes(key))) : null;
      tops[c.id] = hit ? hit.getBoundingClientRect().top * scale : 0;
    }
    if (draft) tops.draft = draft.y * scale;
    setLayout({ tops, left: 0, room: MARGIN - 24 });
  };
  useEffect(() => { relayout(); }, [slideNotes, draft, stageW, docTick]);

  const local = (e: { clientX: number; clientY: number }) => {
    const r = boxRef.current!.getBoundingClientRect();
    return { x: (e.clientX - r.left) / scale, y: (e.clientY - r.top) / scale };
  };

  const attach = (mode: 'element' | 'region', found: Element[], box: Box) => {
    if (!slide || !found.length) { flash(s.nothingHere); return; }
    const d = found[0].ownerDocument;
    const els = found.map((el) => originalOf(d, el));
    restoreVideos(d);
    try { attachParts(mode, els, box); } finally { coverVideos(d); }
  };
  const attachParts = (mode: 'element' | 'region', els: Element[], box: Box) => {
    if (!slide) return;
    const text = slide.html;
    const first = els[0];
    const html = els.map((el) => cleanHtml(el, els.length > 1 ? 600 : 1500)).join('\n');
    const quote = els.map(textOf).filter(Boolean).join(' ').replace(/\s+/g, ' ').trim().slice(0, 300);
    setPicked({ file: slide.file, line: lineOf(text, first) ?? 1, quote: quote || `${t.pdf.pageRef(String(current + 1))}`, box });
    onAttach({
      id: newLocalId(), type: 'slide', mode, slide: current + 1, file: slide.file, title: slide.title,
      selector: mode === 'element' ? selectorOf(first) : els.map(selectorOf).join(' ; '),
      line: lineOf(text, first), text: els.map(textOf).filter(Boolean).join('\n'), html,
      box: { x: Math.round(box.x), y: Math.round(box.y), w: Math.round(box.w), h: Math.round(box.h) },
    });
  };

  const onMove = (e: RMouseEvent) => {
    const d = docRef.current;
    if (!d) return;
    const p = local(e);
    if (drag) {
      const box = { x: Math.min(drag.x0, p.x), y: Math.min(drag.y0, p.y), w: Math.abs(p.x - drag.x0), h: Math.abs(p.y - drag.y0) };
      setDrag({ ...drag, box });
      return;
    }
    if (tool !== 'select') return;
    const el = pick(d.elementFromPoint(p.x, p.y));
    setHover(el ? boxOf(el) : null);
  };

  const onDown = (e: RMouseEvent) => {
    if (e.button !== 0 || !docRef.current) return;
    const p = local(e);
    if (tool === 'region') { setDrag({ x0: p.x, y0: p.y, box: { x: p.x, y: p.y, w: 0, h: 0 } }); return; }
    if (tool === 'select') {
      const el = pick(docRef.current.elementFromPoint(p.x, p.y));
      if (el) attach('element', [el], boxOf(el));
    }
  };

  const onUp = () => {
    const d = docRef.current;
    if (!drag || !d) return;
    const box = drag.box;
    setDrag(null);
    if (box.w < 12 || box.h < 12) return;
    restoreVideos(d);
    const els = regionElements(d, box);
    coverVideos(d);
    attach('region', els, box);
  };

  const order = data.slides.map((x) => x.file);

  const write = async (next: string[], focus?: string, hidden?: Set<string>) => {
    if (!data.deck) return;
    currentFile.current = focus ?? currentFile.current;
    try {
      await saveDeck(path, main, data.deck, next, hidden, data.texts[main]);
      await load();
    } catch (e) { flash(String(e)); }
  };

  const move = (from: number, to: number) => {
    if (from === to || from + 1 === to) return;
    const next = [...order];
    const [f] = next.splice(from, 1);
    next.splice(to > from ? to - 1 : to, 0, f);
    void write(next, f);
  };

  const toggleHidden = (i: number) => {
    const file = order[i];
    if (!file || !canHide) return;
    const next = hiddenFiles(data.deck?.hidden);
    if (!next.delete(file)) next.add(file);
    void write(order, undefined, next);
  };

  const duplicate = async (i: number) => {
    const src = slides[i];
    if (!src || src.missing) return;
    const file = uniqueSlideFile(Object.keys(data.texts), src.file.split('/').pop() || 'slide.html');
    try { await filesApi.writeSource(path, file, src.html); } catch (e) { flash(String(e)); return; }
    const next = [...order];
    next.splice(i + 1, 0, file);
    const hidden = hiddenFiles(data.deck?.hidden);
    if (src.hidden) hidden.add(file);
    void write(next, file, hidden);
  };

  const addAfter = async (i: number) => {
    const file = uniqueSlideFile(Object.keys(data.texts), 'slide.html');
    try { await filesApi.writeSource(path, file, BLANK_SLIDE); } catch (e) { flash(String(e)); return; }
    const next = [...order];
    next.splice(i + 1, 0, file);
    void write(next, file);
  };

  const remove = (i: number) => {
    const f = order[i];
    if (!f || !confirm(s.removeConfirm(i + 1))) return;
    currentFile.current = order[i + 1] || order[i - 1] || null;
    void write(order.filter((_, j) => j !== i));
  };

  const exportHtml = async () => {
    const dest = await save({ title: s.exportTitle, defaultPath: `${m.name}.html`, filters: [{ name: 'HTML', extensions: ['html'] }] });
    if (!dest) return;
    try { await filesApi.exportPdf(path, dest); flash(s.exported(dest.split('/').pop() || dest)); }
    catch (e) { flash(String(e)); }
  };

  const exportPdf = async () => {
    if (busy) return;
    const dest = await save({ title: s.pdfTitle, defaultPath: `${m.name}.pdf`, filters: [{ name: 'PDF', extensions: ['pdf'] }] });
    if (!dest) return;
    setBusy(true);
    setNote(s.pdfWorking);
    try { await filesApi.exportSlidesPdf(path, dest); flash(s.exported(dest.split('/').pop() || dest)); }
    catch (e) { flash(String(e)); }
    finally { setBusy(false); }
  };

  useEffect(() => {
    if (!exportAt) return;
    const close = () => setExportAt(null);
    window.addEventListener('mousedown', close);
    return () => window.removeEventListener('mousedown', close);
  }, [exportAt]);

  const exportPptx = async () => {
    if (busy) return;
    const dest = await save({ title: s.pptxTitle, defaultPath: `${m.name}.pptx`, filters: [{ name: 'PowerPoint', extensions: ['pptx'] }] });
    if (!dest) return;
    setBusy(true);
    setNote(s.pptxWorking(0, slides.length));
    try {
      const { deckToPptx } = await import('./pptx');
      const blob = await deckToPptx(data, path, (done, total) => setNote(s.pptxWorking(done, total)));
      await filesApi.saveExport(dest, await base64(blob));
      flash(s.exported(dest.split('/').pop() || dest));
    } catch (e) { flash(String(e)); }
    finally { setBusy(false); }
  };

  const toggleRef = useRef(toggleHidden);
  toggleRef.current = toggleHidden;
  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      if (!live.current || presenting) return;
      const el = e.target as HTMLElement;
      const typing = el && (el.tagName === 'INPUT' || el.tagName === 'TEXTAREA' || el.isContentEditable || !!el.closest?.('.cm-editor'));
      if (e.key === 'F5' || ((e.metaKey || e.ctrlKey) && e.key === 'Enter')) { e.preventDefault(); if (!setup && ready.length) setPresenting(true); return; }
      if (typing || e.metaKey || e.ctrlKey || e.altKey) return;
      const key = e.key.toLowerCase();
      if (key === 'r') setTool((v) => (v === 'region' ? 'none' : 'region'));
      else if (key === 'v') setTool((v) => (v === 'select' ? 'none' : 'select'));
      else if (key === 'e') setTool((v) => (v === 'edit' ? 'none' : 'edit'));
      else if (key === 'h') { if (!e.repeat) toggleRef.current(current); }
      else if (e.key === 'Escape' && tool !== 'edit') { setTool('none'); setMenu(null); }
    };
    window.addEventListener('keydown', k);
    return () => window.removeEventListener('keydown', k);
  }, [presenting, tool, setup, ready.length, current]);

  useEffect(() => { setHover(null); setDrag(null); }, [tool, current]);
  useEffect(() => {
    if (!menu) return;
    const close = () => setMenu(null);
    window.addEventListener('mousedown', close);
    return () => window.removeEventListener('mousedown', close);
  }, [menu]);

  useWheelStep(stageRef, (d) => setCurrent((c) => Math.max(0, Math.min(slides.length - 1, c + d))), zoom > 1 ? '.sl-stage' : '.sl-margin');

  const onStripKey = (e: React.KeyboardEvent) => {
    if (e.key === 'ArrowDown' || e.key === 'ArrowRight') { e.preventDefault(); setCurrent((c) => Math.min(slides.length - 1, c + 1)); }
    else if (e.key === 'ArrowUp' || e.key === 'ArrowLeft') { e.preventDefault(); setCurrent((c) => Math.max(0, c - 1)); }
    else if ((e.key === 'Delete' || e.key === 'Backspace') && slides.length > 1) { e.preventDefault(); remove(current); }
  };

  const st = build?.status || 'idle';
  const info = st === 'building' ? build?.reason : build?.finishedAt ? new Date(build.finishedAt).toLocaleTimeString(t.locale) : '';
  const overlayBox = drag?.box || (tool === 'select' ? hover : null);
  const thumbs = useMemo(() => slides, [slides]);

  return (
    <section className="pdf-side slides-side" ref={side}>
      <Viewers people={viewers} page={viewPage} onJump={onJump} />
      <header className="pdf-toolbar" data-tauri-drag-region>
        {(st === 'building' || st === 'error') && !joining && <span className={`pill ${st}`}><span className="pill-dot" />{s.status[st] || st}</span>}
        <span className="muted ellipsis">{note || (tool === 'select' ? s.selectHint : tool === 'region' ? s.regionHint : editing ? s.editHint : st === 'building' ? info : '')}</span>
        <span className="spacer" data-tauri-drag-region />
        <div className="seg">
          <button className={tool === 'select' ? 'active' : ''} onClick={() => setTool((v) => (v === 'select' ? 'none' : 'select'))} title={s.selectTip}><IPointer /></button>
          <button className={tool === 'region' ? 'active' : ''} onClick={() => setTool((v) => (v === 'region' ? 'none' : 'region'))} title={s.regionTip}><IRegion /></button>
          <button className={editing ? 'active' : ''} onClick={() => setTool((v) => (v === 'edit' ? 'none' : 'edit'))} title={s.editTip}><IEdit /></button>
        </div>
        <div className="seg sl-zoom">
          <button onClick={() => zoomBy(1 / 1.25)} title={s.zoomOut}><IMinus /></button>
          <button className="sl-zoom-val" onClick={() => setZoom(1)} title={s.zoomFit}>{zoom === 1 ? s.fit : `${Math.round(zoom * 100)}%`}</button>
          <button onClick={() => zoomBy(1.25)} title={s.zoomIn}><IPlus /></button>
        </div>
        {slide?.hidden && (
          <button className="btn sm sl-hidden-pill" disabled={!canHide} title={s.hiddenTip} onClick={() => toggleHidden(current)}><IEyeOff size={13} /> {s.hiddenShort}</button>
        )}
        <span className="page-info">{slides.length ? `${current + 1}/${slides.length}` : ''}</span>
        <button className="icon-btn" onClick={() => buildApi.now(path)} title={s.rebuild}><IRefresh /></button>
        <button className="btn sm" disabled={busy || !slides.some((x) => !x.missing)} title={s.exportTip}
          onMouseDown={(e) => e.stopPropagation()}
          onClick={(e) => { const r = e.currentTarget.getBoundingClientRect(); setExportAt((v) => (v ? null : { x: Math.max(8, r.right - 240), y: r.bottom + 4 })); }}>
          <IExport size={13} /> {s.export} <IChevron size={12} />
        </button>
        {remote.phase === 'on' && <button className="btn sm remote-pill" title={s.remoteManage} onClick={() => setSetup(true)}><i />{s.remoteOnShort}</button>}
        <button className="btn primary sm" disabled={!ready.length} onClick={present} title={!ready.length && hiddenCount ? s.allHidden : s.presentTip}><IPlay size={13} /> {s.present}</button>
      </header>
      {data.error && !joining && <div className="build-errors">{s.deckError(data.error)}</div>}
      <div className="sl-body">
        <ol className="sl-strip" ref={stripRef} tabIndex={0} onKeyDown={onStripKey} aria-label={s.title}>
          {thumbs.map((x, i) => (
            <li key={`${x.file}-${i}`}
              className={`sl-thumb ${i === current ? 'on' : ''} ${x.hidden ? 'off' : ''} ${dragFrom === i ? 'dragging' : ''} ${dropAt === i ? 'drop-before' : ''} ${dropAt === slides.length && i === slides.length - 1 ? 'drop-after' : ''}`}
              draggable onDragStart={(e) => { setDragFrom(i); e.dataTransfer.effectAllowed = 'move'; e.dataTransfer.setData('text/plain', String(i)); }}
              onDragOver={(e) => { e.preventDefault(); const r = e.currentTarget.getBoundingClientRect(); setDropAt(e.clientY > r.top + r.height / 2 ? i + 1 : i); }}
              onDragEnd={() => { setDragFrom(null); setDropAt(null); }}
              onDrop={(e) => { e.preventDefault(); if (dragFrom !== null && dropAt !== null) move(dragFrom, dropAt); setDragFrom(null); setDropAt(null); }}
              onClick={() => setCurrent(i)}
              onDoubleClick={() => onSource(x.file)}
              onContextMenu={(e) => { e.preventDefault(); setCurrent(i); setMenu({ x: e.clientX, y: e.clientY, index: i }); }}
              title={x.hidden ? `${x.title || x.file} (${s.hiddenShort})` : x.title || x.file}>
              <span className="sl-num">{i + 1}</span>
              {x.missing
                ? <div className="sl-frame sl-missing" style={{ width: THUMB_W, height: THUMB_W * (SLIDE_H / SLIDE_W) }}>{joining ? <span className="spinner sm" /> : s.missing}</div>
                : <SlideFrame slide={x} theme={data.theme} dir={path} assets={data.assets} width={THUMB_W} mode="thumb" lazy />}
              {(canHide || x.hidden) && (
                <button className="sl-eye" disabled={!canHide} tabIndex={-1} aria-pressed={x.hidden} aria-label={x.hidden ? s.unhide : s.hide} title={x.hidden ? s.unhide : s.hide}
                  onClick={(e) => { e.stopPropagation(); toggleHidden(i); }} onDoubleClick={(e) => e.stopPropagation()}>
                  {x.hidden ? <IEyeOff size={13} /> : <IEye size={13} />}
                </button>
              )}
            </li>
          ))}
          {data.deck && <li className="sl-add"><button onClick={() => addAfter(slides.length - 1)} title={s.add}><IPlus size={14} /></button></li>}
        </ol>
        <div className="sl-main">
          <div className={`sl-stage ${zoom > 1 ? 'zoomed' : ''}`} ref={stageRef}>
            {!loaded ? <div className="muted">{t.workspace.opening}</div>
              : !slide ? <div className="sl-empty muted">{joining ? <Waiting text={s.joining} /> : data.deck ? s.empty : s.noDeck(main)}</div>
              : slide.missing ? <div className="sl-empty muted">{joining ? <Waiting text={s.joining} /> : s.missingFile(slide.file)}</div>
              : (
                <div className={`sl-stage-box tool-${tool}`} ref={boxRef} style={{ width: stageW, marginRight: reserve ? MARGIN : 0 }}>
                  <SlideFrame slide={stageSlide ?? slide} theme={data.theme} dir={path} assets={data.assets} width={stageW} mode={editing ? 'thumb' : 'stage'} playKey={playKey} onDoc={(d) => { docRef.current = d; setDocTick((n) => n + 1); mediaRef.current?.stop(); mediaRef.current = d && slideMedia(d, () => flash(s.videoFailed)); setMedia(mediaRef.current); }} />
                  {editing ? (
                    <EditLayer doc={docRef.current} tick={docTick} scale={scale} dir={path} live={live} onEdit={applyCanvas} onUndo={() => void undoCanvas()} />
                  ) : <div className="sl-overlay" onMouseMove={onMove} onMouseDown={onDown} onMouseUp={onUp} onMouseLeave={() => { setHover(null); }}
                    onDoubleClick={() => tool === 'none' && setPlayKey((k) => k + 1)}>
                    {picked && canComment && !drag && (
                      <button key={`${picked.box.x}:${picked.box.y}:${picked.box.w}:${picked.box.h}`} className="sl-note-add auto" onAnimationEnd={(e) => { if (e.animationName === 'note-auto') setPicked(null); }} style={{ left: Math.max(0, (picked.box.x + picked.box.w) * scale - 110), top: Math.min((picked.box.y + picked.box.h) * scale + 6, stageW * (SLIDE_H / SLIDE_W) - 30) }}
                        onMouseDown={(e) => e.stopPropagation()} onMouseUp={(e) => e.stopPropagation()}
                        onClick={(e) => { e.stopPropagation(); setPicked(null); setDraft({ file: picked.file, line: picked.line, quote: picked.quote, page: current + 1, y: picked.box.y }); }}>{t.pdf.comment}</button>
                    )}
                    {overlayBox && (
                      <div className={`sl-mark ${drag ? 'region' : ''}`}
                        style={{ left: overlayBox.x * scale, top: overlayBox.y * scale, width: overlayBox.w * scale, height: overlayBox.h * scale }} />
                    )}
                  </div>}
                  {tool === 'none' && <VideoLayer media={media} scale={scale} />}
                  {canComment && <div className="sl-margin" ref={setMargin} style={{ left: stageW + 16 }} />}
                  {canComment && margin && (
                    <MarginComments host={margin} path={path} notes={slideNotes} draft={draft} layout={layout}
                      onLayout={relayout} onOpen={(f, l) => onSource(f, l)}
                      onCancel={() => setDraft(null)} onChanged={() => onChanged?.()} />
                  )}
                </div>
              )}
          </div>
          {slide && !slide.missing && (
            <div className="sl-notes">
              <span className="sl-notes-label">{s.notes}</span>
              <NotesBox key={slide.file} notes={slide.notes} readOnly={joining || readOnly} onSave={(text) => saveNotes(slide.file, text)} />
              <button className="icon-btn sm" title={s.openSource} onClick={() => onSource(slide.file)}><ICode size={13} /></button>
            </div>
          )}
        </div>
      </div>
      {exportAt && (
        <div className="menu sl-menu sl-export" style={{ left: exportAt.x, top: exportAt.y }} onMouseDown={(e) => e.stopPropagation()}>
          <button disabled={!ready.length} onClick={() => { setExportAt(null); void exportPdf(); }}><span>{s.asPdf}</span><small>{s.asPdfNote}</small></button>
          <button onClick={() => { setExportAt(null); void exportPptx(); }}><span>{s.asPptx}</span><small>{s.asPptxNote}</small></button>
          <button disabled={!ready.length} onClick={() => { setExportAt(null); void exportHtml(); }}><span>{s.asHtml}</span><small>{s.asHtmlNote}</small></button>
          {hiddenCount > 0 && <div className="menu-note">{s.hiddenExport(hiddenCount)}</div>}
        </div>
      )}
      {menu && (
        <div className="menu sl-menu" style={{ left: menu.x, top: menu.y }} onMouseDown={(e) => e.stopPropagation()}>
          <button onClick={() => { setMenu(null); void addAfter(menu.index); }}><IPlus size={13} /> {s.add}</button>
          <button onClick={() => { setMenu(null); void duplicate(menu.index); }}><ICopy size={13} /> {s.duplicate}</button>
          <button disabled={!canHide} onClick={() => { setMenu(null); toggleHidden(menu.index); }}>{slides[menu.index]?.hidden ? <><IEye size={13} /> {s.unhide}</> : <><IEyeOff size={13} /> {s.hide}</>}<kbd>H</kbd></button>
          <button onClick={() => { setMenu(null); onSource(slides[menu.index].file); }}><ICode size={13} /> {s.openSource}</button>
          <button className="danger" disabled={slides.length < 2} onClick={() => { setMenu(null); remove(menu.index); }}><ITrash size={13} /> {s.remove}</button>
        </div>
      )}
      {setup && <RemoteCard phase={remote.phase} url={remote.url} onRenew={remote.renew} onStart={start} onClose={closeSetup} />}
      {presenting && <Presenter data={data} dir={path} phone={remote.phase} control={control} onView={onPresenterView} start={readyAt}
        onClose={(at) => { setPresenting(false); setShownView(null); const f = ready[at]?.file; if (f) setCurrent(slides.findIndex((x) => x.file === f)); }} />}
    </section>
  );
}
