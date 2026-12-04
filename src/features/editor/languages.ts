import type { Extension } from '@codemirror/state';
import { StreamLanguage } from '@codemirror/language';
import { css } from '@codemirror/legacy-modes/mode/css';
import { json } from '@codemirror/legacy-modes/mode/javascript';
import { html } from '@codemirror/legacy-modes/mode/xml';
import { latexBrackets, latexCompletion, latexHighlight, latexLanguage, outline, type Heading, type ProjectIndex } from './latex';

const htmlLanguage = StreamLanguage.define(html);
const cssLanguage = StreamLanguage.define(css);
const jsonLanguage = StreamLanguage.define(json);

const ext = (f: string | null) => (f?.match(/\.([a-z0-9]+)$/i)?.[1] || '').toLowerCase();

export function languageFor(file: string | null, index: () => ProjectIndex): Extension[] {
  switch (ext(file)) {
    case 'html': return [htmlLanguage, latexHighlight];
    case 'css': return [cssLanguage, latexHighlight];
    case 'json': return [jsonLanguage, latexHighlight];
    default: return [latexLanguage, latexBrackets, latexHighlight, latexCompletion(index)];
  }
}

const TAG_LEVEL: Record<string, number> = { h1: 1, h2: 2, h3: 3 };

export function outlineFor(file: string | null, text: string): Heading[] {
  const e = ext(file);
  if (e === 'tex') return outline(text);
  if (e !== 'html') return [];
  const out: Heading[] = [];
  text.split('\n').forEach((l, i) => {
    const m = l.match(/<(h[1-3])\b[^>]*>(.*?)(?:<\/\1>|$)/i);
    if (m) {
      const title = m[2].replace(/<[^>]+>/g, '').trim();
      if (title) out.push({ level: TAG_LEVEL[m[1].toLowerCase()], title, line: i + 1 });
    }
  });
  return out;
}
