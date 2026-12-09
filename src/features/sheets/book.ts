import type { ChartData } from './Chart';
import type { CellStyle } from './FormatBar';

export type Span = [number, number, number, number];
export type SheetStyle = CellStyle & { at: Span };
export type StyleDef = CellStyle & { range: string };
export type ChartDef = { type: 'bar' | 'line' | 'pie'; title: string; range: string; anchor?: string; width?: number; height?: number };
export type FilterDef = { range: string; hidden?: Record<string, string[]> };

export type BuiltSheet = {
  name: string; file: string; rows: number; cols: number;
  freeze: { rows: number; cols: number }; widths: Record<string, number>;
  styles: SheetStyle[]; merges: Span[]; charts: ChartData[]; formats: Record<string, string>;
  filter?: FilterDef;
  values: string[][]; inputs: string[][]; kinds: string[];
};
export type BuiltBook = { title: string; sheets: BuiltSheet[] };
export type Range = { r1: number; c1: number; r2: number; c2: number };
export type Edit = { r: number; c: number; text: string };

export const ROW_H = 26;
export const HEAD_H = 26;
export const HEAD_W = 48;
export const COL_W = 110;
export const MIN_W = 36;
export const MAX_W = 900;
export const MAX_COLS = 16384;
export const MAX_ROWS = 1048576;
export const SPARE_ROWS = 40;
export const SPARE_COLS = 6;
export const MIN_ROWS = 60;
export const MIN_COLS = 14;

export function colName(index: number): string {
  let name = '';
  for (let i = index; ; i = Math.floor(i / 26) - 1) {
    name = String.fromCharCode(65 + (i % 26)) + name;
    if (i < 26) return name;
  }
}

export function colIndex(name: string): number {
  let n = 0;
  for (const ch of name.toUpperCase()) n = n * 26 + ch.charCodeAt(0) - 64;
  return n - 1;
}

export const cellRef = (r: number, c: number) => `${colName(c)}${r + 1}`;

export function normal(a: Range): Range {
  return { r1: Math.min(a.r1, a.r2), c1: Math.min(a.c1, a.c2), r2: Math.max(a.r1, a.r2), c2: Math.max(a.c1, a.c2) };
}

export function rangeRef(a: Range): string {
  const n = normal(a);
  return n.r1 === n.r2 && n.c1 === n.c2 ? cellRef(n.r1, n.c1) : `${cellRef(n.r1, n.c1)}:${cellRef(n.r2, n.c2)}`;
}

export const inRange = (a: Range, r: number, c: number) => r >= a.r1 && r <= a.r2 && c >= a.c1 && c <= a.c2;

export function parseBook(bytes: ArrayBuffer): BuiltBook | null {
  try {
    const raw = JSON.parse(new TextDecoder().decode(bytes));
    if (!raw || !Array.isArray(raw.sheets)) return null;
    return {
      title: String(raw.title || ''),
      sheets: raw.sheets.map((s: Partial<BuiltSheet>) => ({
        name: String(s.name || ''), file: String(s.file || ''), rows: Number(s.rows) || 0, cols: Number(s.cols) || 0,
        freeze: { rows: Math.max(0, Number(s.freeze?.rows) || 0), cols: Math.max(0, Number(s.freeze?.cols) || 0) },
        styles: s.styles || [], merges: s.merges || [], charts: s.charts || [], formats: s.formats || {},
        filter: s.filter,
        widths: s.widths || {}, values: s.values || [], inputs: s.inputs || [], kinds: s.kinds || [],
      })),
    };
  } catch {
    return null;
  }
}

function field(cell: string): string {
  if (!cell) return '';
  return /[",\n\r]/.test(cell) || cell.trim() !== cell ? `"${cell.replace(/"/g, '""')}"` : cell;
}

export function toCsv(rows: string[][]): string {
  let last = rows.length;
  while (last > 0 && !rows[last - 1]?.some((c) => c)) last -= 1;
  let out = '';
  for (let r = 0; r < last; r += 1) {
    const row = rows[r] || [];
    let end = row.length;
    while (end > 0 && !row[end - 1]) end -= 1;
    for (let c = 0; c < end; c += 1) out += (c ? ',' : '') + field(row[c] || '');
    out += '\n';
  }
  return out;
}

export function applyEdits(rows: string[][], edits: Edit[]): string[][] {
  const next = rows.slice();
  const touched = new Set<number>();
  for (const e of edits) {
    while (next.length <= e.r) next.push([]);
    if (!touched.has(e.r)) { next[e.r] = (next[e.r] || []).slice(); touched.add(e.r); }
    const row = next[e.r];
    while (row.length <= e.c) row.push('');
    row[e.c] = e.text;
  }
  return next;
}

export function parseClip(text: string, delimiter = '\t'): string[][] {
  const body = text.replace(/\r\n?/g, '\n').replace(/\n$/, '');
  if (!body.includes('"')) return body.split('\n').map((l) => l.split(delimiter));
  const rows: string[][] = [];
  let row: string[] = [];
  let cell = '';
  let quoted = false;
  for (let i = 0; i < body.length; i += 1) {
    const ch = body[i];
    if (quoted) {
      if (ch !== '"') cell += ch;
      else if (body[i + 1] === '"') { cell += '"'; i += 1; } else quoted = false;
    } else if (ch === '"' && !cell) quoted = true;
    else if (ch === delimiter) { row.push(cell); cell = ''; } else if (ch === '\n') { row.push(cell); rows.push(row); row = []; cell = ''; } else cell += ch;
  }
  row.push(cell);
  rows.push(row);
  return rows;
}

export function toClip(rows: string[][]): string {
  return rows.map((r) => r.map((c) => (/[\t\n"]/.test(c) ? `"${c.replace(/"/g, '""')}"` : c)).join('\t')).join('\n');
}

const REF = /(\$?)([A-Za-z]{1,3})(\$?)(\d{1,7})/g;

export function shiftFormula(formula: string, dr: number, dc: number): string {
  if (!formula.trimStart().startsWith('=') || (!dr && !dc)) return formula;
  return formula.split(/("(?:[^"]|"")*"|'(?:[^']|'')*')/g).map((part, i) => {
    if (i % 2) return part;
    return part.replace(REF, (all, absC: string, col: string, absR: string, row: string, at: number) => {
      const before = part[at - 1] || '';
      const after = part[at + all.length] || '';
      if (/[A-Za-z0-9_.]/.test(before) || /[A-Za-z0-9_!]/.test(after) || part.slice(at + all.length).trimStart().startsWith('(')) return all;
      const c = absC ? colIndex(col) : colIndex(col) + dc;
      const r = absR ? Number(row) - 1 : Number(row) - 1 + dr;
      if (c < 0 || r < 0 || c >= MAX_COLS || r >= MAX_ROWS) return '#REF!';
      return `${absC}${colName(c)}${absR}${r + 1}`;
    });
  }).join('');
}

export function slugOf(name: string): string {
  const s = name.normalize('NFD').replace(/[̀-ͯ]/g, '').replace(/[đĐ]/g, 'd').toLowerCase()
    .replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 40);
  return s || 'sheet';
}

export function unique(base: string, taken: (s: string) => boolean, join: string): string {
  if (!taken(base)) return base;
  for (let n = 2; ; n += 1) if (!taken(`${base}${join}${n}`)) return `${base}${join}${n}`;
}

export const BAD_NAME = /[\\/?*[\]:]/;

export type RawSheet = { name?: string; file?: string; widths?: Record<string, number>; styles?: StyleDef[]; formats?: Record<string, string>; merges?: string[]; charts?: ChartDef[]; freeze?: { rows: number; cols: number }; filter?: FilterDef; [k: string]: unknown };
type RawEntry = string | RawSheet;
export type RawBook = { title?: string; sheets?: RawEntry[]; [k: string]: unknown };

export function entryOf(book: RawBook, index: number): RawSheet | undefined {
  const list = (book.sheets ||= []);
  const e = list[index];
  if (typeof e === 'string') {
    const made: RawSheet = { name: e.split('/').pop()!.replace(/\.[^.]*$/, ''), file: e };
    list[index] = made;
    return made;
  }
  return e;
}

export const spanRange = ([r1, c1, r2, c2]: Span): Range => ({ r1, c1, r2, c2 });
export const overlaps = (a: Range, b: Range) => a.r1 <= b.r2 && a.r2 >= b.r1 && a.c1 <= b.c2 && a.c2 >= b.c1;

export function readRange(text: string): Range | null {
  const parts = text.replace(/\$/g, '').toUpperCase().split(':');
  const ends = parts.map((part) => /^([A-Z]+)(\d+)?$/.exec(part));
  if (ends.some((end) => !end) || ends.length > 2) return null;
  const a = ends[0]!;
  const b = ends[1] || a;
  return normal({ r1: a[2] ? Number(a[2]) - 1 : 0, c1: colIndex(a[1]), r2: b[2] ? Number(b[2]) - 1 : MAX_ROWS - 1, c2: colIndex(b[1]) });
}

export function styleAt(styles: SheetStyle[]) {
  const cache = new Map<number, CellStyle>();
  return (r: number, c: number): CellStyle => {
    const key = r * MAX_COLS + c;
    const found = cache.get(key);
    if (found) return found;
    const style: CellStyle = {};
    for (const { at, ...patch } of styles) if (inRange(spanRange(at), r, c)) Object.assign(style, patch);
    cache.set(key, style);
    return style;
  };
}
