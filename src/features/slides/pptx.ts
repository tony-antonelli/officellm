import { SLIDE_H, SLIDE_W, slideDocument, transitionOf, type DeckData } from './deck';
import { slidePart, type OwnerCue, type OwnerPlan, type SlidePart } from './drawing';
import { normalizeForPptx } from './fidelity';
import { motion } from './motion';
import { buildScene } from './scene';

const MIME = 'application/vnd.openxmlformats-officedocument.presentationml.presentation';
const REL_IMAGE = 'http://schemas.openxmlformats.org/officeDocument/2006/relationships/image';
const TYPES: Record<string, string> = { png: 'image/png', jpeg: 'image/jpeg', gif: 'image/gif', svg: 'image/svg+xml' };
const EMPTY_RELS = '<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"></Relationships>';

type Built = { part: SlidePart; notes: string; hidden?: boolean };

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

function planOf(root: HTMLElement, owners: HTMLElement[]): OwnerPlan {
  const p = motion.plan(root);
  const cue = (el: HTMLElement): OwnerCue[] => {
    const owner = owners.indexOf(el);
    const anim = motion.parse(el);
    if (owner < 0 || !anim) return [];
    return [{ owner, cue: { anim, tracks: motion.tracks(anim, motion.boxOf(el, root)) } }];
  };
  return { auto: p.auto.flatMap(cue), steps: p.steps.map((g) => g.flatMap(cue)) };
}

export async function slideToPart(doc: Document, index: number, lang: string): Promise<Built | null> {
  doc.body.classList.add('ol-static');
  await settle(doc);
  normalizeForPptx(doc);
  await settle(doc);
  const root = doc.querySelector<HTMLElement>('.slide');
  if (!root) return null;
  const scene = await buildScene(root);
  return { part: slidePart(scene, planOf(root, scene.owners), transitionOf(doc), index, lang), notes: scene.notes };
}

async function pack(built: Built[], title: string) {
  const { default: PptxGenJS } = await import('pptxgenjs');
  const { default: JSZip } = await import('jszip');
  const pres = new PptxGenJS();
  pres.defineLayout({ name: 'OL169', width: 12192000 / 914400, height: 6858000 / 914400 });
  pres.layout = 'OL169';
  if (title) pres.title = title;
  for (const b of built) {
    const s = pres.addSlide();
    if (b.notes) s.addNotes(b.notes);
  }
  const shell = (await pres.write({ outputType: 'arraybuffer' })) as ArrayBuffer;
  const zip = await JSZip.loadAsync(shell);
  const exts = new Set<string>();
  for (const [i, { part, hidden }] of built.entries()) {
    const n = i + 1;
    zip.file(`ppt/slides/slide${n}.xml`, hidden ? part.xml.replace('<p:sld ', '<p:sld show="0" ') : part.xml);
    const relPath = `ppt/slides/_rels/slide${n}.xml.rels`;
    const old = (await zip.file(relPath)?.async('string')) ?? EMPTY_RELS;
    const keep = [...old.matchAll(/<Relationship\b[^>]*\/>/g)].map((m) => m[0]).filter((r) => !r.includes(`Type="${REL_IMAGE}"`));
    const ours = part.rels.map((r) => `<Relationship Id="${r.id}" Type="${REL_IMAGE}" Target="${r.target}"/>`);
    zip.file(relPath, `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">${[...keep, ...ours].join('')}</Relationships>`);
    for (const m of part.media) {
      zip.file(`ppt/media/${m.name}`, m.data);
      exts.add(m.name.slice(m.name.lastIndexOf('.') + 1));
    }
  }
  const ctFile = zip.file('[Content_Types].xml');
  if (ctFile) {
    const ct = await ctFile.async('string');
    const add = [...exts].filter((e) => TYPES[e] && !new RegExp(`Extension="${e}"`, 'i').test(ct)).map((e) => `<Default Extension="${e}" ContentType="${TYPES[e]}"/>`).join('');
    if (add) zip.file('[Content_Types].xml', ct.replace(/<Types\b[^>]*>/, (m) => m + add));
  }
  return zip.generateAsync({ type: 'blob', mimeType: MIME, compression: 'DEFLATE' });
}

export async function deckToPptx(data: DeckData, dir: string, onProgress?: (done: number, total: number) => void): Promise<Blob> {
  const slides = data.slides.filter((s) => !s.missing);
  const lang = document.documentElement.lang?.startsWith('en') ? 'en-US' : 'vi-VN';
  const built: Built[] = [];
  for (const [i, s] of slides.entries()) {
    const f = await mount(slideDocument(s, data.theme, dir, data.assets));
    try {
      const out = await slideToPart(f.contentDocument!, i + 1, lang);
      if (out) built.push({ ...out, hidden: s.hidden });
    } finally {
      f.remove();
    }
    onProgress?.(i + 1, slides.length);
  }
  return pack(built, data.deck?.title || '');
}
