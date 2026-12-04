// Ảnh thu nhỏ trang đầu của PDF cho thẻ dự án ở Trang chủ.
import * as pdfjsLib from 'pdfjs-dist';
import workerUrl from 'pdfjs-dist/build/pdf.worker.mjs?url';
import { api } from './api';

pdfjsLib.GlobalWorkerOptions.workerSrc = workerUrl;
const cache = new Map<string, Promise<string | null>>();

export function thumbnail(project: string): Promise<string | null> {
  if (!cache.has(project)) {
    cache.set(project, (async () => {
      try {
        const data = new Uint8Array(await api.readPdf(project));
        const doc = await pdfjsLib.getDocument({ data }).promise;
        const page = await doc.getPage(1);
        const vp1 = page.getViewport({ scale: 1 });
        const vp = page.getViewport({ scale: 360 / vp1.width });
        const canvas = document.createElement('canvas');
        canvas.width = vp.width; canvas.height = vp.height;
        await page.render({ canvasContext: canvas.getContext('2d')!, viewport: vp }).promise;
        const url = canvas.toDataURL('image/jpeg', 0.82);
        doc.destroy();
        return url;
      } catch { return null; }
    })());
  }
  return cache.get(project)!;
}
