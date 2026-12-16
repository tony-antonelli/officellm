import * as pdfjsLib from 'pdfjs-dist';
import workerUrl from 'pdfjs-dist/build/pdf.worker.mjs?url';
import { filesApi } from '../../shared/api/client';
import { onMemoryRelease } from '../../shared/memory';
import { normWord, plainWords } from './locate';

pdfjsLib.GlobalWorkerOptions.workerSrc = workerUrl;
const cache = new Map<string, Promise<string[]>>();
onMemoryRelease(() => cache.clear());

export function pageTexts(project: string, key: number): Promise<string[]> {
  const id = `${project}#${key}`;
  if (!cache.has(id)) {
    for (const k of cache.keys()) if (k.startsWith(`${project}#`)) cache.delete(k);
    cache.set(id, (async () => {
      let doc: pdfjsLib.PDFDocumentProxy | null = null;
      try {
        doc = await pdfjsLib.getDocument({ data: new Uint8Array(await filesApi.readPdf(project)) }).promise;
        const pages: string[] = [];
        for (let p = 1; p <= doc.numPages; p++) {
          const page = await doc.getPage(p);
          const tc = await page.getTextContent();
          pages.push(tc.items.map((it) => ('str' in it ? it.str : '')).join(' ').split(/\s+/).map(normWord).filter(Boolean).join(' '));
          page.cleanup();
        }
        return pages;
      } catch { return []; } finally { void doc?.destroy(); }
    })());
  }
  return cache.get(id)!;
}

export function pageOf(pages: string[], line: string): number | null {
  const words = plainWords(line);
  if (words.length < 3) return null;
  const n = Math.min(5, words.length);
  for (let i = 0; i + n <= words.length; i++) {
    const w = words.slice(i, i + n).join(' ');
    const p = pages.findIndex((x) => x.includes(w));
    if (p >= 0) return p + 1;
  }
  return null;
}
