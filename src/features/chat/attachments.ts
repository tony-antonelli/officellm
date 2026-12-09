import { assetUrl, baseName, isImagePath, newLocalId } from '../../shared/format';
import { getT } from '../../shared/i18n';
import type { FileRef, FileStat, Resource } from '../../shared/types';

export type PdfSource = { file: string; startLine: number; endLine: number; coverage: number };

export type PdfAttachment = {
  id: string; type: 'text' | 'region'; page: number; label: string; section: string; text: string;
  url?: string | null; path?: string | null; source?: PdfSource | null;
};
export type FileAttachment = { id: string; type: 'file'; path: string; name: string; size: number; isImage: boolean; preview?: string };
export type SlideAttachment = {
  id: string; type: 'slide'; mode: 'element' | 'region'; slide: number; file: string; title: string;
  selector: string; line: number | null; text: string; html: string; box: { x: number; y: number; w: number; h: number };
};
export type ReelAttachment = {
  id: string; type: 'reel'; scene: number; file: string; t: number; local: number; duration: number; text: string;
};
export type SheetAttachment = {
  id: string; type: 'sheet'; sheet: string; file: string; range: string; firstLine: number; lastLine: number;
  text: string; cells: string[]; more: number;
};
export type Attachment = PdfAttachment | FileAttachment | SlideAttachment | ReelAttachment | SheetAttachment;

export type Display = {
  text: string;
  attachments: ({ where: string; text: string; url: string | null } | { kind: 'file'; name: string; url: string })[];
  images: string[];
};

const lines = (s: PdfSource) => `${s.startLine}${s.endLine > s.startLine ? `–${s.endLine}` : ''}`;

export function whereText(a: { label: string; section?: string; source?: PdfSource | null }) {
  const src = a.source ? ` · ${a.source.file}:${lines(a.source)}` : '';
  return `${getT().chat.page(a.label)}${a.section ? ` · ${a.section}` : ''}${src}`;
}

export function fileAttachment(f: FileStat, name = baseName(f.path)): FileAttachment {
  const img = isImagePath(f.path);
  return { id: newLocalId(), type: 'file', path: f.path, name, size: f.size, isImage: img, preview: img ? assetUrl(f.path) : undefined };
}

export const filesToAttachments = (stats: FileStat[]) => stats.filter((f) => !f.isDir).map((f) => fileAttachment(f));

export function resourceAttachment(projectDir: string, r: Resource): Attachment {
  if (r.kind === 'link') {
    const desc = r.description ? ` — ${r.description}` : '';
    return { id: r.id, type: 'text', page: 0, label: '-', section: '', text: `Link tài nguyên "${r.title}": ${r.url}${desc}` };
  }
  return { ...fileAttachment({ path: `${projectDir}/${r.path}`, exists: true, isDir: false, size: 0 }, r.title || r.path), id: r.id };
}

const isPdf = (a: Attachment): a is PdfAttachment => a.type === 'text' || a.type === 'region';
const isSlide = (a: Attachment): a is SlideAttachment => a.type === 'slide';
const isReel = (a: Attachment): a is ReelAttachment => a.type === 'reel';

export function reelWhere(a: ReelAttachment) {
  return `${getT().reels.scene(a.scene)} · ${a.file} · ${a.local.toFixed(1)}s`;
}

function reelPart(a: ReelAttachment, i: number) {
  const out = [`[Frame selected in the reel #${i + 1}]`];
  out.push(`- Scene ${a.scene}, file ${a.file}, scene length ${a.duration}s`);
  out.push(`- Time: ${a.t.toFixed(2)}s in the whole reel, ${a.local.toFixed(2)}s into this scene`);
  if (a.text) out.push('- Text on screen at that moment:', ...a.text.split('\n').map((l) => `  > ${l}`));
  return out.join('\n');
}

export function slideWhere(a: SlideAttachment) {
  return `${getT().chat.slide(a.slide)}${a.title ? ` · ${a.title}` : ''} · ${a.file}${a.line ? `:${a.line}` : ''}`;
}

function slidePart(a: SlideAttachment, i: number) {
  const out = [`[${a.mode === 'region' ? 'Region marked on a slide' : 'Element selected on a slide'} #${i + 1}]`];
  out.push(`- Slide ${a.slide}${a.title ? ` ("${a.title}")` : ''}, file ${a.file}${a.line ? `, around line ${a.line}` : ''}`);
  out.push(`- ${a.mode === 'region' ? 'Elements in the region' : 'Element'}: ${a.selector}`);
  out.push(`- Position on the 1920×1080 frame: x=${a.box.x}, y=${a.box.y}, width ${a.box.w}, height ${a.box.h}`);
  if (a.text) out.push('- Text shown on the slide:', ...a.text.split('\n').map((l) => `  > ${l}`));
  out.push('- Current HTML:', '```html', a.html, '```');
  return out.join('\n');
}
const isFile = (a: Attachment): a is FileAttachment => a.type === 'file';
const isSheet = (a: Attachment): a is SheetAttachment => a.type === 'sheet';

export function sheetWhere(a: SheetAttachment) {
  return `${a.sheet} · ${a.range}`;
}

function sheetPart(a: SheetAttachment, i: number) {
  const lines = a.firstLine === a.lastLine ? `line ${a.firstLine}` : `lines ${a.firstLine}–${a.lastLine}`;
  const out = [`[Range selected in the spreadsheet #${i + 1}]`];
  out.push(`- Sheet "${a.sheet}", range ${a.range} (file ${a.file}, ${lines})`);
  if (a.cells.length) out.push('- Cells (address: what the cell contains → what it shows):', ...a.cells.map((c) => `  ${c.replace(/\n/g, ' ')}`));
  else out.push('- The range is empty.');
  if (a.more) out.push(`- …and ${a.more} more filled cells in the range; read the file for the rest.`);
  return out.join('\n');
}

export function composePrompt(text: string, atts: Attachment[]) {
  const slides = [...atts.filter(isSlide).map(slidePart), ...atts.filter(isReel).map(reelPart), ...atts.filter(isSheet).map(sheetPart)];
  const parts = atts.filter(isPdf).map((a, i) => {
    const out = [`[${a.type === 'region' ? 'Region marked on the PDF' : 'Text selected on the PDF'} #${i + 1}]`];
    out.push(`- Page: printed page number "${a.label}" (page ${a.page} of the PDF)`);
    if (a.section) out.push(`- Section: ${a.section}`);
    if (a.source) out.push(`- Likely source: ${a.source.file}, lines ${lines(a.source)} (${a.source.coverage}% match)`);
    else out.push('- Source: not located automatically, search for the content below');
    if (a.text) out.push('- Text:', ...a.text.split('\n').map((l) => `  > ${l}`));
    else out.push('- This region has no text (a figure, a drawn table or blank space).');
    if (a.path) out.push(`- Snapshot of the region: ${a.path}`);
    return out.join('\n');
  });
  return [...slides, ...parts, text].filter(Boolean).join('\n\n');
}

export function packMessage(text: string, atts: Attachment[]): { prompt: string; display: Display; files: FileRef[] } {
  const files = atts.filter(isFile);
  const regions = atts.filter(isPdf).filter((a) => a.type === 'region' && a.path);
  return {
    prompt: composePrompt(text, atts),
    display: {
      text,
      attachments: [
        ...atts.filter(isSlide).map((a) => ({ where: slideWhere(a), text: a.text || a.selector, url: null })),
        ...atts.filter(isReel).map((a) => ({ where: reelWhere(a), text: a.text, url: null })),
        ...atts.filter(isSheet).map((a) => ({ where: sheetWhere(a), text: a.text, url: null })),
        ...atts.filter(isPdf).map((a) => ({ where: whereText(a), text: a.text, url: a.path || null })),
        ...files.filter((f) => !f.isImage).map((f) => ({ kind: 'file' as const, name: f.name, url: f.path })),
      ],
      images: files.filter((f) => f.isImage).map((f) => f.path),
    },
    files: [
      ...files.map((f) => ({ path: f.path, name: f.name })),
      ...regions.map((r) => ({ path: r.path!, name: baseName(r.path!), mime: 'image/png' })),
    ],
  };
}

export function displayAssets(d: { text?: string; attachments?: any[]; images?: string[] }) {
  return {
    text: d.text || '',
    attachments: (d.attachments || []).map((a) => ({ ...a, url: a.url && (a.kind === 'file' ? null : assetUrl(a.url)) })),
    images: (d.images || []).map(assetUrl),
  };
}
