import { concreteFamily, gradientSvg, parseColor, splitTop } from './fidelity';
import { motion } from './motion';

export type RGBA = [number, number, number, number];
export type Rect = { x: number; y: number; w: number; h: number };
export type Media = { ext: 'png' | 'jpeg' | 'gif' | 'svg'; data: Uint8Array; png?: Uint8Array };
export type Run =
  | { br: true; size: number }
  | { br?: false; text: string; font: string; size: number; bold: boolean; italic: boolean; underline: boolean; strike: boolean; color: RGBA; spacing: number; baseline: number };
export type Para = { align: 'l' | 'ctr' | 'r' | 'just'; line: number | null; runs: Run[] };
export type Line = { color: RGBA; width: number; dash: 'solid' | 'dash' | 'sysDot' };
export type Shadow = { x: number; y: number; blur: number; color: RGBA };
export type Geom = { prst: 'rect' | 'roundRect' | 'ellipse'; adj: number };
export type Item =
  | { kind: 'shape'; owner: number; rect: Rect; rot: number; geom: Geom; fill: RGBA | null; line: Line | null; shadow: Shadow | null }
  | { kind: 'text'; owner: number; rect: Rect; rot: number; para: Para }
  | { kind: 'pic'; owner: number; rect: Rect; rot: number; geom: Geom; media: Media; crop: { l: number; t: number; r: number; b: number } | null; alpha: number; shadow: Shadow | null };
export type Scene = { background: RGBA | null; backgroundMedia: Media | null; items: Item[]; owners: HTMLElement[]; notes: string };

const SKIP = new Set(['SCRIPT', 'STYLE', 'TEMPLATE', 'NOSCRIPT', 'IFRAME']);
const INLINE = new Set(['inline', 'contents']);
const W = 1920;
const H = 1080;

const tag = (n: Node) => (n as Element).tagName?.toUpperCase() ?? '';
const isEl = (n: Node): n is HTMLElement => n.nodeType === 1;

async function bytesOf(blob: Blob) {
  return new Uint8Array(await blob.arrayBuffer());
}

function canvasPng(canvas: HTMLCanvasElement): Promise<Uint8Array> {
  return new Promise((resolve, reject) => canvas.toBlob((b) => (b ? bytesOf(b).then(resolve, reject) : reject(new Error('png'))), 'image/png'));
}

function loadImage(src: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => reject(new Error('image'));
    img.src = src;
  });
}

async function rasterize(src: string, w: number, h: number, scale = 2) {
  const img = await loadImage(src);
  const c = document.createElement('canvas');
  const k = Math.min(scale, 4096 / Math.max(w, h, 1));
  c.width = Math.max(1, Math.round(w * k));
  c.height = Math.max(1, Math.round(h * k));
  c.getContext('2d')!.drawImage(img, 0, 0, c.width, c.height);
  return canvasPng(c);
}

async function svgMedia(svg: string, w: number, h: number): Promise<Media> {
  const data = new TextEncoder().encode(svg);
  const url = URL.createObjectURL(new Blob([data], { type: 'image/svg+xml' }));
  try {
    return { ext: 'svg', data, png: await rasterize(url, w, h) };
  } finally {
    URL.revokeObjectURL(url);
  }
}

async function fetchMedia(src: string, w: number, h: number): Promise<Media | null> {
  try {
    const blob = await (await fetch(src)).blob();
    const type = blob.type.toLowerCase();
    if (type.includes('png')) return { ext: 'png', data: await bytesOf(blob) };
    if (type.includes('jpeg') || type.includes('jpg')) return { ext: 'jpeg', data: await bytesOf(blob) };
    if (type.includes('gif')) return { ext: 'gif', data: await bytesOf(blob) };
    if (type.includes('svg')) return svgMedia(await blob.text(), w, h);
    const url = URL.createObjectURL(blob);
    try {
      const img = await loadImage(url);
      const c = document.createElement('canvas');
      c.width = img.naturalWidth || Math.round(w);
      c.height = img.naturalHeight || Math.round(h);
      c.getContext('2d')!.drawImage(img, 0, 0);
      return { ext: 'png', data: await canvasPng(c) };
    } finally {
      URL.revokeObjectURL(url);
    }
  } catch {
    return null;
  }
}

const px = (v: string, total = 0) => {
  const n = parseFloat(v);
  if (Number.isNaN(n)) return 0;
  return v.trim().endsWith('%') ? (n / 100) * total : n;
};

function geomOf(cs: CSSStyleDeclaration, w: number, h: number): Geom {
  const r = [cs.borderTopLeftRadius, cs.borderTopRightRadius, cs.borderBottomRightRadius, cs.borderBottomLeftRadius].map((v) => px(v.split(/\s+/)[0], w));
  const max = Math.max(...r);
  if (max <= 0.5) return { prst: 'rect', adj: 0 };
  const short = Math.min(w, h);
  if (r.every((x) => x >= short / 2 - 0.5) && Math.abs(w - h) < 1) return { prst: 'ellipse', adj: 0 };
  const avg = r.reduce((a, b) => a + b, 0) / 4;
  return { prst: 'roundRect', adj: Math.min(50000, Math.round((avg / short) * 100000)) };
}

function shadowOf(cs: CSSStyleDeclaration, alpha: number): Shadow | null {
  if (!cs.boxShadow || cs.boxShadow === 'none') return null;
  const first = splitTop(cs.boxShadow).find((s) => !/\binset\b/.test(s));
  if (!first) return null;
  const color = first.match(/(rgba?\([^)]*\)|color\([^)]*\)|#[0-9a-f]+)/i)?.[1] ?? 'rgba(0,0,0,0.3)';
  const nums = first.replace(color, '').trim().split(/\s+/).map((v) => parseFloat(v)).filter((n) => !Number.isNaN(n));
  const c = parseColor(color);
  if (!c || c[3] === 0) return null;
  return { x: nums[0] || 0, y: nums[1] || 0, blur: nums[2] || 0, color: [c[0], c[1], c[2], c[3] * alpha] };
}

function rotationOf(el: HTMLElement, root: HTMLElement) {
  let deg = 0;
  const win = el.ownerDocument.defaultView!;
  for (let cur: HTMLElement | null = el; cur && cur !== root; cur = cur.parentElement) {
    const t = win.getComputedStyle(cur).transform;
    const m = t && t !== 'none' ? t.match(/matrix\(([^)]+)\)/) : null;
    if (m) {
      const [a, b] = m[1].split(',').map(Number);
      deg += (Math.atan2(b, a) * 180) / Math.PI;
    }
    const r = win.getComputedStyle(cur).rotate;
    if (r && r !== 'none') deg += parseFloat(r) || 0;
  }
  return ((deg % 360) + 360) % 360;
}

const BASE_RATIO = 0.8;

class Builder {
  doc: Document;
  win: Window;
  root: HTMLElement;
  origin: DOMRect;
  k: number;
  items: Item[] = [];
  owners: HTMLElement[] = [];
  ownerIndex = new Map<HTMLElement, number>();
  jobs: Promise<void>[] = [];
  styles = new Map<Element, CSSStyleDeclaration>();
  fonts = new Map<string, string>();
  range: Range;
  meter: CanvasRenderingContext2D | null = null;

  constructor(root: HTMLElement) {
    this.root = root;
    this.doc = root.ownerDocument;
    this.win = this.doc.defaultView!;
    this.origin = root.getBoundingClientRect();
    this.k = this.origin.width / W || 1;
    this.range = this.doc.createRange();
  }

  cs(el: Element) {
    let s = this.styles.get(el);
    if (!s) { s = this.win.getComputedStyle(el); this.styles.set(el, s); }
    return s;
  }

  rect(r: DOMRect | { left: number; top: number; width: number; height: number }): Rect {
    return { x: (r.left - this.origin.left) / this.k, y: (r.top - this.origin.top) / this.k, w: r.width / this.k, h: r.height / this.k };
  }

  font(stack: string) {
    let f = this.fonts.get(stack);
    if (!f) { f = concreteFamily(stack, this.win) || 'Arial'; this.fonts.set(stack, f); }
    return f;
  }

  owner(el: HTMLElement): number {
    let top: HTMLElement | null = null;
    for (let cur: HTMLElement | null = el; cur && cur !== this.root; cur = cur.parentElement) {
      if (motion.parse(cur)) return this.register(cur);
      top = cur;
    }
    return top ? this.register(top) : -1;
  }

  register(el: HTMLElement) {
    let i = this.ownerIndex.get(el);
    if (i === undefined) { i = this.owners.length; this.owners.push(el); this.ownerIndex.set(el, i); }
    return i;
  }

  alphas = new Map<Element, number>();

  alpha(el: Element): number {
    const hit = this.alphas.get(el);
    if (hit !== undefined) return hit;
    const own = parseFloat(this.cs(el).opacity);
    const a = (Number.isNaN(own) ? 1 : own) * (el === this.root || !el.parentElement ? 1 : this.alpha(el.parentElement));
    this.alphas.set(el, a);
    return a;
  }

  frame(el: HTMLElement) {
    const rot = rotationOf(el, this.root);
    if (!rot) return { rect: this.rect(el.getBoundingClientRect()), rot: 0 };
    const b = this.rect(el.getBoundingClientRect());
    const w = el.offsetWidth;
    const h = el.offsetHeight;
    return { rect: { x: b.x + b.w / 2 - w / 2, y: b.y + b.h / 2 - h / 2, w, h }, rot };
  }

  async background(cs: CSSStyleDeclaration, w: number, h: number): Promise<Media | null> {
    const layers = splitTop(cs.backgroundImage).filter((l) => l !== 'none');
    if (!layers.length) return null;
    if (layers.every((l) => /^(linear|radial)-gradient\(/.test(l))) {
      const svg = gradientSvg(cs, w, h);
      return svg ? svgMedia(svg, w, h) : null;
    }
    const scale = Math.min(2, 4096 / Math.max(w, h, 1));
    const c = document.createElement('canvas');
    c.width = Math.max(1, Math.round(w * scale));
    c.height = Math.max(1, Math.round(h * scale));
    const g = c.getContext('2d')!;
    g.scale(scale, scale);
    const clip = geomOf(cs, w, h);
    if (clip.prst !== 'rect') {
      const r = clip.prst === 'ellipse' ? Math.min(w, h) / 2 : (clip.adj / 100000) * Math.min(w, h);
      g.beginPath();
      g.roundRect(0, 0, w, h, r);
      g.clip();
    }
    const bg = parseColor(cs.backgroundColor);
    if (bg && bg[3] > 0) { g.fillStyle = `rgba(${bg[0]},${bg[1]},${bg[2]},${bg[3]})`; g.fillRect(0, 0, w, h); }
    const sizes = splitTop(cs.backgroundSize);
    const positions = splitTop(cs.backgroundPosition);
    for (const [i, layer] of layers.map((l, j) => [j, l] as const).reverse()) {
      let src: string | null = null;
      let tmp: string | null = null;
      if (/^(linear|radial)-gradient\(/.test(layer)) {
        const one = { backgroundImage: layer, backgroundColor: 'transparent', borderTopLeftRadius: '0px', borderTopRightRadius: '0px', borderBottomLeftRadius: '0px', borderBottomRightRadius: '0px' };
        const svg = gradientSvg(one as unknown as CSSStyleDeclaration, w, h);
        if (svg) { tmp = URL.createObjectURL(new Blob([svg], { type: 'image/svg+xml' })); src = tmp; }
      } else {
        const m = layer.match(/url\(["']?(.*?)["']?\)/);
        if (m) {
          try {
            tmp = URL.createObjectURL(await (await fetch(m[1])).blob());
            src = tmp;
          } catch { src = null; }
        }
      }
      if (!src) continue;
      try {
        const img = await loadImage(src);
        const iw = img.naturalWidth || w;
        const ih = img.naturalHeight || h;
        const size = (sizes[i] ?? sizes[0] ?? 'auto').trim();
        let dw = iw;
        let dh = ih;
        if (size === 'cover' || size === 'contain') {
          const s = size === 'cover' ? Math.max(w / iw, h / ih) : Math.min(w / iw, h / ih);
          dw = iw * s; dh = ih * s;
        } else if (size !== 'auto' && size !== 'auto auto') {
          const [a, b] = size.split(/\s+/);
          dw = a === 'auto' ? iw : px(a, w);
          dh = !b || b === 'auto' ? (a === 'auto' ? ih : (dw / iw) * ih) : px(b, h);
        }
        if (/gradient/.test(layer)) { dw = w; dh = h; }
        const [pxs, pys] = (positions[i] ?? positions[0] ?? '0% 0%').trim().split(/\s+/);
        const ox = pxs?.endsWith('%') ? ((w - dw) * parseFloat(pxs)) / 100 : px(pxs ?? '0');
        const oy = pys?.endsWith('%') ? ((h - dh) * parseFloat(pys)) / 100 : px(pys ?? '0');
        g.drawImage(img, ox, oy, dw, dh);
      } catch {
        continue;
      } finally {
        if (tmp) URL.revokeObjectURL(tmp);
      }
    }
    return { ext: 'png', data: await canvasPng(c) };
  }

  box(el: HTMLElement, owner: number) {
    const cs = this.cs(el);
    if (cs.visibility !== 'visible') return;
    const { rect, rot } = this.frame(el);
    if (rect.w < 0.5 || rect.h < 0.5) return;
    const a = this.alpha(el);
    const geom = geomOf(cs, rect.w, rect.h);
    const shadow = shadowOf(cs, a);
    const hasImage = cs.backgroundImage && cs.backgroundImage !== 'none';
    const bg = parseColor(cs.backgroundColor);
    const sides = (['Top', 'Right', 'Bottom', 'Left'] as const).map((s) => {
      const width = parseFloat(cs.getPropertyValue(`border-${s.toLowerCase()}-width`)) || 0;
      const style = cs.getPropertyValue(`border-${s.toLowerCase()}-style`);
      const color = parseColor(cs.getPropertyValue(`border-${s.toLowerCase()}-color`));
      return { width: style === 'none' || style === 'hidden' || !color || color[3] === 0 ? 0 : width, style, color };
    });
    const visible = sides.filter((s) => s.width > 0);
    const uniform = visible.length === 4 && visible.every((s) => s.width === visible[0].width && s.style === visible[0].style && s.color!.join() === visible[0].color!.join());
    const line: Line | null = uniform
      ? { color: [...visible[0].color!.slice(0, 3), visible[0].color![3] * a] as RGBA, width: visible[0].width, dash: visible[0].style === 'dashed' ? 'dash' : visible[0].style === 'dotted' ? 'sysDot' : 'solid' }
      : null;
    if (hasImage) {
      const item: Item = { kind: 'pic', owner, rect, rot, geom: { prst: 'rect', adj: 0 }, media: { ext: 'png', data: new Uint8Array() }, crop: null, alpha: a, shadow };
      this.items.push(item);
      this.jobs.push(this.background(cs, rect.w, rect.h).then((m) => { if (m) item.media = m; else this.items.splice(this.items.indexOf(item), 1); }));
      if (line) this.items.push({ kind: 'shape', owner, rect: inset(rect, line.width / 2), rot, geom, fill: null, line, shadow: null });
    } else if ((bg && bg[3] > 0) || line) {
      const fill: RGBA | null = bg && bg[3] > 0 ? [bg[0], bg[1], bg[2], bg[3] * a] : null;
      this.items.push({ kind: 'shape', owner, rect: line ? inset(rect, line.width / 2) : rect, rot, geom, fill, line, shadow: fill ? shadow : null });
    }
    if (!uniform) {
      const [t, r, b, l] = sides;
      const bar = (x: number, y: number, w: number, h: number, c: RGBA) =>
        this.items.push({ kind: 'shape', owner, rect: { x, y, w, h }, rot, geom: { prst: 'rect', adj: 0 }, fill: [c[0], c[1], c[2], c[3] * a], line: null, shadow: null });
      if (t.width) bar(rect.x, rect.y, rect.w, t.width, t.color!);
      if (b.width) bar(rect.x, rect.y + rect.h - b.width, rect.w, b.width, b.color!);
      if (l.width) bar(rect.x, rect.y, l.width, rect.h, l.color!);
      if (r.width) bar(rect.x + rect.w - r.width, rect.y, r.width, rect.h, r.color!);
    }
  }

  inlineBoxes(el: HTMLElement, owner: number) {
    const cs = this.cs(el);
    const bg = parseColor(cs.backgroundColor);
    if (!bg || bg[3] === 0) return;
    const a = this.alpha(el);
    for (const r of el.getClientRects()) {
      this.items.push({ kind: 'shape', owner, rect: this.rect(r), rot: 0, geom: geomOf(cs, r.width, r.height), fill: [bg[0], bg[1], bg[2], bg[3] * a], line: null, shadow: null });
    }
  }

  image(el: HTMLImageElement, owner: number) {
    const cs = this.cs(el);
    if (cs.visibility !== 'visible' || !el.currentSrc) return;
    const { rect, rot } = this.frame(el);
    if (rect.w < 1 || rect.h < 1) return;
    const nw = el.naturalWidth || rect.w;
    const nh = el.naturalHeight || rect.h;
    let crop: { l: number; t: number; r: number; b: number } | null = null;
    let r = rect;
    const fit = cs.objectFit;
    const [pxs, pys] = (cs.objectPosition || '50% 50%').split(/\s+/);
    const fx = pxs?.endsWith('%') ? parseFloat(pxs) / 100 : 0.5;
    const fy = pys?.endsWith('%') ? parseFloat(pys) / 100 : 0.5;
    if (fit === 'cover') {
      const s = Math.max(rect.w / nw, rect.h / nh);
      const ox = (nw * s - rect.w) / (nw * s);
      const oy = (nh * s - rect.h) / (nh * s);
      crop = { l: ox * fx, r: ox * (1 - fx), t: oy * fy, b: oy * (1 - fy) };
    } else if (fit === 'contain' || fit === 'scale-down') {
      const s = Math.min(rect.w / nw, rect.h / nh, fit === 'scale-down' ? 1 : Infinity);
      const w = nw * s;
      const h = nh * s;
      r = { x: rect.x + (rect.w - w) * fx, y: rect.y + (rect.h - h) * fy, w, h };
    }
    const item: Item = { kind: 'pic', owner, rect: r, rot, geom: geomOf(cs, r.w, r.h), media: { ext: 'png', data: new Uint8Array() }, crop, alpha: this.alpha(el), shadow: shadowOf(cs, 1) };
    this.items.push(item);
    this.jobs.push(fetchMedia(el.currentSrc, nw, nh).then((m) => { if (m) item.media = m; else this.items.splice(this.items.indexOf(item), 1); }));
  }

  svg(el: SVGSVGElement, owner: number) {
    const cs = this.cs(el);
    if (cs.visibility !== 'visible' || cs.display === 'none') return;
    const { rect, rot } = this.frame(el as unknown as HTMLElement);
    if (rect.w < 1 || rect.h < 1) return;
    const clone = el.cloneNode(true) as SVGSVGElement;
    const src = [el, ...el.querySelectorAll('*')];
    const dst = [clone, ...clone.querySelectorAll('*')];
    const props = ['fill', 'fill-opacity', 'fill-rule', 'stroke', 'stroke-width', 'stroke-opacity', 'stroke-dasharray', 'stroke-linecap', 'stroke-linejoin', 'opacity', 'font-family', 'font-size', 'font-weight', 'font-style', 'text-anchor', 'dominant-baseline', 'letter-spacing', 'stop-color', 'stop-opacity', 'visibility', 'display'];
    src.forEach((s, i) => {
      const c = this.win.getComputedStyle(s);
      const d = dst[i] as SVGElement;
      const style = props.map((p) => `${p}:${c.getPropertyValue(p)}`).join(';');
      d.setAttribute('style', style);
    });
    clone.setAttribute('xmlns', 'http://www.w3.org/2000/svg');
    clone.setAttribute('width', String(rect.w));
    clone.setAttribute('height', String(rect.h));
    clone.style.opacity = String(this.alpha(el));
    const text = new XMLSerializer().serializeToString(clone);
    const item: Item = { kind: 'pic', owner, rect, rot, geom: { prst: 'rect', adj: 0 }, media: { ext: 'png', data: new Uint8Array() }, crop: null, alpha: 1, shadow: null };
    this.items.push(item);
    this.jobs.push(svgMedia(text, rect.w, rect.h).then((m) => { item.media = m; }).catch(() => { this.items.splice(this.items.indexOf(item), 1); }));
  }

  canvas(el: HTMLCanvasElement, owner: number) {
    const { rect, rot } = this.frame(el);
    try {
      const item: Item = { kind: 'pic', owner, rect, rot, geom: { prst: 'rect', adj: 0 }, media: { ext: 'png', data: new Uint8Array() }, crop: null, alpha: this.alpha(el), shadow: null };
      this.items.push(item);
      this.jobs.push(canvasPng(el).then((d) => { item.media = { ext: 'png', data: d }; }));
    } catch {
      return;
    }
  }

  ascent(cs: CSSStyleDeclaration) {
    if (!this.meter) this.meter = this.doc.createElement('canvas').getContext('2d');
    const m = this.meter;
    const size = parseFloat(cs.fontSize) || 16;
    if (!m) return size * 0.9;
    m.font = `${cs.fontStyle} ${cs.fontWeight} ${size}px ${cs.fontFamily}`;
    const a = m.measureText('Hg').fontBoundingBoxAscent;
    return a > 0 ? a : size * 0.9;
  }

  flow(nodes: Node[], container: HTMLElement, owner: number) {
    const ccs = this.cs(container);
    const align: Para['align'] = ccs.textAlign === 'center' ? 'ctr' : ccs.textAlign === 'right' || ccs.textAlign === 'end' ? 'r' : ccs.textAlign === 'justify' ? 'just' : 'l';
    const runs: Run[] = [];
    let lineTop: number | null = null;
    let lineBottom = 0;
    let bounds: { l: number; t: number; r: number; b: number } | null = null;
    let firstTop = 0;
    let firstBase = 0;
    let lines = 0;
    let lastSize = parseFloat(ccs.fontSize) || 16;
    let prevRight = -Infinity;
    let prevMid = 0;
    const push = (ch: string, el: Element) => {
      const cs = this.cs(el);
      const c = parseColor(cs.color) ?? [0, 0, 0, 1];
      const deco = decorations(el, container, this.win);
      const size = parseFloat(cs.fontSize) || 16;
      lastSize = size;
      const run = {
        text: ch,
        font: this.font(cs.fontFamily),
        size,
        bold: (parseInt(cs.fontWeight, 10) || 400) >= 600,
        italic: cs.fontStyle !== 'normal',
        underline: deco.underline,
        strike: deco.strike,
        color: [c[0], c[1], c[2], c[3] * this.alpha(el)] as RGBA,
        spacing: cs.letterSpacing === 'normal' ? 0 : parseFloat(cs.letterSpacing) || 0,
        baseline: cs.verticalAlign === 'super' ? 30000 : cs.verticalAlign === 'sub' ? -25000 : 0,
      };
      const last = runs[runs.length - 1];
      if (last && !last.br && same(last, run)) last.text += ch;
      else runs.push(run);
    };
    const walk = (n: Node) => {
      if (n.nodeType === 3) {
        const el = n.parentElement!;
        const cs = this.cs(el);
        if (cs.visibility !== 'visible') return;
        const text = n.textContent || '';
        const pre = /^pre/.test(cs.whiteSpace) || cs.whiteSpace === 'break-spaces';
        let cap = true;
        for (let i = 0; i < text.length; i += 1) {
          const ch = text[i];
          this.range.setStart(n, i);
          this.range.setEnd(n, i + 1);
          const rs = this.range.getClientRects();
          const r = rs[rs.length - 1];
          const space = /\s/.test(ch);
          if (!r || (space && r.width < 0.01 && !pre)) { cap = cap || space; continue; }
          if (ch === '\n' && pre) { runs.push({ br: true, size: lastSize }); lines += 1; lineTop = null; continue; }
          const top = (r.top - this.origin.top) / this.k;
          const bottom = (r.bottom - this.origin.top) / this.k;
          if (lineTop === null) {
            lineTop = top; lineBottom = bottom;
            if (lines === 0) { firstTop = top; firstBase = top + this.ascent(cs); }
            lines = Math.max(lines, 1);
          } else if (!space && (top >= lineBottom - Math.min(2, (bottom - top) / 4) || ((r.left - this.origin.left) / this.k < prevRight - 0.5 && (top + bottom) / 2 > prevMid + 1))) {
            const last = runs[runs.length - 1];
            if (last && !last.br) last.text = last.text.replace(/\s+$/, '');
            runs.push({ br: true, size: lastSize });
            lines += 1;
            lineTop = top; lineBottom = bottom;
          } else lineBottom = Math.max(lineBottom, bottom);
          let out = space ? ' ' : ch;
          const tt = cs.textTransform;
          if (tt === 'uppercase') out = out.toUpperCase();
          else if (tt === 'lowercase') out = out.toLowerCase();
          else if (tt === 'capitalize' && cap) out = out.toUpperCase();
          cap = space;
          const prev = runs[runs.length - 1];
          if (space && !pre && (!prev || prev.br || prev.text.endsWith(' '))) continue;
          push(out, el);
          const x = (r.left - this.origin.left) / this.k;
          const xr = (r.right - this.origin.left) / this.k;
          prevRight = xr;
          prevMid = (top + bottom) / 2;
          bounds = bounds ? { l: Math.min(bounds.l, x), t: Math.min(bounds.t, top), r: Math.max(bounds.r, xr), b: Math.max(bounds.b, bottom) } : { l: x, t: top, r: xr, b: bottom };
        }
        return;
      }
      if (!isEl(n)) return;
      if (tag(n) === 'BR') { runs.push({ br: true, size: lastSize }); lines += 1; lineTop = null; prevRight = -Infinity; return; }
      const cs = this.cs(n);
      if (cs.display === 'none') return;
      this.inlineBoxes(n, owner);
      n.childNodes.forEach(walk);
    };
    nodes.forEach(walk);
    while (runs.length && runs[runs.length - 1].br) runs.pop();
    const lastRun = runs[runs.length - 1];
    if (lastRun && !lastRun.br) lastRun.text = lastRun.text.replace(/\s+$/, '');
    if (!bounds || !runs.some((r) => !r.br && r.text.trim())) return;
    const b = bounds as { l: number; t: number; r: number; b: number };
    const lh = ccs.lineHeight === 'normal' ? null : parseFloat(ccs.lineHeight);
    const line = lh && lh > 0 ? lh : null;
    const top = line ? firstBase - line * BASE_RATIO : firstTop;
    const height = Math.max(b.b - top, line ? line * Math.max(1, lines) : b.b - b.t);
    const width = b.r - b.l;
    const slack = width * 0.06 + 14;
    const x = align === 'r' ? b.l - slack : align === 'ctr' ? b.l - slack / 2 : b.l;
    const rot = rotationOf(container, this.root);
    this.items.push({ kind: 'text', owner, rect: { x, y: top, w: width + slack, h: height }, rot, para: { align: align === 'just' ? 'l' : align, line, runs } });
  }

  element(el: HTMLElement) {
    const t = tag(el);
    if (SKIP.has(t) || el.classList.contains('notes')) return;
    const cs = this.cs(el);
    if (cs.display === 'none' || parseFloat(cs.opacity) === 0) return;
    const owner = el === this.root ? -1 : this.owner(el);
    if (t === 'IMG') { this.image(el as unknown as HTMLImageElement, owner); return; }
    if (t === 'SVG') { this.svg(el as unknown as SVGSVGElement, owner); return; }
    if (t === 'CANVAS') { this.canvas(el as unknown as HTMLCanvasElement, owner); return; }
    if (t === 'VIDEO' || t === 'AUDIO' || t === 'OBJECT' || t === 'EMBED') return;
    if (el !== this.root) this.box(el, owner);
    let pending: Node[] = [];
    const flush = () => { if (pending.length) { this.flow(pending, el, owner); pending = []; } };
    el.childNodes.forEach((n) => {
      if (n.nodeType === 3) { pending.push(n); return; }
      if (!isEl(n)) return;
      const ct = tag(n);
      if (SKIP.has(ct) || n.classList.contains('notes')) return;
      const ccs = this.cs(n);
      const atomic = ['IMG', 'SVG', 'CANVAS', 'VIDEO'].includes(ct);
      const positioned = ccs.position === 'absolute' || ccs.position === 'fixed';
      if (ct === 'BR' || (INLINE.has(ccs.display) && !atomic && !positioned && !motion.parse(n) && !hasBlock(n, this))) { pending.push(n); return; }
      flush();
      this.element(n);
    });
    flush();
  }
}

function hasBlock(el: HTMLElement, b: Builder): boolean {
  for (const c of el.children) {
    const cs = b.cs(c);
    if (!INLINE.has(cs.display) && cs.display !== 'none') return true;
    if (['IMG', 'SVG', 'CANVAS', 'VIDEO'].includes(tag(c))) return true;
    if (hasBlock(c as HTMLElement, b)) return true;
  }
  return false;
}

function decorations(el: Element, stop: Element, win: Window) {
  let underline = false;
  let strike = false;
  for (let cur: Element | null = el; cur; cur = cur.parentElement) {
    const line = win.getComputedStyle(cur).textDecorationLine;
    if (line.includes('underline')) underline = true;
    if (line.includes('line-through')) strike = true;
    if (cur === stop) break;
  }
  return { underline, strike };
}

function same(a: Exclude<Run, { br: true }>, b: Exclude<Run, { br: true }>) {
  return a.font === b.font && a.size === b.size && a.bold === b.bold && a.italic === b.italic && a.underline === b.underline && a.strike === b.strike
    && a.color.join() === b.color.join() && a.spacing === b.spacing && a.baseline === b.baseline;
}

function inset(r: Rect, d: number): Rect {
  return { x: r.x + d, y: r.y + d, w: Math.max(0, r.w - 2 * d), h: Math.max(0, r.h - 2 * d) };
}

export async function buildScene(root: HTMLElement): Promise<Scene> {
  const b = new Builder(root);
  const cs = b.cs(root);
  const bg = parseColor(cs.backgroundColor);
  let backgroundMedia: Promise<Media | null> = Promise.resolve(null);
  if (cs.backgroundImage && cs.backgroundImage !== 'none') backgroundMedia = b.background(cs, W, H);
  const sides = (['top', 'right', 'bottom', 'left'] as const).map((s) => ({ s, w: parseFloat(cs.getPropertyValue(`border-${s}-width`)) || 0, c: parseColor(cs.getPropertyValue(`border-${s}-color`)), st: cs.getPropertyValue(`border-${s}-style`) }));
  for (const { s, w, c, st } of sides) {
    if (!w || !c || c[3] === 0 || st === 'none') continue;
    const rect = s === 'top' ? { x: 0, y: 0, w: W, h: w } : s === 'bottom' ? { x: 0, y: H - w, w: W, h: w } : s === 'left' ? { x: 0, y: 0, w, h: H } : { x: W - w, y: 0, w, h: H };
    b.items.push({ kind: 'shape', owner: -1, rect, rot: 0, geom: { prst: 'rect', adj: 0 }, fill: c, line: null, shadow: null });
  }
  b.element(root);
  const media = await backgroundMedia;
  await Promise.all(b.jobs);
  const notes = [...root.ownerDocument.querySelectorAll('.notes')].map((n) => (n.textContent || '').replace(/\s+/g, ' ').trim()).filter(Boolean).join('\n');
  return { background: bg && bg[3] > 0 ? bg : null, backgroundMedia: media, items: b.items.filter((i) => i.kind !== 'pic' || i.media.data.length), owners: b.owners, notes };
}
