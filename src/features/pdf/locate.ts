export type Source = { file: string; startLine: number; endLine: number; coverage: number; hits: number };

function plainTex(line: string) {
  return line
    .replace(/(^|[^\\])%.*$/, '$1')
    .replace(/\\(cite|ref|label|eqref|autoref|url|input|include|includegraphics)\*?(\[[^\]]*\])?\{[^}]*\}/g, ' ')
    .replace(/\\[a-zA-Z@]+\*?/g, ' ')
    .replace(/[{}~$\\]/g, ' ');
}
export const normWord = (w: string) => w.normalize('NFC').toLowerCase().replace(/^[^\p{L}\p{N}]+|[^\p{L}\p{N}]+$/gu, '');

export function locate(text: string, files: { file: string; text: string }[]): Source | null {
  const q = text.split(/\s+/).map(normWord).filter(Boolean);
  if (q.length < 3) return null;
  const n = Math.min(5, q.length);
  const windows: string[] = [];
  for (let i = 0; i + n <= q.length; i += Math.max(1, Math.floor(n / 2))) windows.push(q.slice(i, i + n).join(' '));
  let best: Source | null = null;
  for (const f of files) {
    const words: { w: string; line: number }[] = [];
    f.text.split('\n').forEach((l, i) => plainTex(l).split(/\s+/).map(normWord).filter(Boolean).forEach((w) => words.push({ w, line: i + 1 })));
    if (!words.length) continue;
    const joined = words.map((x) => x.w).join(' ');
    const starts: number[] = [];
    let pos = 0;
    for (const x of words) { starts.push(pos); pos += x.w.length + 1; }
    const wordAt = (c: number) => { let lo = 0, hi = starts.length - 1; while (lo < hi) { const m = (lo + hi + 1) >> 1; if (starts[m] <= c) lo = m; else hi = m - 1; } return lo; };
    let hits = 0, minL = Infinity, maxL = 0;
    for (const w of windows) {
      const c = joined.indexOf(w);
      if (c < 0) continue;
      hits++;
      minL = Math.min(minL, words[wordAt(c)].line);
      maxL = Math.max(maxL, words[wordAt(c + w.length - 1)].line);
    }
    if (hits && (!best || hits > best.hits)) best = { hits, file: f.file, startLine: minL, endLine: maxL, coverage: 0 };
  }
  if (!best) return null;
  best.coverage = Math.round((best.hits / windows.length) * 100);
  return best;
}

export const plainWords = (line: string) => plainTex(line).split(/\s+/).map(normWord).filter(Boolean);
