import * as pdfjsLib from 'pdfjs-dist';
import workerUrl from 'pdfjs-dist/build/pdf.worker.mjs?url';
import { filesApi, type DocPicture } from '../../shared/api/client';
import { onRuntimeProgress } from '../../shared/api/events';

pdfjsLib.GlobalWorkerOptions.workerSrc = workerUrl;

const SCALE = 3;
const MAX_SIDE = 4000;

export type DocFormat = 'docx' | 'md';
export type DocStage = { kind: 'download'; percent: number } | { kind: 'convert' };

export async function rasterise(base64: string): Promise<DocPicture[]> {
  const data = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
  const doc = await pdfjsLib.getDocument({ data }).promise;
  try {
    const out: DocPicture[] = [];
    for (let n = 1; n <= doc.numPages; n++) {
      const page = await doc.getPage(n);
      const size = page.getViewport({ scale: 1 });
      const scale = Math.min(SCALE, MAX_SIDE / Math.max(size.width, size.height));
      const viewport = page.getViewport({ scale });
      const canvas = document.createElement('canvas');
      canvas.width = Math.max(1, Math.ceil(viewport.width));
      canvas.height = Math.max(1, Math.ceil(viewport.height));
      await page.render({ canvasContext: canvas.getContext('2d')!, viewport }).promise;
      out.push({ data: canvas.toDataURL('image/png').split(',')[1], width: size.width });
      canvas.width = 0;
      canvas.height = 0;
    }
    return out;
  } finally {
    void doc.destroy();
  }
}

export async function exportDoc(path: string, format: DocFormat, dest: string, onStage: (s: DocStage) => void): Promise<string[]> {
  onStage({ kind: 'convert' });
  const stop = onRuntimeProgress((p) => {
    if (p.id !== 'pandoc') return;
    onStage(p.stage === 'done' ? { kind: 'convert' } : { kind: 'download', percent: p.total ? Math.round((p.done / p.total) * 100) : 0 });
  });
  try {
    const { id, figures } = await filesApi.exportDocPrepare(path);
    onStage({ kind: 'convert' });
    return await filesApi.exportDocFinish(id, format, figures ? await rasterise(figures) : [], dest);
  } finally {
    stop();
  }
}
