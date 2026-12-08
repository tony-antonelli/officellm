type RGBA = [number, number, number, number];
type Stop = { color: RGBA; at: number | null };

const SYSTEM = new Set(['-apple-system', 'system-ui', 'blinkmacsystemfont', 'ui-sans-serif', 'ui-serif', 'ui-monospace', 'ui-rounded']);
const GENERIC: Record<string, string> = { 'sans-serif': 'Arial', serif: 'Georgia', monospace: 'Courier New', cursive: 'Comic Sans MS', fantasy: 'Impact' };
const MEDIA = 'img,svg,canvas,video,iframe,picture';
const TOKEN = /"((?:[^"\\]|\\.)*)"|counters?\(\s*[\w-]+\s*(?:,\s*([\w-]+)\s*)?\)/g;

let probe: CanvasRenderingContext2D | null = null;
const ctx = () => (probe ??= document.createElement('canvas').getContext('2d', { willReadFrequently: true })!);

export function parseColor(css: string): RGBA | null {
  const c = ctx();
  c.canvas.width = c.canvas.height = 1;
  c.clearRect(0, 0, 1, 1);
  c.fillStyle = '#010203';
  c.fillStyle = css;
  if (c.fillStyle === '#010203' && !/^#?010203$/i.test(css.trim())) return null;
  c.fillRect(0, 0, 1, 1);
  const d = c.getImageData(0, 0, 1, 1).data;
  return [d[0], d[1], d[2], d[3] / 255];
}

const hex = ([r, g, b]: RGBA) => `#${[r, g, b].map((v) => Math.round(v).toString(16).padStart(2, '0')).join('')}`;
const over = (top: RGBA, under: RGBA): RGBA => {
  const a = top[3];
  return [top[0] * a + under[0] * (1 - a), top[1] * a + under[1] * (1 - a), top[2] * a + under[2] * (1 - a), 1];
};

export function splitTop(s: string, sep = ','): string[] {
  const out: string[] = [];
  let depth = 0;
  let cur = '';
  for (const ch of s) {
    if (ch === '(') depth += 1;
    if (ch === ')') depth -= 1;
    if (ch === sep && depth === 0) { out.push(cur.trim()); cur = ''; } else cur += ch;
  }
  if (cur.trim()) out.push(cur.trim());
  return out;
}

const inner = (layer: string) => layer.slice(layer.indexOf('(') + 1, layer.lastIndexOf(')'));

function length(v: string, total: number): number | null {
  const n = parseFloat(v);
  if (Number.isNaN(n)) return null;
  if (v.endsWith('%')) return (n / 100) * total;
  if (v.endsWith('px') || /^-?[\d.]+$/.test(v)) return n;
  return null;
}

function parseStops(args: string[], line: number): Stop[] {
  const stops: Stop[] = [];
  for (const arg of args) {
    const close = arg.lastIndexOf(')');
    const head = close >= 0 ? arg.slice(0, close + 1) : arg.split(/\s+/)[0];
    const rest = arg.slice(head.length).trim();
    const color = parseColor(head);
    if (!color) continue;
    const pos = rest ? rest.split(/\s+/) : [];
    if (!pos.length) stops.push({ color, at: null });
    for (const p of pos.slice(0, 2)) {
      const px = length(p, line);
      stops.push({ color, at: px === null ? null : px / line });
    }
  }
  if (stops.length < 2) return stops;
  if (stops[0].at === null) stops[0].at = 0;
  if (stops[stops.length - 1].at === null) stops[stops.length - 1].at = 1;
  let max = 0;
  for (let i = 0; i < stops.length; i += 1) {
    if (stops[i].at === null) {
      let j = i;
      while (stops[j].at === null) j += 1;
      const a = stops[i - 1].at!;
      const b = stops[j].at!;
      for (let k = i; k < j; k += 1) stops[k].at = a + ((b - a) * (k - i + 1)) / (j - i + 1);
    }
    max = Math.max(max, stops[i].at!);
    stops[i].at = max;
  }
  return stops;
}

function stopXml(stops: Stop[]) {
  const out: string[] = [];
  const put = (at: number, c: RGBA) => out.push(`<stop offset="${Math.min(1, Math.max(0, at)).toFixed(5)}" stop-color="${hex(c)}" stop-opacity="${c[3].toFixed(4)}"/>`);
  stops.forEach((s, i) => {
    if (s.color[3] > 0) { put(s.at!, s.color); return; }
    const prev = stops.slice(0, i).reverse().find((x) => x.color[3] > 0);
    const next = stops.slice(i + 1).find((x) => x.color[3] > 0);
    if (prev) put(s.at!, [prev.color[0], prev.color[1], prev.color[2], 0]);
    if (next) put(s.at!, [next.color[0], next.color[1], next.color[2], 0]);
    if (!prev && !next) put(s.at!, s.color);
  });
  return out.join('');
}

function angleOf(arg: string, w: number, h: number): number | null {
  const a = arg.trim().toLowerCase();
  const m = a.match(/^(-?[\d.]+)(deg|rad|turn|grad)$/);
  if (m) {
    const v = parseFloat(m[1]);
    return m[2] === 'deg' ? v : m[2] === 'rad' ? (v * 180) / Math.PI : m[2] === 'turn' ? v * 360 : v * 0.9;
  }
  if (!a.startsWith('to ')) return null;
  const d = a.slice(3).split(/\s+/).sort().join(' ');
  const corner = (Math.atan2(h, w) * 180) / Math.PI;
  const map: Record<string, number> = {
    top: 0, right: 90, bottom: 180, left: 270,
    'right top': corner, 'bottom right': 180 - corner, 'bottom left': 180 + corner, 'left top': 360 - corner,
  };
  return map[d] ?? 180;
}

function linear(layer: string, w: number, h: number, id: string) {
  const args = splitTop(inner(layer));
  const first = angleOf(args[0], w, h);
  const deg = first ?? 180;
  const stopsArgs = first === null ? args : args.slice(1);
  const rad = (deg * Math.PI) / 180;
  const dx = Math.sin(rad);
  const dy = -Math.cos(rad);
  const len = Math.abs(w * dx) + Math.abs(h * dy);
  const stops = parseStops(stopsArgs, len);
  if (stops.length < 2) return null;
  const x1 = w / 2 - (dx * len) / 2;
  const y1 = h / 2 - (dy * len) / 2;
  const x2 = w / 2 + (dx * len) / 2;
  const y2 = h / 2 + (dy * len) / 2;
  return {
    def: `<linearGradient id="${id}" gradientUnits="userSpaceOnUse" x1="${x1}" y1="${y1}" x2="${x2}" y2="${y2}">${stopXml(stops)}</linearGradient>`,
  };
}

function position(tokens: string[], w: number, h: number): [number, number] {
  const kw: Record<string, [number | null, number | null]> = { left: [0, null], right: [1, null], top: [null, 0], bottom: [null, 1], center: [0.5, 0.5] };
  let x = w / 2;
  let y = h / 2;
  const t = tokens.slice(0, 2);
  if (t.length === 1 && kw[t[0]]) {
    const [kx, ky] = kw[t[0]];
    if (kx !== null && t[0] !== 'center') x = kx * w;
    if (ky !== null && t[0] !== 'center') y = ky * h;
    return [x, y];
  }
  t.forEach((tok, i) => {
    if (kw[tok]) {
      const [kx, ky] = kw[tok];
      if (tok === 'center') { if (i === 0) x = w / 2; else y = h / 2; }
      else if (kx !== null) x = kx * w;
      else if (ky !== null) y = ky * h;
    } else {
      const v = length(tok, i === 0 ? w : h);
      if (v !== null) { if (i === 0) x = v; else y = v; }
    }
  });
  return [x, y];
}

function radial(layer: string, w: number, h: number, id: string) {
  const args = splitTop(inner(layer));
  let prelude = '';
  if (!parseColor(args[0].split(/\s+(?=[-\d.])/)[0]) || /\bat\b|circle|ellipse|closest|farthest/.test(args[0])) prelude = args.shift()!;
  const [shapePart, posPart] = prelude.includes('at ') ? [prelude.slice(0, prelude.indexOf('at ')), prelude.slice(prelude.indexOf('at ') + 3)] : [prelude, ''];
  const words = shapePart.trim().split(/\s+/).filter(Boolean);
  const [cx, cy] = position(posPart.trim().split(/\s+/).filter(Boolean), w, h);
  const lengths = words.filter((x) => /^-?[\d.]/.test(x));
  const circle = words.includes('circle') || (lengths.length === 1 && !words.includes('ellipse'));
  const size = words.find((x) => /closest|farthest/.test(x)) || 'farthest-corner';
  const sx = size.startsWith('closest') ? Math.min(cx, w - cx) : Math.max(cx, w - cx);
  const sy = size.startsWith('closest') ? Math.min(cy, h - cy) : Math.max(cy, h - cy);
  let rx: number;
  let ry: number;
  if (lengths.length) {
    rx = length(lengths[0], w) ?? sx;
    ry = circle ? rx : length(lengths[1] ?? lengths[0], h) ?? sy;
  } else if (circle) {
    rx = ry = size.endsWith('side') ? (size.startsWith('closest') ? Math.min(sx, sy) : Math.max(sx, sy)) : Math.hypot(sx, sy);
  } else if (size.endsWith('side')) {
    rx = sx; ry = sy;
  } else {
    rx = sx * Math.SQRT2; ry = sy * Math.SQRT2;
  }
  if (!rx || !ry) return null;
  const stops = parseStops(args, rx);
  if (stops.length < 2) return null;
  const k = ry / rx;
  return {
    def: `<radialGradient id="${id}" gradientUnits="userSpaceOnUse" cx="${cx}" cy="${cy}" r="${rx}" gradientTransform="translate(0 ${cy}) scale(1 ${k}) translate(0 ${-cy})">${stopXml(stops)}</radialGradient>`,
  };
}

function radiusPath(cs: CSSStyleDeclaration, w: number, h: number) {
  const r = (v: string, total: number) => length(v.split(/\s+/)[0], total) ?? 0;
  let tl = r(cs.borderTopLeftRadius, w);
  let tr = r(cs.borderTopRightRadius, w);
  let br = r(cs.borderBottomRightRadius, w);
  let bl = r(cs.borderBottomLeftRadius, w);
  const f = Math.min(1, w / (tl + tr || 1), w / (bl + br || 1), h / (tl + bl || 1), h / (tr + br || 1));
  [tl, tr, br, bl] = [tl * f, tr * f, br * f, bl * f];
  if (!tl && !tr && !br && !bl) return null;
  return `M${tl} 0H${w - tr}A${tr} ${tr} 0 0 1 ${w} ${tr}V${h - br}A${br} ${br} 0 0 1 ${w - br} ${h}H${bl}A${bl} ${bl} 0 0 1 0 ${h - bl}V${tl}A${tl} ${tl} 0 0 1 ${tl} 0Z`;
}

export function gradientSvg(cs: CSSStyleDeclaration, w: number, h: number): string | null {
  const layers = splitTop(cs.backgroundImage).filter((l) => l !== 'none');
  if (!layers.length || layers.some((l) => !/^(linear|radial)-gradient\(/.test(l))) return null;
  const defs: string[] = [];
  const fills: string[] = [];
  const bg = parseColor(cs.backgroundColor);
  if (bg && bg[3] > 0) fills.push(`<rect width="${w}" height="${h}" fill="${hex(bg)}" fill-opacity="${bg[3]}"/>`);
  for (const [i, layer] of [...layers].reverse().entries()) {
    const id = `g${i}`;
    const g = layer.startsWith('linear') ? linear(layer, w, h, id) : radial(layer, w, h, id);
    if (!g) return null;
    defs.push(g.def);
    fills.push(`<rect width="${w}" height="${h}" fill="url(#${id})"/>`);
  }
  const clip = radiusPath(cs, w, h);
  const body = clip ? `<clipPath id="c"><path d="${clip}"/></clipPath>` : '';
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}"><defs>${defs.join('')}${body}</defs><g${clip ? ' clip-path="url(#c)"' : ''}>${fills.join('')}</g></svg>`;
}

function backdrop(el: HTMLElement): RGBA | null {
  const win = el.ownerDocument.defaultView!;
  for (let cur: HTMLElement | null = el; cur; cur = cur.parentElement) {
    const cs = win.getComputedStyle(cur);
    if (cs.backgroundImage !== 'none') return null;
    const c = parseColor(cs.backgroundColor);
    if (c && c[3] >= 0.99) return c;
    if (c && c[3] > 0.01) return null;
    if (cur.classList.contains('slide')) break;
  }
  return [255, 255, 255, 1];
}

function textOnly(el: HTMLElement) {
  const win = el.ownerDocument.defaultView!;
  if (el.querySelector(MEDIA)) return false;
  return [el, ...el.querySelectorAll<HTMLElement>('*')].every((x) => {
    const cs = win.getComputedStyle(x);
    const bg = parseColor(cs.backgroundColor);
    return (!bg || bg[3] === 0) && cs.backgroundImage === 'none' && cs.boxShadow === 'none'
      && ['Top', 'Right', 'Bottom', 'Left'].every((s) => parseFloat(cs.getPropertyValue(`border-${s.toLowerCase()}-width`)) === 0 || cs.getPropertyValue(`border-${s.toLowerCase()}-style`) === 'none');
  });
}

function flattenText(doc: Document) {
  const win = doc.defaultView!;
  const lifted = new Set<HTMLElement>();
  doc.querySelectorAll<HTMLElement>('.slide *').forEach((el) => {
    const o = parseFloat(win.getComputedStyle(el).opacity);
    if (o < 1 && o > 0 && textOnly(el)) lifted.add(el);
  });
  const fade = (el: HTMLElement) => {
    let a = 1;
    for (let cur: HTMLElement | null = el; cur && !cur.classList.contains('slide'); cur = cur.parentElement) {
      if (lifted.has(cur)) a *= parseFloat(win.getComputedStyle(cur).opacity);
    }
    return a;
  };
  const plan: [HTMLElement, string][] = [];
  doc.querySelectorAll<HTMLElement>('.slide, .slide *').forEach((el) => {
    if (![...el.childNodes].some((n) => n.nodeType === 3 && n.textContent?.trim())) return;
    const c = parseColor(win.getComputedStyle(el).color);
    if (!c) return;
    const a = c[3] * fade(el);
    if (a >= 0.999) return;
    const under = backdrop(el);
    const out: RGBA = [c[0], c[1], c[2], a];
    plan.push([el, under ? hex(over(out, under)) : `rgba(${c[0]}, ${c[1]}, ${c[2]}, ${a.toFixed(3)})`]);
  });
  plan.forEach(([el, color]) => el.style.setProperty('color', color, 'important'));
  lifted.forEach((el) => el.style.setProperty('opacity', '1', 'important'));
}

function numeral(n: number, style = 'decimal') {
  if (style === 'decimal-leading-zero') return String(n).padStart(2, '0');
  if (style === 'lower-alpha' || style === 'lower-latin') return String.fromCharCode(96 + n);
  if (style === 'upper-alpha' || style === 'upper-latin') return String.fromCharCode(64 + n);
  if (style === 'lower-roman' || style === 'upper-roman') {
    const r = [['m', 1000], ['cm', 900], ['d', 500], ['cd', 400], ['c', 100], ['xc', 90], ['l', 50], ['xl', 40], ['x', 10], ['ix', 9], ['v', 5], ['iv', 4], ['i', 1]] as const;
    let v = n;
    let s = '';
    for (const [k, x] of r) while (v >= x) { s += k; v -= x; }
    return style === 'upper-roman' ? s.toUpperCase() : s;
  }
  return String(n);
}

function pseudoText(content: string, el: Element) {
  if (!content || content === 'none' || content === 'normal') return null;
  const index = el.parentElement ? [...el.parentElement.children].filter((c) => c.tagName === el.tagName).indexOf(el) + 1 : 1;
  const parts = [...content.matchAll(TOKEN)];
  if (!parts.length) return null;
  return parts.map((m) => (m[0].startsWith('"') ? m[1].replace(/\\(.)/g, '$1') : numeral(index, m[2]))).join('');
}

function materializePseudo(doc: Document) {
  const win = doc.defaultView!;
  const jobs: [HTMLElement, '::before' | '::after', string, CSSStyleDeclaration][] = [];
  doc.querySelectorAll<HTMLElement>('.slide *').forEach((el) => {
    for (const pseudo of ['::before', '::after'] as const) {
      const cs = win.getComputedStyle(el, pseudo);
      const text = pseudoText(cs.content, el);
      if (text !== null) jobs.push([el, pseudo, text, cs]);
    }
  });
  if (!jobs.length) return;
  const rules: string[] = [];
  jobs.forEach(([el, pseudo, text, cs], i) => {
    const span = doc.createElement('span');
    for (let k = 0; k < cs.length; k += 1) {
      const prop = cs[k];
      if (prop === 'content' || prop.startsWith('animation') || prop.startsWith('transition')) continue;
      span.style.setProperty(prop, cs.getPropertyValue(prop));
    }
    span.textContent = text;
    span.setAttribute('data-ol-pseudo', '');
    if (pseudo === '::before') el.insertBefore(span, el.firstChild);
    else el.appendChild(span);
    el.setAttribute(`data-ol-p${i}`, '');
    rules.push(`[data-ol-p${i}]${pseudo}{content:none !important}`);
  });
  const st = doc.createElement('style');
  st.textContent = rules.join('');
  doc.head.appendChild(st);
}

const LINE_PROPS = ['color', 'font-weight', 'font-style', 'font-size', 'text-decoration-line', 'text-transform', 'letter-spacing', 'background-color'];

function textNodes(el: Element) {
  const out: Text[] = [];
  const walk = el.ownerDocument.createTreeWalker(el, NodeFilter.SHOW_TEXT);
  for (let n = walk.nextNode(); n; n = walk.nextNode()) if (n.textContent) out.push(n as Text);
  return out;
}

function wrapRange(doc: Document, node: Text, end: number, props: Record<string, string>) {
  const head = end < node.length ? (node.splitText(end), node) : node;
  const span = doc.createElement('span');
  Object.entries(props).forEach(([k, v]) => span.style.setProperty(k, v));
  head.parentNode!.insertBefore(span, head);
  span.appendChild(head);
}

function firstLines(doc: Document) {
  const win = doc.defaultView!;
  doc.querySelectorAll<HTMLElement>('.slide *').forEach((el) => {
    const base = win.getComputedStyle(el);
    for (const pseudo of ['::first-line', '::first-letter'] as const) {
      const cs = win.getComputedStyle(el, pseudo);
      const props: Record<string, string> = {};
      LINE_PROPS.forEach((p) => { const v = cs.getPropertyValue(p); if (v && v !== base.getPropertyValue(p)) props[p] = v; });
      if (!Object.keys(props).length) continue;
      const nodes = textNodes(el).filter((n) => n.textContent!.trim());
      if (!nodes.length) continue;
      if (pseudo === '::first-letter') {
        const n = nodes[0];
        const i = n.textContent!.search(/\S/);
        if (i > 0) n.splitText(i);
        wrapRange(doc, i > 0 ? (n.nextSibling as Text) : n, 1, props);
        continue;
      }
      const range = doc.createRange();
      let top: number | null = null;
      const cuts: [Text, number][] = [];
      outer: for (const n of nodes) {
        for (let i = 0; i < n.length; i += 1) {
          if (!n.textContent![i].trim()) continue;
          range.setStart(n, i);
          range.setEnd(n, i + 1);
          const r = range.getClientRects()[0];
          if (!r) continue;
          if (top === null) top = r.top;
          else if (r.top - top > r.height / 2) { cuts.push([n, i]); break outer; }
        }
        cuts.push([n, n.length]);
      }
      cuts.forEach(([n, end]) => { if (end > 0) wrapRange(doc, n, end, props); });
    }
  });
}

function available(win: Window, family: string) {
  const c = ctx();
  const sample = 'mmmmmmmmmmlliWWQ@#0123456789';
  const width = (font: string) => { c.font = font; return c.measureText(sample).width; };
  const quoted = `"${family.replace(/"/g, '')}"`;
  return ['monospace', 'serif', 'sans-serif'].some((g) => width(`72px ${quoted}, ${g}`) !== width(`72px ${g}`));
}

export function concreteFamily(stack: string, win: Window = window): string | null {
  for (const raw of splitTop(stack)) {
    const name = raw.trim().replace(/^["']|["']$/g, '');
    const key = name.toLowerCase();
    if (!name || SYSTEM.has(key)) continue;
    if (GENERIC[key]) return GENERIC[key];
    if (available(win, name)) return name;
  }
  return null;
}

function pinFonts(doc: Document) {
  const win = doc.defaultView!;
  const memo = new Map<string, string | null>();
  doc.querySelectorAll<HTMLElement>('.slide, .slide *').forEach((el) => {
    const stack = win.getComputedStyle(el).fontFamily;
    if (!memo.has(stack)) memo.set(stack, concreteFamily(stack, win));
    const family = memo.get(stack);
    if (family) el.style.setProperty('font-family', `"${family}"`, 'important');
  });
}

export function normalizeForPptx(doc: Document) {
  materializePseudo(doc);
  firstLines(doc);
  pinFonts(doc);
  flattenText(doc);
}
