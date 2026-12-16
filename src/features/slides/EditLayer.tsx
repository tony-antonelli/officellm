import { useEffect, useRef, useState, type PointerEvent as RPointerEvent } from 'react';
import { useTabHold } from '../../shared/tabHold';
import { applyPins, atPath, freezePins, frozen, isBlock, pathOf, px, translateOf, unresolve, type Edit, type Pin } from './canvas';

type Box = { x: number; y: number; w: number; h: number };
type Handle = 'move' | 'n' | 's' | 'e' | 'w' | 'ne' | 'nw' | 'se' | 'sw';
type Drag = { handle: Handle; x0: number; y0: number; t0: [number, number]; w0: number; h0: number; moved: boolean };

const HANDLES: Handle[] = ['nw', 'n', 'ne', 'e', 'se', 's', 'sw', 'w'];
const MEDIA = new Set(['IMG', 'SVG', 'CANVAS', 'VIDEO', 'PICTURE', 'IFRAME']);
const INLINE = new Set(['SPAN', 'EM', 'STRONG', 'B', 'I', 'A', 'SMALL', 'SUB', 'SUP', 'CODE', 'MARK', 'BR']);
const MIN = 8;

function target(el: Element | null): HTMLElement | null {
  let cur = el as HTMLElement | null;
  while (cur && cur.closest('svg') && cur.tagName.toUpperCase() !== 'SVG') cur = cur.parentElement;
  while (cur && INLINE.has(cur.tagName.toUpperCase()) && cur.parentElement && !cur.parentElement.classList.contains('slide')) cur = cur.parentElement;
  if (!cur || !cur.closest('.slide') || cur.classList.contains('slide') || cur.closest('.notes')) return null;
  return cur;
}

function block(el: HTMLElement | null): HTMLElement | null {
  let cur = el;
  while (cur && cur.parentElement && !cur.parentElement.classList.contains('slide')) cur = cur.parentElement;
  return cur && cur.parentElement ? cur : null;
}

const absolute = (el: HTMLElement) => isBlock(el) && frozen(el.parentElement!);

const posOf = (el: HTMLElement): [number, number] => (absolute(el) ? [parseFloat(el.style.left) || 0, parseFloat(el.style.top) || 0] : translateOf(el));

function place(el: HTMLElement, [x, y]: [number, number]) {
  if (absolute(el)) { el.style.left = px(x); el.style.top = px(y); }
  else el.style.translate = `${px(x)} ${px(y)}`;
}

const placeProps = (el: HTMLElement): Record<string, string> => (absolute(el) ? { left: el.style.left, top: el.style.top } : { translate: el.style.translate });

const boxOf = (el: Element): Box => {
  const r = el.getBoundingClientRect();
  return { x: r.left, y: r.top, w: r.width, h: r.height };
};

const editable = (el: HTMLElement) => !MEDIA.has(el.tagName.toUpperCase()) && !el.querySelector('img,svg,canvas,video,iframe') && !!el.textContent?.trim();

function cleanInner(el: HTMLElement, dir: string) {
  const c = el.cloneNode(true) as HTMLElement;
  c.querySelectorAll<HTMLElement>('*').forEach((x) => {
    [...x.classList].filter((k) => k.startsWith('ol-')).forEach((k) => x.classList.remove(k));
    if (!x.getAttribute('class')) x.removeAttribute('class');
    x.style?.removeProperty('--ol-delay');
    x.style?.removeProperty('--ol-dur');
    if (x.getAttribute('style') === '') x.removeAttribute('style');
  });
  return unresolve(c.innerHTML, dir);
}

export default function EditLayer({ doc, tick, scale, dir, live, onEdit, onUndo }: {
  doc: Document | null; tick: number; scale: number; dir: string; live: { current: boolean };
  onEdit: (e: Edit) => Promise<boolean>; onUndo: () => void;
}) {
  const [sel, setSel] = useState<number[] | null>(null);
  const [box, setBox] = useState<Box | null>(null);
  const [hover, setHover] = useState<Box | null>(null);
  const [editing, setEditing] = useState(false);
  const drag = useRef<Drag | null>(null);
  const layer = useRef<HTMLDivElement>(null);
  const pins = useRef<Pin[]>([]);
  const selRef = useRef(sel);
  selRef.current = sel;

  const element = () => (doc && sel ? (atPath(doc.body, sel) as HTMLElement | null) : null);
  const refresh = () => { const el = element(); setBox(el ? boxOf(el) : null); if (!el) setSel(null); };

  useEffect(() => { refresh(); }, [tick, doc, sel]);
  useEffect(() => () => { const el = element(); if (el) el.contentEditable = 'inherit'; }, []);
  useTabHold(editing);

  const local = (e: { clientX: number; clientY: number }) => {
    const r = layer.current!.getBoundingClientRect();
    return { x: (e.clientX - r.left) / scale, y: (e.clientY - r.top) / scale };
  };
  const at = (e: { clientX: number; clientY: number; altKey?: boolean; metaKey?: boolean }, deep = false) => {
    if (!doc) return null;
    const p = local(e);
    const hit = target(doc.elementFromPoint(p.x, p.y));
    return deep || e.altKey || e.metaKey ? hit : block(hit);
  };

  const freeze = () => {
    const slide = doc?.querySelector<HTMLElement>('.slide');
    if (!slide || frozen(slide)) return;
    const list = freezePins(slide);
    applyPins(slide, list);
    pins.current = [...pins.current, ...list];
  };

  const takePins = () => {
    const out = pins.current;
    pins.current = [];
    return out.length ? out : undefined;
  };

  const commitStyle = (el: HTMLElement, props: Record<string, string>) => {
    const tag = el.tagName.toLowerCase();
    void onEdit({ kind: 'style', path: pathOf(el), tag, props, freeze: takePins() });
  };

  const finishText = () => {
    const el = element();
    setEditing(false);
    if (!el || el.contentEditable !== 'true') return;
    el.contentEditable = 'inherit';
    el.removeAttribute('contenteditable');
    const html = cleanInner(el, dir);
    if (html !== el.dataset.olBefore) void onEdit({ kind: 'html', path: pathOf(el), tag: el.tagName.toLowerCase(), html });
    delete el.dataset.olBefore;
  };

  const startText = (el: HTMLElement) => {
    if (!editable(el)) return;
    el.dataset.olBefore = cleanInner(el, dir);
    el.contentEditable = 'true';
    setEditing(true);
    el.focus();
    const r = doc!.createRange();
    r.selectNodeContents(el);
    r.collapse(false);
    const s = doc!.getSelection();
    s?.removeAllRanges();
    s?.addRange(r);
  };

  useEffect(() => {
    if (!editing || !doc) return;
    const el = element();
    const down = (e: MouseEvent) => { if (el && !el.contains(e.target as Node)) finishText(); };
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape') { e.preventDefault(); finishText(); } };
    const out = (e: MouseEvent) => { if (!(e.target as HTMLElement).closest('.sl-stage-box')) finishText(); };
    doc.addEventListener('mousedown', down, true);
    doc.addEventListener('keydown', key, true);
    window.addEventListener('mousedown', out, true);
    return () => { doc.removeEventListener('mousedown', down, true); doc.removeEventListener('keydown', key, true); window.removeEventListener('mousedown', out, true); };
  }, [editing, doc, sel]);

  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      if (editing || !live.current) return;
      const t = e.target as HTMLElement;
      if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable || t.closest?.('.cm-editor, .sl-strip'))) return;
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'z') { e.preventDefault(); onUndo(); return; }
      const el = element();
      if (!el) return;
      if (e.key === 'Delete' || e.key === 'Backspace') {
        e.preventDefault();
        freeze();
        const path = pathOf(el);
        const tag = el.tagName.toLowerCase();
        el.remove();
        setSel(null);
        void onEdit({ kind: 'remove', path, tag, freeze: takePins() });
      } else if (e.key === 'Enter') { e.preventDefault(); startText(el); }
      else if (e.key === 'Escape') setSel(null);
      else if (e.key.startsWith('Arrow')) {
        e.preventDefault();
        const step = e.shiftKey ? 10 : 1;
        freeze();
        const [tx, ty] = posOf(el);
        const dx = e.key === 'ArrowLeft' ? -step : e.key === 'ArrowRight' ? step : 0;
        const dy = e.key === 'ArrowUp' ? -step : e.key === 'ArrowDown' ? step : 0;
        place(el, [tx + dx, ty + dy]);
        refresh();
        commitStyle(el, placeProps(el));
      }
    };
    window.addEventListener('keydown', k);
    return () => window.removeEventListener('keydown', k);
  }, [editing, doc, sel, onEdit, onUndo]);

  const down = (e: RPointerEvent, handle: Handle) => {
    if (e.button !== 0) return;
    e.stopPropagation();
    let el = element();
    if (handle === 'move') {
      const hit = at(e);
      if (!hit) { setSel(null); return; }
      if (hit !== el) { el = hit; setSel(pathOf(hit)); setBox(boxOf(hit)); }
    }
    if (!el) return;
    const p = local(e);
    drag.current = { handle, x0: p.x, y0: p.y, t0: [0, 0], w0: el.offsetWidth, h0: el.offsetHeight, moved: false };
    layer.current?.setPointerCapture(e.pointerId);
  };

  const move = (e: RPointerEvent) => {
    const d = drag.current;
    if (!d) { if (!editing) { const h = at(e); setHover(h ? boxOf(h) : null); } return; }
    const el = element();
    if (!el) return;
    const p = local(e);
    let dx = p.x - d.x0;
    let dy = p.y - d.y0;
    if (!d.moved && Math.abs(dx) + Math.abs(dy) < 3) return;
    if (!d.moved) {
      freeze();
      d.t0 = posOf(el);
      d.w0 = el.offsetWidth;
      d.h0 = el.offsetHeight;
    }
    d.moved = true;
    setHover(null);
    if (d.handle === 'move') {
      if (e.shiftKey) { if (Math.abs(dx) > Math.abs(dy)) dy = 0; else dx = 0; }
      place(el, [d.t0[0] + dx, d.t0[1] + dy]);
    } else {
      let w = d.w0;
      let h = d.h0;
      let [tx, ty] = d.t0;
      if (d.handle.includes('e')) w = d.w0 + dx;
      if (d.handle.includes('w')) { w = d.w0 - dx; tx = d.t0[0] + dx; }
      if (d.handle.includes('s')) h = d.h0 + dy;
      if (d.handle.includes('n')) { h = d.h0 - dy; ty = d.t0[1] + dy; }
      if (e.shiftKey && d.handle.length === 2 && d.w0 && d.h0) h = (w * d.h0) / d.w0;
      if (d.handle.includes('e') || d.handle.includes('w')) el.style.width = px(Math.max(MIN, w));
      if (d.handle.includes('n') || d.handle.includes('s')) el.style.height = px(Math.max(MIN, h));
      if (e.shiftKey && d.handle.length === 2) el.style.height = px(Math.max(MIN, h));
      if (tx !== d.t0[0] || ty !== d.t0[1]) place(el, [tx, ty]);
    }
    setBox(boxOf(el));
  };

  const up = () => {
    const d = drag.current;
    drag.current = null;
    const el = element();
    if (!d || !d.moved || !el) return;
    const props = placeProps(el);
    if (d.handle !== 'move') { props.width = el.style.width; props.height = el.style.height; }
    commitStyle(el, props);
  };

  const dbl = (e: React.MouseEvent) => {
    const hit = at(e, true);
    if (!hit) return;
    setSel(pathOf(hit));
    startText(hit);
  };

  const s = (b: Box) => ({ left: b.x * scale, top: b.y * scale, width: b.w * scale, height: b.h * scale });

  return (
    <div ref={layer} className={`sl-edit ${editing ? 'typing' : ''}`}
      onPointerDown={(e) => down(e, 'move')} onPointerMove={move} onPointerUp={up} onPointerCancel={up}
      onPointerLeave={() => setHover(null)} onDoubleClick={dbl}>
      {hover && !drag.current && <div className="sl-edit-hover" style={s(hover)} />}
      {box && (
        <div className={`sl-edit-sel ${editing ? 'typing' : ''}`} style={s(box)}>
          {!editing && HANDLES.map((h) => (
            <span key={h} className={`sl-h sl-h-${h}`} onPointerDown={(e) => down(e, h)} />
          ))}
        </div>
      )}
    </div>
  );
}
