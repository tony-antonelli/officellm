import { prepareDocument, SLIDE_H, SLIDE_W, slideDocument, stepsOf, transitionOf, type DeckData } from './deck';
import { kindOf, retime, TAG_BASE, type Item, type Plan } from './timing';

const TRANSITIONS: Record<string, string> = { fade: 'fade', push: 'push', wipe: 'wipe', zoom: 'zoom', slide: 'push', none: '' };
const WIDE_W = 13.333;
const WIDE_H = 7.5;
const DEFAULT_DUR = 700;
const TOKEN = /"((?:[^"\\]|\\.)*)"|counters?\(\s*[\w-]+\s*(?:,\s*([\w-]+)\s*)?\)/g;

const ms = (v: string | null) => Math.max(0, Math.round(parseFloat(v || '') || 0));

function numeral(n: number, style = 'decimal') {
  if (style === 'decimal-leading-zero') return String(n).padStart(2, '0');
  if (style === 'lower-alpha' || style === 'lower-latin') return String.fromCharCode(96 + n);
  if (style === 'upper-alpha' || style === 'upper-latin') return String.fromCharCode(64 + n);
  return String(n);
}

function counters(doc: Document) {
  const win = doc.defaultView!;
  const fixes: [HTMLElement, string, string][] = [];
  doc.querySelectorAll<HTMLElement>('.slide *').forEach((el) => {
    for (const pseudo of ['::before', '::after']) {
      const content = win.getComputedStyle(el, pseudo).content;
      if (!content || !content.includes('counter(')) continue;
      const index = el.parentElement ? [...el.parentElement.children].filter((c) => c.tagName === el.tagName).indexOf(el) + 1 : 1;
      const text = [...content.matchAll(TOKEN)].map((m) => (m[0].startsWith('"') ? m[1].replace(/\\(.)/g, '$1') : numeral(index, m[2]))).join('');
      fixes.push([el, pseudo, text]);
    }
  });
  if (!fixes.length) return;
  const css = fixes.map(([el, pseudo, text], i) => {
    el.setAttribute(`data-ol-c${i}`, '');
    return `[data-ol-c${i}]${pseudo}{content:${JSON.stringify(text)} !important}`;
  }).join('');
  const st = doc.createElement('style');
  st.textContent = css;
  doc.head.appendChild(st);
}

function splitLists(doc: Document) {
  doc.querySelectorAll('ul, ol').forEach((list) => {
    if (!list.querySelector(':scope > li[data-step], :scope > li[data-anim]')) return;
    const pin = doc.createElementNS('http://www.w3.org/2000/svg', 'svg');
    pin.setAttribute('width', '0');
    pin.setAttribute('height', '0');
    pin.setAttribute('style', 'position:absolute;width:0;height:0;overflow:hidden');
    list.appendChild(pin);
  });
}

export function markForPptx(doc: Document): { root: HTMLElement; plan: Plan } | null {
  const root = doc.querySelector<HTMLElement>('.slide');
  if (!root) return null;
  doc.querySelectorAll('.notes').forEach((n) => n.setAttribute('data-pptx-notes', ''));
  counters(doc);
  splitLists(doc);
  const steps = stepsOf(doc);
  const stepSet = new Set(steps);
  const moving = [...doc.querySelectorAll<HTMLElement>('[data-anim],[data-step]')].filter((el) => !el.closest('.notes'));
  const items = new Map<HTMLElement, Item>();
  moving.forEach((el, tag) => {
    const kind = kindOf(el.getAttribute('data-anim'));
    if (kind === 'none' && !stepSet.has(el)) return;
    el.classList.add('fade-in', 'animate-trigger-with', `animate-duration-[${TAG_BASE + tag}]`);
    items.set(el, { tag, kind, dur: ms(el.getAttribute('data-duration')) || DEFAULT_DUR, delay: ms(el.getAttribute('data-delay')) });
  });
  const owner = (el: HTMLElement) => steps.find((s) => s !== el && s.contains(el));
  const plan: Plan = { auto: [], steps: steps.map((s) => (items.has(s) ? [items.get(s)!] : [])) };
  for (const [el, it] of items) {
    if (stepSet.has(el)) continue;
    const host = owner(el);
    if (host) plan.steps[steps.indexOf(host)].push(it);
    else plan.auto.push(it);
  }
  const tr = TRANSITIONS[transitionOf(doc)] ?? 'fade';
  if (tr) root.classList.add(`slide-transition-${tr}`);
  return { root, plan };
}

async function polish(blob: Blob, plans: Plan[]) {
  const { default: JSZip } = await import('jszip');
  const zip = await JSZip.loadAsync(await blob.arrayBuffer());
  for (const [i, plan] of plans.entries()) {
    const name = `ppt/slides/slide${i + 1}.xml`;
    const f = zip.file(name);
    if (f) zip.file(name, retime(await f.async('string'), plan));
  }
  return zip.generateAsync({ type: 'blob', mimeType: 'application/vnd.openxmlformats-officedocument.presentationml.presentation', compression: 'DEFLATE' });
}

function mount(html: string): Promise<HTMLIFrameElement> {
  return new Promise((resolve, reject) => {
    const f = document.createElement('iframe');
    f.setAttribute('aria-hidden', 'true');
    f.style.cssText = `position:fixed;left:-${SLIDE_W * 2}px;top:0;width:${SLIDE_W}px;height:${SLIDE_H}px;border:0;pointer-events:none`;
    f.onload = () => resolve(f);
    f.onerror = () => reject(new Error('slide frame failed'));
    f.srcdoc = html;
    document.body.appendChild(f);
  });
}

async function settle(doc: Document) {
  await doc.fonts?.ready.catch(() => {});
  await Promise.all([...doc.images].map((img) => (img.complete ? null : new Promise((r) => { img.onload = img.onerror = r; }))));
  await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
}

export async function deckToPptx(data: DeckData, dir: string, onProgress?: (done: number, total: number) => void): Promise<Blob> {
  const { exportToPptx } = await import('dom-to-pptx');
  const slides = data.slides.filter((s) => !s.missing);
  const frames: HTMLIFrameElement[] = [];
  try {
    const roots: HTMLElement[] = [];
    const plans: Plan[] = [];
    for (const [i, s] of slides.entries()) {
      const f = await mount(slideDocument(s, data.theme, dir));
      frames.push(f);
      const doc = f.contentDocument!;
      prepareDocument(doc);
      doc.body.classList.add('ol-static');
      await settle(doc);
      const marked = markForPptx(doc);
      if (marked) { roots.push(marked.root); plans.push(marked.plan); }
      onProgress?.(i + 1, slides.length);
    }
    const out = await exportToPptx(roots, {
      skipDownload: true, width: WIDE_W, height: WIDE_H, svgAsVector: true, autoEmbedFonts: false,
      lang: document.documentElement.lang || 'vi-VN',
    });
    return await polish(out as Blob, plans);
  } finally {
    frames.forEach((f) => f.remove());
  }
}
