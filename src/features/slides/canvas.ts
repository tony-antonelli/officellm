import { restoreOrigins } from './assets';

export type Pin = { path: number[]; tag: string; props: Record<string, string> };
export type Edit = (
  | { kind: 'style'; path: number[]; tag: string; props: Record<string, string> }
  | { kind: 'html'; path: number[]; tag: string; html: string }
  | { kind: 'remove'; path: number[]; tag: string }
) & { freeze?: Pin[] };

const LOOSE = new Set(['SCRIPT', 'STYLE', 'TEMPLATE', 'LINK', 'META']);

const ASSET = /(?:asset:\/\/localhost\/|https?:\/\/asset\.localhost\/)([^"')\s]+)/g;

export function pathOf(el: Element): number[] {
  const out: number[] = [];
  let cur: Element | null = el;
  while (cur && cur.parentElement && cur.tagName !== 'BODY') {
    out.unshift([...cur.parentElement.children].indexOf(cur));
    cur = cur.parentElement;
  }
  return out;
}

export function atPath(root: Element, path: number[]): Element | null {
  let cur: Element | null = root;
  for (const i of path) cur = cur?.children[i] ?? null;
  return cur;
}

export function unresolve(html: string, dir: string) {
  const base = `${dir.replace(/\/+$/, '')}/`;
  return restoreOrigins(html).replace(ASSET, (all, enc: string) => {
    let p = all;
    try { p = decodeURIComponent(enc.replace(/\?v=[^?]*$/, '')); } catch { return all; }
    if (!p.startsWith('/')) p = `/${p}`;
    return p.startsWith(base) ? p.slice(base.length) : all;
  });
}

export function restyle(style: string, props: Record<string, string>) {
  const parts = style.split(/;(?![^(]*\))/).map((p) => p.trim()).filter(Boolean);
  const name = (p: string) => p.slice(0, p.indexOf(':')).trim().toLowerCase();
  const out = parts.filter((p) => !(name(p) in props));
  for (const [k, v] of Object.entries(props)) if (v) out.push(`${k}: ${v}`);
  return out.join('; ') + (out.length ? ';' : '');
}

function setStyle(el: Element, props: Record<string, string>) {
  const style = restyle(el.getAttribute('style') || '', props);
  if (style) el.setAttribute('style', style);
  else el.removeAttribute('style');
}

export const frozen = (slide: Element) => slide.hasAttribute('data-canvas');

export const isBlock = (el: Element) => !!el.parentElement?.classList.contains('slide') && !el.classList.contains('notes');

export function freezePins(slide: HTMLElement): Pin[] {
  if (frozen(slide)) return [];
  const win = slide.ownerDocument.defaultView!;
  const s = slide.getBoundingClientRect();
  const out: Pin[] = [];
  for (const c of [...slide.children] as HTMLElement[]) {
    if (LOOSE.has(c.tagName.toUpperCase()) || c.classList.contains('notes')) continue;
    const cs = win.getComputedStyle(c);
    if (cs.display === 'none') continue;
    let x: number;
    let y: number;
    if (c.offsetParent === slide) { x = c.offsetLeft; y = c.offsetTop; }
    else { const r = c.getBoundingClientRect(); x = r.left - s.left - slide.clientLeft; y = r.top - s.top - slide.clientTop; }
    const [tx, ty] = translateOf(c);
    out.push({
      path: pathOf(c),
      tag: c.tagName.toLowerCase(),
      props: {
        position: 'absolute', left: px(x + tx), top: px(y + ty), width: px(c.offsetWidth), height: px(c.offsetHeight),
        margin: '0', right: 'auto', bottom: 'auto', translate: '',
      },
    });
  }
  return out;
}

export function applyPins(slide: Element, pins: Pin[]) {
  const root = slide.ownerDocument.body;
  for (const p of pins) {
    const el = atPath(root, p.path);
    if (el && el.tagName.toLowerCase() === p.tag) setStyle(el, p.props);
  }
  slide.setAttribute('data-canvas', '');
}

export function applyEdit(source: string, edit: Edit): string | null {
  const lead = source.match(/^\s*/)?.[0] ?? '';
  const tail = source.match(/\s*$/)?.[0] ?? '';
  const doc = new DOMParser().parseFromString(`<!doctype html><html><head></head><body>${source}</body></html>`, 'text/html');
  if (edit.freeze?.length) {
    const slide = doc.body.querySelector('.slide');
    if (!slide) return null;
    if (!frozen(slide)) applyPins(slide, edit.freeze);
  }
  const el = atPath(doc.body, edit.path) as HTMLElement | null;
  if (!el || el.tagName.toLowerCase() !== edit.tag || el.classList.contains('slide') || el.closest('.notes')) return null;
  if (edit.kind === 'remove') {
    const gap = el.previousSibling;
    if (gap?.nodeType === 3 && !gap.textContent?.trim()) gap.remove();
    el.remove();
  }
  else if (edit.kind === 'html') el.innerHTML = edit.html;
  else setStyle(el, edit.props);
  return `${lead}${doc.body.innerHTML.trim()}${tail}`;
}

export function translateOf(el: HTMLElement): [number, number] {
  const t = el.style.translate.trim();
  if (!t || t === 'none') return [0, 0];
  const [x, y] = t.split(/\s+/).map((v) => parseFloat(v) || 0);
  return [x || 0, y || 0];
}

export const px = (n: number) => `${Math.round(n)}px`;
