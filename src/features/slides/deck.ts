import runtimeCss from '../../../resources/slides/runtime.css?raw';
import { filesApi } from '../../shared/api/client';
import { assetUrl } from '../../shared/format';
import type { SourceFile } from '../../shared/types';
import { assetRefs, rememberOrigin, rewriteRefs, type Assets } from './assets';
import { arrange, hiddenFiles } from './hidden';
import { readNotes } from './notes';

export const SLIDE_W = 1920;
export const SLIDE_H = 1080;

export type Deck = { title: string; theme: string; slides: string[]; [key: string]: unknown };
export type Slide = { file: string; html: string; notes: string; title: string; missing: boolean; hidden: boolean };
export type DeckData = { deck: Deck | null; theme: string; slides: Slide[]; error: string; texts: Record<string, string>; assets: Assets };

export const EMPTY_DECK: DeckData = { deck: null, theme: '', slides: [], error: '', texts: {}, assets: {} };

const plain = (s: string) => s.replace(/<[^>]+>/g, ' ').replace(/&nbsp;/g, ' ').replace(/\s+/g, ' ').trim();

export function slideTitle(html: string) {
  const m = html.match(/<(h1|h2|h3)\b[^>]*>([\s\S]*?)<\/\1>/i);
  return m ? plain(m[2]) : '';
}

export function parseDeck(files: SourceFile[], main: string): DeckData {
  const texts: Record<string, string> = {};
  for (const f of files) texts[f.file] = f.text;
  const raw = texts[main];
  if (raw === undefined) return { ...EMPTY_DECK, texts, error: main };
  let deck: Deck;
  try {
    const d = JSON.parse(raw);
    deck = { ...d, title: String(d.title || ''), theme: String(d.theme || ''), slides: Array.isArray(d.slides) ? d.slides.map(String) : [] };
  } catch (e) {
    return { ...EMPTY_DECK, texts, error: `${main}: ${e instanceof Error ? e.message : String(e)}` };
  }
  const off = hiddenFiles(deck.hidden);
  const slides = deck.slides.map((file) => {
    const hidden = off.has(file);
    const html = texts[file];
    if (html === undefined) return { file, html: '', notes: '', title: '', missing: true, hidden };
    return { file, html, notes: readNotes(html), title: slideTitle(html), missing: false, hidden };
  });
  return { deck, theme: deck.theme ? texts[deck.theme] || '' : '', slides, error: '', texts, assets: {} };
}

export async function loadAssets(path: string, data: DeckData): Promise<Assets> {
  const files = assetRefs([data.theme, ...data.slides.map((x) => x.html)]);
  if (!files.length) return {};
  const found = await filesApi.slideAssets(path, files).catch(() => ({}) as Assets);
  for (const [file, at] of Object.entries(found)) rememberOrigin(at, file);
  return found;
}

export function assetLink(file: string, dir: string, assets: Assets) {
  const at = assets[file];
  if (at?.startsWith('blob:')) return at;
  return assetUrl(`${dir}/${file}`) + (at ? `?v=${at}` : '');
}

export const resolveAssets = (text: string, dir: string, assets: Assets) => rewriteRefs(text, (file) => assetLink(file, dir, assets));

export function slideDocument(slide: Slide, theme: string, dir: string, assets: Assets) {
  return `<!doctype html><html><head><meta charset="utf-8"><style>html,body{margin:0;width:${SLIDE_W}px;height:${SLIDE_H}px;overflow:hidden;background:#fff}${runtimeCss}</style><style>${resolveAssets(theme, dir, assets)}</style></head><body>${resolveAssets(slide.html, dir, assets)}</body></html>`;
}

export function prepareDocument(doc: Document) {
  doc.querySelectorAll<HTMLElement>('[data-delay],[data-duration]').forEach((el) => {
    const d = el.getAttribute('data-delay');
    const u = el.getAttribute('data-duration');
    if (d) el.style.setProperty('--ol-delay', `${parseFloat(d) || 0}ms`);
    if (u) el.style.setProperty('--ol-dur', `${parseFloat(u) || 0}ms`);
  });
}

export function stepsOf(doc: Document): HTMLElement[] {
  return [...doc.querySelectorAll<HTMLElement>('[data-step]')]
    .map((el, i) => ({ el, i, n: parseFloat(el.getAttribute('data-step') || '') || 0 }))
    .sort((a, b) => a.n - b.n || a.i - b.i)
    .map((x) => x.el);
}

export function transitionOf(doc: Document) {
  return doc.querySelector('.slide')?.getAttribute('data-transition') || 'fade';
}

export async function saveDeck(path: string, main: string, deck: Deck, slides: string[], hidden = hiddenFiles(deck.hidden), base?: string) {
  await filesApi.writeSource(path, main, `${JSON.stringify(arrange(deck, slides, hidden), null, 2)}\n`, base);
}

export function uniqueSlideFile(existing: string[], base: string) {
  const taken = new Set(existing);
  const stem = base.replace(/^slides\//, '').replace(/\.html$/, '').replace(/^\d+-/, '') || 'slide';
  const next = existing.reduce((n, f) => Math.max(n, parseInt(f.match(/slides\/(\d+)/)?.[1] || '0', 10)), 0) + 1;
  for (let i = next; ; i++) {
    const f = `slides/${String(i).padStart(2, '0')}-${stem}.html`;
    if (!taken.has(f)) return f;
  }
}

export const BLANK_SLIDE = `<section class="slide">
  <h2 class="heading" data-anim="rise">Tiêu đề slide</h2>
  <p class="lead" data-anim="fade" data-delay="200">Nội dung</p>
</section>
`;

export function lineOf(text: string, el: Element): number | null {
  const lines = (i: number) => text.slice(0, i).split('\n').length;
  const own = [...el.childNodes].filter((n) => n.nodeType === 3).map((n) => n.textContent || '').join(' ').replace(/\s+/g, ' ').trim();
  if (own.length >= 3) {
    const i = text.indexOf(own.slice(0, 40));
    if (i >= 0) return lines(i);
  }
  const cls = el.getAttribute('class');
  if (cls) {
    const i = text.indexOf(`class="${cls}"`);
    if (i >= 0) return lines(i);
  }
  const words = plain(el.textContent || '').slice(0, 30);
  if (words.length >= 3) {
    const i = text.indexOf(words);
    if (i >= 0) return lines(i);
  }
  return null;
}

export function selectorOf(el: Element): string {
  const parts: string[] = [];
  let cur: Element | null = el;
  while (cur && cur.tagName !== 'BODY' && parts.length < 6) {
    let part = cur.tagName.toLowerCase();
    const cls = [...cur.classList].filter((c) => !c.startsWith('ol-')).slice(0, 2);
    if (cls.length) part += `.${cls.join('.')}`;
    const parent: Element | null = cur.parentElement;
    if (parent && !cur.classList.contains('slide')) {
      const same = [...parent.children].filter((c) => c.tagName === cur!.tagName);
      if (same.length > 1) part += `:nth-of-type(${same.indexOf(cur) + 1})`;
    }
    parts.unshift(part);
    if (cur.classList.contains('slide')) break;
    cur = parent;
  }
  return parts.join(' > ');
}

export function cleanHtml(el: Element, limit = 1500) {
  const c = el.cloneNode(true) as Element;
  c.querySelectorAll('*').forEach((x) => { x.classList.remove('ol-shown'); x.removeAttribute('style'); if (!x.getAttribute('class')) x.removeAttribute('class'); });
  const s = c.outerHTML.replace(/ style="[^"]*"/, '').replace(/ data-step=""/g, ' data-step');
  return s.length > limit ? `${s.slice(0, limit)}…` : s;
}

export const textOf = (el: Element) => plain(el.textContent || '');
