import * as pdfjsLib from 'pdfjs-dist';
import workerUrl from 'pdfjs-dist/build/pdf.worker.mjs?url';
import { filesApi } from '../../shared/api/client';

pdfjsLib.GlobalWorkerOptions.workerSrc = workerUrl;
const cache = new Map<string, Promise<string | null>>();
let queue: Promise<unknown> = Promise.resolve();

export async function renderThumbnail(project: string, width = 360): Promise<string | null> {
  let doc: pdfjsLib.PDFDocumentProxy | null = null;
  try {
    const data = new Uint8Array(await filesApi.readPdf(project));
    doc = await pdfjsLib.getDocument({ data }).promise;
    const page = await doc.getPage(1);
    const vp1 = page.getViewport({ scale: 1 });
    const vp = page.getViewport({ scale: width / vp1.width });
    const canvas = document.createElement('canvas');
    canvas.width = vp.width; canvas.height = vp.height;
    await page.render({ canvasContext: canvas.getContext('2d')!, viewport: vp }).promise;
    return canvas.toDataURL('image/jpeg', 0.82);
  } catch { return null; } finally { void doc?.destroy(); }
}

export function thumbnail(project: string): Promise<string | null> {
  if (!cache.has(project)) {
    const job = queue.then(async () => {
      let doc: pdfjsLib.PDFDocumentProxy | null = null;
      try {
        const data = new Uint8Array(await filesApi.readPdf(project));
        doc = await pdfjsLib.getDocument({ data }).promise;
        const page = await doc.getPage(1);
        const vp1 = page.getViewport({ scale: 1 });
        const vp = page.getViewport({ scale: 360 / vp1.width });
        const canvas = document.createElement('canvas');
        canvas.width = vp.width; canvas.height = vp.height;
        await page.render({ canvasContext: canvas.getContext('2d')!, viewport: vp }).promise;
        return canvas.toDataURL('image/jpeg', 0.82);
      } catch { return null; } finally { void doc?.destroy(); }
    });
    queue = job;
    cache.set(project, job);
  }
  return cache.get(project)!;
}
