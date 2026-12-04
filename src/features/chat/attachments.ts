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
export type Attachment = PdfAttachment | FileAttachment | SlideAttachment;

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

export function slideWhere(a: SlideAttachment) {
  return `${getT().chat.slide(a.slide)}${a.title ? ` · ${a.title}` : ''} · ${a.file}${a.line ? `:${a.line}` : ''}`;
}

function slidePart(a: SlideAttachment, i: number) {
  const out = [`[${a.mode === 'region' ? 'Vùng khoanh trên slide' : 'Phần tử chọn trên slide'} #${i + 1}]`];
  out.push(`- Slide ${a.slide}${a.title ? ` ("${a.title}")` : ''}, tệp ${a.file}${a.line ? `, quanh dòng ${a.line}` : ''}`);
  out.push(`- ${a.mode === 'region' ? 'Các phần tử trong vùng' : 'Phần tử'}: ${a.selector}`);
  out.push(`- Vị trí trên khung 1920×1080: x=${a.box.x}, y=${a.box.y}, rộng ${a.box.w}, cao ${a.box.h}`);
  if (a.text) out.push('- Chữ hiện trên slide:', ...a.text.split('\n').map((l) => `  > ${l}`));
  out.push('- HTML hiện tại:', '```html', a.html, '```');
  return out.join('\n');
}
const isFile = (a: Attachment): a is FileAttachment => a.type === 'file';

export function composePrompt(text: string, atts: Attachment[]) {
  const slides = atts.filter(isSlide).map(slidePart);
  const parts = atts.filter(isPdf).map((a, i) => {
    const out = [`[${a.type === 'region' ? 'Vùng khoanh trên PDF' : 'Đoạn bôi đen trên PDF'} #${i + 1}]`];
    out.push(`- Trang: số in ở chân trang "${a.label}" (trang thứ ${a.page} của PDF)`);
    if (a.section) out.push(`- Nằm trong: ${a.section}`);
    if (a.source) out.push(`- Nguồn có khả năng: ${a.source.file}, dòng ${lines(a.source)} (khớp ${a.source.coverage}%)`);
    else out.push('- Nguồn: chưa tự định vị được, hãy tìm theo nội dung bên dưới');
    if (a.text) out.push('- Nội dung chữ:', ...a.text.split('\n').map((l) => `  > ${l}`));
    else out.push('- Vùng này không có chữ (hình, bảng vẽ hoặc khoảng trống).');
    if (a.path) out.push(`- Ảnh chụp vùng: ${a.path}`);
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
