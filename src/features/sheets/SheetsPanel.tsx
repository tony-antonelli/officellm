import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ClipboardEvent, type KeyboardEvent, type MouseEvent as RMouseEvent } from 'react';
import { ask, open, save } from '@tauri-apps/plugin-dialog';
import { revealItemInDir } from '@tauri-apps/plugin-opener';
import { buildApi, filesApi } from '../../shared/api/client';
import { newLocalId } from '../../shared/format';
import { useT } from '../../shared/i18n';
import type { BuildState, Manifest } from '../../shared/types';
import { IChat, ICode, IDownload, IEdit, IExport, IPlus, IRefresh, ITrash } from '../../shared/ui/Icons';
import type { SheetAttachment } from '../chat/attachments';
import {
  applyEdits, BAD_NAME, cellRef, COL_W, colIndex, colName, entryOf, HEAD_H, HEAD_W, inRange, MAX_COLS, MAX_ROWS, MAX_W, MIN_COLS, MIN_ROWS, MIN_W,
  normal, overlaps, parseBook, parseClip, rangeRef, readRange, ROW_H, shiftFormula, slugOf, spanRange, SPARE_COLS, SPARE_ROWS, styleAt, toClip, toCsv, unique,
  type BuiltBook, type BuiltSheet, type Edit, type Range, type RawBook, type RawSheet,
} from './book';
import { useTabHold } from '../../shared/tabHold';
import Chart from './Chart';
import ChartBox from './ChartBox';
import FilterMenu from './FilterMenu';
import FormatBar, { type CellStyle } from './FormatBar';
import { distinct, visibleRows, type Filter } from './filter';
import './sheets.css';

type Menu = { x: number; y: number; index: number };
type Step = ({ file: string; rows: string[][] } | { book: string; after: string }) & { id: number };
const MERGE_ERROR = /^(.*): (?:vùng gộp ô|the merge range) "([^"]+)"/;
type Clip = { text: string; inputs: string[][]; rows: number[]; r: number; c: number };

const HISTORY = 50;
const COPY_LIMIT = 200000;
const ATTACH_CELLS = 80;
const MAX_FROZEN = 20;
const OVERSCAN = 2;
const ORIGIN: Range = { r1: 0, c1: 0, r2: 0, c2: 0 };
const clamp = (n: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, n));
const keyOf = (file: string, r: number, c: number) => `${file}|${r}|${c}`;

function dataRange(rows: string[][]) {
  let lastRow = 0;
  let lastCol = 0;
  rows.forEach((row, r) => row.forEach((value, c) => {
    if (value) { lastRow = r; lastCol = Math.max(lastCol, c); }
  }));
  return `A1:${cellRef(lastRow, lastCol)}`;
}

function firstAfter(lefts: number[], x: number) {
  let lo = 0;
  let hi = lefts.length - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (lefts[mid + 1] <= x) lo = mid + 1; else hi = mid;
  }
  return lo;
}

export default function SheetsPanel({ path, m, build, onAttach, onSource, readOnly: locked }: {
  path: string; m: Manifest; build: BuildState | null; readOnly?: boolean;
  onAttach: (a: SheetAttachment) => void; onSource: (file: string, line?: number) => void;
}) {
  const t = useT();
  const s = t.sheets;
  const main = m.main || 'book.json';
  const [book, setBook] = useState<BuiltBook | null>(null);
  const [busy, setBusy] = useState(false);
  const readOnly = locked || busy;
  const [loaded, setLoaded] = useState(false);
  const [active, setActive] = useState(0);
  const [sel, setSel] = useState<Range>(ORIGIN);
  const [edit, setEditState] = useState<string | null>(null);
  useTabHold(edit !== null);
  const [pending, setPending] = useState<Record<string, string>>({});
  const [scroll, setScroll] = useState({ x: 0, y: 0 });
  const [size, setSize] = useState({ w: 800, h: 500 });
  const [live, setLive] = useState<Record<string, number>>({});
  const [note, setNote] = useState('');
  const [menu, setMenu] = useState<Menu | null>(null);
  const [renaming, setRenaming] = useState<{ index: number; text: string } | null>(null);
  const [filters, setFilters] = useState<Record<string, Filter>>({});
  const [filterMenu, setFilterMenu] = useState<{ col: number; x: number; y: number } | null>(null);
  const [showErrors, setShowErrors] = useState(true);
  const drafts = useRef<Record<string, string[][]>>({});
  const writtenAt = useRef<Record<string, number>>({});
  const turns = useRef<Record<string, number>>({});
  const refreshRef = useRef<(files: string[]) => Promise<void>>(async () => {});
  const history = useRef<Step[]>([]);
  const stepId = useRef(0);
  const cleanId = useRef(0);
  const actedAt = useRef(0);
  const clip = useRef<Clip | null>(null);
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const editRef = useRef<string | null>(null);
  const editCell = useRef<{ file: string; r: number; c: number } | null>(null);
  const wantSheet = useRef<string | null>(null);
  const grid = useRef<HTMLDivElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const editor = useRef<HTMLTextAreaElement>(null);
  const bar = useRef<HTMLInputElement>(null);
  const frame = useRef(0);
  const gesture = useRef<(() => void) | null>(null);
  useEffect(() => () => { gesture.current?.(); cancelAnimationFrame(frame.current); }, []);

  const flash = useCallback((text: string) => { setNote(text); window.setTimeout(() => setNote(''), 3500); }, []);
  const setEdit = (v: string | null) => {
    if (v !== null && editRef.current === null) editCell.current = { file, r: sel.r1, c: sel.c1 };
    if (v === null) editCell.current = null;
    editRef.current = v;
    setEditState(v);
  };

  const startedAt = build?.startedAt ?? 0;
  const load = useCallback(() => Promise.all([
    filesApi.readPdf(path),
    filesApi.readSource(path, main).then((text) => JSON.parse(text) as RawBook).catch(() => null),
  ])
    .then(([bytes, raw]) => {
      const next = parseBook(bytes);
      if (!next) return;
      const defs = Array.isArray(raw?.sheets)
        ? new Map(raw.sheets.flatMap((entry) => entry && typeof entry === 'object' ? [[entry.file, entry.filter]] : []))
        : null;
      const fresh: string[] = [];
      const nextFilters: Record<string, Filter> = {};
      for (const sh of next.sheets) {
        if (defs) sh.filter = defs.get(sh.file);
        nextFilters[sh.file] = Object.fromEntries(Object.entries(sh.filter?.hidden || {}).map(([col, values]) => [colIndex(col), values]));
        if ((writtenAt.current[sh.file] || 0) <= startedAt || !drafts.current[sh.file]) {
          drafts.current[sh.file] = sh.inputs;
          fresh.push(`${sh.file}|`);
        }
      }
      setPending((p) => {
        const keys = Object.keys(p).filter((k) => !fresh.some((f) => k.startsWith(f)));
        return keys.length === Object.keys(p).length ? p : Object.fromEntries(keys.map((k) => [k, p[k]]));
      });
      setLive({});
      setFilters(nextFilters);
      setBook(next);
      setActive((a) => {
        const wanted = wantSheet.current ? next.sheets.findIndex((x) => x.name === wantSheet.current) : -1;
        if (wanted >= 0) wantSheet.current = null;
        return wanted >= 0 ? wanted : clamp(a, 0, Math.max(0, next.sheets.length - 1));
      });
    })
    .catch(() => {})
    .finally(() => setLoaded(true)), [path, main, startedAt]);

  const finishedAt = build?.finishedAt ?? 0;
  useEffect(() => { if (build?.status !== 'building') void load(); }, [load, finishedAt, build?.status]);
  useEffect(() => { if (build?.status === 'error') setShowErrors(true); }, [finishedAt, build?.status]);
  useEffect(() => { if (build?.status === 'ok' && startedAt >= actedAt.current) cleanId.current = stepId.current; }, [finishedAt, build?.status, startedAt]);

  useLayoutEffect(() => {
    const el = grid.current;
    if (!el) return;
    const measure = () => setSize({ w: el.clientWidth, h: el.clientHeight });
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [loaded, !!book]);

  useEffect(() => {
    if (!menu) return;
    const close = () => setMenu(null);
    window.addEventListener('mousedown', close);
    return () => window.removeEventListener('mousedown', close);
  }, [menu]);

  const sheet: BuiltSheet | undefined = book?.sheets[active];
  const file = sheet?.file || '';
  const rowsNow = useCallback((sh: BuiltSheet) => drafts.current[sh.file] || sh.inputs, []);
  const inputAt = (r: number, c: number) => (sheet ? rowsNow(sheet)[r]?.[c] ?? '' : '');
  const frozen = sheet ? clamp(Math.floor(sheet.freeze.rows), 0, MAX_FROZEN) : 0;
  const frozenCols = sheet ? clamp(Math.floor(sheet.freeze.cols), 0, MAX_FROZEN) : 0;
  const headerRows = Math.max(frozen, 1);
  const filterRange = useMemo(() => sheet?.filter?.range ? readRange(sheet.filter.range) : null, [sheet]);
  const filterHeaderRows = (filterRange?.r1 ?? 0) + 1;
  const filterSheet = useMemo(() => sheet && filterRange ? { ...sheet, rows: Math.min(sheet.rows, filterRange.r2 + 1) } : sheet, [sheet, filterRange]);
  const filterable = (col: number) => !filterRange || (col >= filterRange.c1 && col <= filterRange.c2);
  const filter = useMemo(() => filters[file] || {}, [filters, file]);
  const visible = useMemo(() => {
    if (!sheet || !filterSheet || filterHeaderRows >= filterSheet.rows) return null;
    const scoped = filterRange ? Object.fromEntries(Object.entries(filter).filter(([col]) => Number(col) >= filterRange.c1 && Number(col) <= filterRange.c2)) : filter;
    const rows = visibleRows(filterSheet, filterHeaderRows, scoped);
    if (rows) for (let r = filterSheet.rows; r < sheet.rows; r += 1) rows.push(r);
    return rows;
  }, [sheet, filterSheet, filterRange, filterHeaderRows, filter]);
  const pos = useCallback((r: number) => {
    if (!visible) return r;
    let lo = 0;
    let hi = visible.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (visible[mid] < r) lo = mid + 1; else hi = mid;
    }
    return lo;
  }, [visible]);
  const rowAt = (i: number) => visible ? visible[clamp(i, 0, visible.length - 1)] ?? 0 : i;
  const isShown = (r: number) => !visible || visible[pos(r)] === r;
  const getStyle = useMemo(() => styleAt(sheet?.styles || []), [sheet]);
  const merges = useMemo(() => (sheet?.merges || []).map(spanRange), [sheet]);
  const mergeAt = (r: number, c: number) => merges.find((a) => inRange(a, r, c));
  const anchor = (r: number, c: number) => {
    const a = mergeAt(r, c);
    return a ? { r: a.r1, c: a.c1 } : { r, c };
  };
  useEffect(() => () => { gesture.current?.(); gesture.current = null; }, [file, visible, merges]);
  const nRows = Math.min(MAX_ROWS, Math.max(MIN_ROWS, Math.max(sheet?.rows ?? 0, frozen, sel.r1 + 1, sel.r2 + 1, ...(sheet?.charts || []).map((x) => x.anchor[0] + Math.ceil(x.height / ROW_H))) + SPARE_ROWS));
  const nCols = Math.min(MAX_COLS, Math.max(MIN_COLS, Math.max(sheet?.cols ?? 0, frozenCols, sel.c1 + 1, sel.c2 + 1, ...(sheet?.charts || []).map((x) => x.anchor[1] + 1)) + SPARE_COLS));

  const lefts = useMemo(() => {
    const out = new Array<number>(nCols + 1);
    out[0] = 0;
    for (let c = 0; c < nCols; c += 1) {
      const name = colName(c);
      out[c + 1] = out[c] + clamp(live[name] ?? sheet?.widths[name] ?? COL_W, MIN_W, MAX_W);
    }
    return out;
  }, [nCols, sheet, live]);

  const frozenW = lefts[frozenCols] || 0;
  const rowCount = visible ? visible.length : nRows;
  const frozenCount = Math.min(pos(frozen), rowCount);
  const viewW = Math.max(0, size.w - HEAD_W - frozenW);
  const viewH = Math.max(0, size.h - HEAD_H - frozenCount * ROW_H);
  const row0 = clamp(frozenCount + Math.floor(scroll.y / ROW_H) - OVERSCAN, frozenCount, rowCount);
  const row1 = Math.min(rowCount, frozenCount + Math.ceil((scroll.y + viewH) / ROW_H) + OVERSCAN);
  const col0 = Math.max(frozenCols, firstAfter(lefts, scroll.x + frozenW) - OVERSCAN);
  const col1 = Math.min(nCols, firstAfter(lefts, scroll.x + frozenW + viewW) + 1 + OVERSCAN);
  const area = normal(sel);
  const single = area.r1 === area.r2 && area.c1 === area.c2;

  const reveal = useCallback((r: number, c: number) => {
    const el = body.current;
    if (!el) return;
    const merged = merges.find((a) => inRange(a, r, c));
    const endR = merged?.r2 ?? r;
    const endC = merged?.c2 ?? c;
    if (r >= frozen) {
      const height = Math.max(0, el.clientHeight - frozenCount * ROW_H);
      const top = (pos(r) - frozenCount) * ROW_H;
      const bottom = (pos(endR + 1) - frozenCount) * ROW_H;
      if (top < el.scrollTop) el.scrollTop = top;
      else if (bottom > el.scrollTop + height) el.scrollTop = Math.min(top, bottom - height);
    }
    if (c >= frozenCols) {
      const width = Math.max(0, el.clientWidth - frozenW);
      const left = (lefts[c] ?? 0) - frozenW;
      const right = (lefts[endC + 1] ?? lefts[c + 1] ?? 0) - frozenW;
      if (left < el.scrollLeft) el.scrollLeft = left;
      else if (right > el.scrollLeft + width) el.scrollLeft = Math.min(left, right - width);
    }
  }, [frozen, frozenCols, frozenCount, frozenW, lefts, pos, merges]);

  useEffect(() => { reveal(sel.r2, sel.c2); }, [sel.r2, sel.c2, active, reveal]);

  const focusGrid = useCallback(() => editor.current?.focus({ preventScroll: true }), []);

  const write = (edits: Edit[], target = sheet) => {
    if (readOnly || !target || !edits.length) return;
    const before = rowsNow(target);
    const next = applyEdits(before, edits);
    remember({ file: target.file, rows: before });
    store(target.file, next, edits);
  };

  const store = (target: string, rows: string[][], edits: Edit[] | null) => {
    const was = drafts.current[target];
    const base = was ? toCsv(was) : undefined;
    const turn = (turns.current[target] = (turns.current[target] || 0) + 1);
    drafts.current[target] = rows;
    writtenAt.current[target] = Date.now();
    setPending((p) => {
      const next = edits ? { ...p } : Object.fromEntries(Object.entries(p).filter(([k]) => !k.startsWith(`${target}|`)));
      for (const e of edits || []) next[keyOf(target, e.r, e.c)] = e.text;
      return next;
    });
    const text = toCsv(rows);
    queue.current = queue.current.then(async () => {
      const saved = await filesApi.writeSource(path, target, text, base);
      if (saved.merged && turns.current[target] === turn) await refreshRef.current([target]);
    }).catch((e) => flash(String(e)));
  };

  const remember = (step: { file: string; rows: string[][] } | { book: string; after: string }) => {
    stepId.current += 1;
    actedAt.current = Date.now();
    history.current.push({ ...step, id: stepId.current });
    if (history.current.length > HISTORY) history.current.shift();
  };

  const undo = () => {
    if (readOnly) return;
    const last = history.current.pop();
    if (!last) return;
    if ('book' in last) {
      const { book: text, after } = last;
      queue.current = queue.current.then(() => filesApi.writeSource(path, main, text, after)).then(() => {}).catch((e) => flash(String(e)));
      return;
    }
    store(last.file, last.rows, null);
    const index = book?.sheets.findIndex((x) => x.file === last.file) ?? -1;
    if (index >= 0) setActive(index);
  };

  const culprits = () => (readOnly ? 0 : history.current.filter((x) => x.id > cleanId.current).length);

  const badMerges = () => (build?.status === 'error' ? build.errors : []).flatMap((line) => {
    const hit = MERGE_ERROR.exec(line);
    const index = hit ? book?.sheets.findIndex((x) => x.name === hit[1]) ?? -1 : -1;
    return hit && index >= 0 ? [{ index, range: hit[2] }] : [];
  });

  const dismiss = () => {
    const n = culprits();
    const bad = readOnly ? [] : badMerges();
    if (!n && !bad.length) { setShowErrors(false); return; }
    for (let i = 0; i < n; i += 1) undo();
    if (!n) void persist((b) => { for (const x of bad) { const entry = entryOf(b, x.index); if (entry?.merges) entry.merges = entry.merges.filter((key) => key !== x.range); } });
    flash(s.reverted);
    focusGrid();
  };

  const commit = () => {
    const text = editRef.current;
    const cell = editCell.current;
    if (text === null || !cell) return;
    setEdit(null);
    const target = book?.sheets.find((x) => x.file === cell.file);
    if (target && text !== (rowsNow(target)[cell.r]?.[cell.c] ?? '')) write([{ r: cell.r, c: cell.c, text }], target);
  };

  const beginEdit = (text: string) => {
    if (readOnly || !sheet) return;
    setSel((v) => ({ r1: v.r1, c1: v.c1, r2: v.r1, c2: v.c1 }));
    setEdit(text);
    requestAnimationFrame(() => { const el = editor.current; if (el) { el.focus({ preventScroll: true }); el.setSelectionRange(text.length, text.length); } });
  };

  const move = (dr: number, dc: number, extend = false) => setSel((v) => {
    const from = { r: extend ? v.r2 : v.r1, c: extend ? v.c2 : v.c1 };
    const a = mergeAt(from.r, from.c);
    const baseR = dr > 0 ? a?.r2 ?? from.r : a?.r1 ?? from.r;
    const baseC = dc > 0 ? a?.c2 ?? from.c : a?.c1 ?? from.c;
    const index = dr > 0 && a ? pos(baseR + 1) - 1 : pos(baseR);
    const r = rowAt(clamp(index + dr, 0, rowCount - 1));
    const c = clamp(baseC + dc, 0, nCols - 1);
    const to = anchor(r, c);
    return extend ? { ...v, r2: to.r, c2: to.c } : { r1: to.r, c1: to.c, r2: to.r, c2: to.c };
  });

  const jump = (r: number, c: number, extend: boolean) => {
    const to = anchor(rowAt(clamp(pos(r), 0, rowCount - 1)), c);
    setSel((v) => (extend ? { ...v, r2: to.r, c2: to.c } : { r1: to.r, c1: to.c, r2: to.r, c2: to.c }));
  };

  useEffect(() => {
    if (editRef.current !== null) return;
    setSel((v) => {
      const a = anchor(rowAt(clamp(pos(v.r1), 0, rowCount - 1)), v.c1);
      const b = anchor(rowAt(clamp(pos(v.r2), 0, rowCount - 1)), v.c2);
      return a.r === v.r1 && a.c === v.c1 && b.r === v.r2 && b.c === v.c2 ? v : { r1: a.r, c1: a.c, r2: b.r, c2: b.c };
    });
  }, [visible, merges, edit]);

  const clear = () => {
    if (!sheet) return;
    const rows = rowsNow(sheet);
    const edits: Edit[] = [];
    for (let r = area.r1; r <= Math.min(area.r2, rows.length - 1); r += 1) {
      if (!isShown(r)) continue;
      const row = rows[r] || [];
      for (let c = area.c1; c <= Math.min(area.c2, row.length - 1); c += 1) if (row[c]) edits.push({ r, c, text: '' });
    }
    write(edits);
  };

  const copy = () => {
    const el = editor.current;
    if (!sheet || !el) return false;
    const r2 = Math.min(area.r2, Math.max(sheet.rows, rowsNow(sheet).length) - 1, area.r1 + COPY_LIMIT);
    const c2 = Math.min(area.c2, Math.max(sheet.cols, area.c1 + 1) - 1, area.c1 + 500);
    const shown: string[][] = [];
    const inputs: string[][] = [];
    const copiedRows: number[] = [];
    let count = 0;
    for (let r = area.r1; r <= Math.max(r2, area.r1); r += 1) {
      if (!isShown(r)) continue;
      const a: string[] = [];
      const b: string[] = [];
      for (let c = area.c1; c <= Math.max(c2, area.c1); c += 1) {
        const k = keyOf(file, r, c);
        a.push(k in pending ? pending[k] : sheet.values[r]?.[c] ?? '');
        b.push(inputAt(r, c));
        count += 1;
      }
      shown.push(a);
      inputs.push(b);
      copiedRows.push(r);
      if (count > COPY_LIMIT) break;
    }
    const text = toClip(shown);
    clip.current = { text, inputs, rows: copiedRows, r: area.r1, c: area.c1 };
    el.value = text || ' ';
    el.select();
    window.setTimeout(() => { if (editRef.current === null) el.value = ''; }, 0);
    return true;
  };

  const paste = (text: string) => {
    if (readOnly || !sheet || !text) return;
    const own = clip.current && clip.current.text === text ? clip.current : null;
    const data = own ? own.inputs : parseClip(text);
    const h = data.length;
    const w = Math.max(...data.map((r) => r.length));
    const fill = h === 1 && w === 1 && !single;
    const edits: Edit[] = [];
    const rows = fill ? pos(area.r2 + 1) - pos(area.r1) : h;
    const cols = fill ? area.c2 - area.c1 + 1 : w;
    if (rows * cols > COPY_LIMIT) { flash(s.tooBig); return; }
    for (let i = 0; i < rows; i += 1) {
      for (let j = 0; j < cols; j += 1) {
        const index = pos(area.r1) + i;
        if (visible && index >= visible.length) continue;
        const r = rowAt(index);
        const c = area.c1 + j;
        if (r >= MAX_ROWS || c >= MAX_COLS) continue;
        const raw = data[fill ? 0 : i]?.[fill ? 0 : j] ?? '';
        const value = own ? shiftFormula(raw, r - (own.rows[fill ? 0 : i] ?? own.r + (fill ? 0 : i)), c - own.c - (fill ? 0 : j)) : raw;
        if (value !== inputAt(r, c)) edits.push({ r, c, text: value });
      }
    }
    write(edits);
    setSel({ r1: area.r1, c1: area.c1, r2: visible ? rowAt(Math.min(rowCount - 1, pos(area.r1) + rows - 1)) : Math.min(MAX_ROWS - 1, area.r1 + rows - 1), c2: Math.min(MAX_COLS - 1, area.c1 + cols - 1) });
  };

  const attach = () => {
    if (!sheet) return;
    const cells: string[] = [];
    const preview: string[] = [];
    let filled = 0;
    const lastRow = Math.min(area.r2, Math.max(sheet.rows, rowsNow(sheet).length) - 1);
    for (let r = area.r1; r <= lastRow; r += 1) {
      if (!isShown(r)) continue;
      for (let c = area.c1; c <= Math.min(area.c2, MAX_COLS - 1); c += 1) {
        const input = inputAt(r, c);
        const value = keyOf(file, r, c) in pending ? '' : sheet.values[r]?.[c] ?? '';
        if (!input && !value) continue;
        filled += 1;
        if (cells.length < ATTACH_CELLS) cells.push(`${cellRef(r, c)}: ${input}${value && value !== input ? ` → ${value}` : ''}`);
        if (preview.length < 6) preview.push(value || input);
      }
      if (filled > ATTACH_CELLS * 50) break;
    }
    onAttach({
      id: newLocalId(), type: 'sheet', sheet: sheet.name, file, range: rangeRef(area),
      firstLine: area.r1 + 1, lastLine: area.r2 + 1, text: preview.join(' · '), cells, more: Math.max(0, filled - cells.length),
    });
    flash(s.sent(rangeRef(area)));
  };

  const persist = (change: (b: RawBook) => void) => {
    if (readOnly) return Promise.resolve();
    const task = queue.current.then(async () => {
      const before = await filesApi.readSource(path, main);
      const raw = JSON.parse(before) as RawBook;
      change(raw);
      const next = `${JSON.stringify(raw, null, 2)}\n`;
      if (next === before) return;
      remember({ book: before, after: next });
      await filesApi.writeSource(path, main, next, before);
    });
    queue.current = task.catch((e) => flash(String(e)));
    return queue.current;
  };

  const changeSheet = (change: (entry: RawSheet) => void) => {
    commit();
    focusGrid();
    void persist((b) => { const entry = entryOf(b, active); if (entry) change(entry); });
  };
  const saveFilter = (column?: number, values: string[] = []) => {
    if (readOnly || !sheet) return;
    commit();
    focusGrid();
    void persist((b) => {
      const index = b.sheets?.findIndex((entry) => (typeof entry === 'string' ? entry : entry.file) === file) ?? -1;
      const entry = index < 0 ? undefined : entryOf(b, index);
      if (!entry) return;
      const existingRange = entry.filter?.range;
      const range = existingRange || dataRange(rowsNow(sheet));
      const at = readRange(range);
      const hidden: Record<string, string[]> = {};
      if (column !== undefined && at) {
        const updated = { ...entry.filter?.hidden, [colName(column)]: values };
        for (const [name, excluded] of Object.entries(updated)) {
          const c = colIndex(name);
          if (c < at.c1 || c > at.c2 || !excluded.length) continue;
          const missing = new Set(excluded);
          const found: string[] = [];
          for (let r = at.r1 + 1; r <= at.r2 && r < sheet.rows && missing.size; r += 1) {
            const value = sheet.values[r]?.[c] ?? '';
            if (missing.delete(value)) found.push(value);
          }
          if (found.length) hidden[name] = found;
        }
      }
      if (Object.keys(hidden).length) entry.filter = { range, hidden };
      else if (existingRange) entry.filter = { range: existingRange };
      else delete entry.filter;
    });
    body.current?.scrollTo({ top: 0 });
  };
  const selectionMerge = mergeAt(sel.r1, sel.c1);
  const merged = !!selectionMerge && (single || (rangeRef(area) === rangeRef(selectionMerge)));
  const selection = merged ? selectionMerge! : area;
  const range = rangeRef(selection);
  const format = Object.entries(sheet?.formats || {}).reduce((value, [key, fmt]) => {
    const a = readRange(key);
    return a && inRange(a, sel.r1, sel.c1) ? fmt : value;
  }, '');
  const onStyle = (patch: CellStyle) => changeSheet((entry) => {
    (entry.styles ||= []).push({ range, ...patch });
  });
  const refreshInputs = async (files: string[]) => {
    for (const target of files) {
      const text = await filesApi.readSource(path, target);
      const rows = text ? parseClip(text.replace(/^\uFEFF/, ''), ',') : [];
      drafts.current[target] = rows;
      setPending((p) => {
        const next = Object.fromEntries(Object.entries(p).filter(([key]) => !key.startsWith(`${target}|`)));
        for (let r = 0; r < rows.length; r += 1) for (let c = 0; c < rows[r].length; c += 1) next[keyOf(target, r, c)] = rows[r][c];
        return next;
      });
    }
  };
  refreshRef.current = refreshInputs;
  const sort = (col: number, descending: boolean) => {
    if (readOnly) return;
    commit();
    setBusy(true);
    queue.current = queue.current.then(async () => {
      writtenAt.current[file] = Date.now();
      await filesApi.sortSheetRows(path, active, col, descending, headerRows);
      await refreshInputs([file]);
      await buildApi.now(path);
      history.current = history.current.filter((x) => !('file' in x) || x.file !== file);
    }).catch((e) => flash(String(e))).finally(() => setBusy(false));
  };

  const addSheet = async () => {
    if (!book || readOnly) return;
    commit();
    const name = unique(s.newName, (n) => book.sheets.some((x) => x.name.toLowerCase() === n.toLowerCase()), ' ');
    const target = `sheets/${unique(slugOf(name), (f) => book.sheets.some((x) => x.file.toLowerCase() === `sheets/${f}.csv`), '-')}.csv`;
    try { await filesApi.writeSource(path, target, ''); } catch (e) { flash(String(e)); return; }
    wantSheet.current = name;
    await persist((b) => { (b.sheets ||= []).push({ name, file: target }); });
    setSel(ORIGIN);
  };

  const rename = async () => {
    const r = renaming;
    setRenaming(null);
    if (!r || !book || readOnly) return;
    const name = r.text.trim();
    if (!name || name === book.sheets[r.index]?.name) return;
    if (BAD_NAME.test(name) || name.length > 31) { flash(s.nameBad); return; }
    if (book.sheets.some((x, i) => i !== r.index && x.name.toLowerCase() === name.toLowerCase())) { flash(s.nameTaken); return; }
    wantSheet.current = name;
    commit();
    setBusy(true);
    queue.current = queue.current.then(async () => {
      const files = book.sheets.map((x) => x.file);
      for (const target of files) writtenAt.current[target] = Date.now();
      await filesApi.renameSheet(path, r.index, name);
      await refreshInputs(files);
      await buildApi.now(path);
      history.current = [];
    }).catch((e) => { wantSheet.current = null; flash(String(e)); }).finally(() => setBusy(false));
    await queue.current;
  };

  const removeSheet = async (index: number) => {
    const target = book?.sheets[index];
    if (readOnly || !target || (book?.sheets.length ?? 0) < 2) return;
    if (!(await ask(s.removeConfirm(target.name), { title: s.remove, kind: 'warning' }))) return;
    await persist((b) => { b.sheets?.splice(index, 1); });
  };

  const exportXlsx = async () => {
    const dest = await save({ title: s.exportTitle, defaultPath: `${m.name}.xlsx`, filters: [{ name: 'Excel', extensions: ['xlsx'] }] });
    if (!dest) return;
    commit();
    try { await queue.current; await filesApi.exportSheetsXlsx(path, dest); await revealItemInDir(dest); } catch (e) { flash(String(e)); }
  };

  const importFile = async () => {
    const src = await open({ title: s.importTitle, multiple: false, filters: [{ name: s.filesFilter, extensions: ['xlsx', 'csv', 'tsv'] }] });
    if (!src || Array.isArray(src)) return;
    commit();
    try {
      await queue.current;
      const names = await filesApi.importSheets(path, src);
      wantSheet.current = names[0] ?? null;
      setSel(ORIGIN);
      flash(s.imported(names.length));
    } catch (e) { flash(String(e)); }
  };

  const startResize = (e: RMouseEvent, c: number) => {
    e.preventDefault();
    e.stopPropagation();
    if (readOnly) return;
    const name = colName(c);
    const from = lefts[c + 1] - lefts[c];
    const x0 = e.clientX;
    let width = from;
    const onMove = (ev: MouseEvent) => { width = clamp(Math.round(from + ev.clientX - x0), MIN_W, MAX_W); setLive((v) => ({ ...v, [name]: width })); };
    const onUp = () => {
      gesture.current = null;
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
      document.body.classList.remove('resizing');
      if (width !== from) void persist((b) => { const en = entryOf(b, active); if (en) en.widths = { ...(en.widths || {}), [name]: width }; });
    };
    gesture.current?.();
    gesture.current = onUp;
    document.body.classList.add('resizing');
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  const hit = (target: EventTarget | null) => {
    const el = (target as Element | null)?.closest<HTMLElement>('[data-r],[data-c],[data-all]');
    if (!el || !grid.current?.contains(el)) return null;
    return { r: el.dataset.r === undefined ? -1 : Number(el.dataset.r), c: el.dataset.c === undefined ? -1 : Number(el.dataset.c), all: el.dataset.all !== undefined };
  };

  const pick = (h: { r: number; c: number; all: boolean }, extend: boolean) => {
    const lastR = visible?.[visible.length - 1] ?? Math.max(0, (sheet?.rows ?? 1) - 1);
    const lastC = Math.max(0, (sheet?.cols ?? 1) - 1);
    if (h.all) setSel({ r1: 0, c1: 0, r2: lastR, c2: lastC });
    else if (h.c < 0) setSel((v) => (extend ? { ...v, c1: 0, r2: h.r, c2: nCols - 1 } : { r1: h.r, c1: 0, r2: h.r, c2: Math.max(lastC, 0) }));
    else if (h.r < 0) setSel((v) => (extend ? { ...v, r1: 0, r2: rowAt(rowCount - 1), c2: h.c } : { r1: 0, c1: h.c, r2: Math.max(lastR, 0), c2: h.c }));
    else jump(h.r, h.c, extend);
  };

  const onDown = (e: RMouseEvent) => {
    if (e.button !== 0 || (e.target as Element).closest('textarea')) return;
    const h = hit(e.target);
    if (!h) return;
    e.preventDefault();
    commit();
    pick(h, e.shiftKey);
    focusGrid();
    gesture.current?.();
    if (h.all) return;
    const onMove = (ev: MouseEvent) => {
      const over = hit(document.elementFromPoint(ev.clientX, ev.clientY));
      if (!over || over.all) return;
      setSel((v) => {
        const a = anchor(over.r < 0 ? v.r2 : over.r, over.c < 0 ? v.c2 : over.c);
        return { ...v, r2: a.r, c2: a.c };
      });
    };
    const onUp = () => { gesture.current = null; window.removeEventListener('mousemove', onMove); window.removeEventListener('mouseup', onUp); };
    gesture.current = onUp;
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  const onDouble = (e: RMouseEvent) => {
    const h = hit(e.target);
    if (h && h.r >= 0 && h.c >= 0) beginEdit(inputAt(h.r, h.c));
  };

  const onKey = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.nativeEvent.isComposing) return;
    const mod = e.metaKey || e.ctrlKey;
    if (editRef.current !== null) {
      if (e.key === 'Enter' && !e.altKey) { e.preventDefault(); commit(); move(e.shiftKey ? -1 : 1, 0); } else if (e.key === 'Tab') { e.preventDefault(); commit(); move(0, e.shiftKey ? -1 : 1); } else if (e.key === 'Escape') { e.preventDefault(); setEdit(null); }
      return;
    }
    const lastR = visible?.[visible.length - 1] ?? Math.max(0, (sheet?.rows ?? 1) - 1);
    const lastC = Math.max(0, (sheet?.cols ?? 1) - 1);
    const page = Math.max(1, Math.floor(viewH / ROW_H) - 1);
    const arrows: Record<string, [number, number]> = { ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1] };
    if (arrows[e.key]) {
      e.preventDefault();
      const [dr, dc] = arrows[e.key];
      if (mod) {
        const from = e.shiftKey ? { r: sel.r2, c: sel.c2 } : { r: sel.r1, c: sel.c1 };
        jump(dr < 0 ? 0 : dr > 0 ? lastR : from.r, dc < 0 ? 0 : dc > 0 ? lastC : from.c, e.shiftKey);
      } else move(dr, dc, e.shiftKey);
    } else if (e.key === 'Enter') { e.preventDefault(); if (e.shiftKey) move(-1, 0); else if (readOnly) move(1, 0); else beginEdit(inputAt(sel.r1, sel.c1)); } else if (e.key === 'F2') { e.preventDefault(); beginEdit(inputAt(sel.r1, sel.c1)); } else if (e.key === 'Tab') { e.preventDefault(); move(0, e.shiftKey ? -1 : 1); } else if (e.key === 'PageDown' || e.key === 'PageUp') { e.preventDefault(); move(e.key === 'PageDown' ? page : -page, 0, e.shiftKey); } else if (e.key === 'Home') { e.preventDefault(); jump(mod ? 0 : sel.r1, 0, e.shiftKey); } else if (e.key === 'End') { e.preventDefault(); jump(mod ? lastR : sel.r1, lastC, e.shiftKey); } else if (e.key === 'Backspace' || e.key === 'Delete') { e.preventDefault(); clear(); } else if (e.key === 'Escape') { clip.current = null; } else if (mod && !e.altKey) {
      const k = e.key.toLowerCase();
      if (k === 'c') copy();
      else if (k === 'x') { if (!readOnly && copy()) window.setTimeout(clear, 0); } else if (k === 'a') { e.preventDefault(); setSel({ r1: 0, c1: 0, r2: lastR, c2: lastC }); } else if (k === 'z') { e.preventDefault(); undo(); } else if (k === 'l') { e.preventDefault(); attach(); }
    }
  };

  const onPaste = (e: ClipboardEvent<HTMLTextAreaElement>) => {
    if (editRef.current !== null) return;
    e.preventDefault();
    paste(e.clipboardData.getData('text/plain'));
  };

  const onScroll = () => {
    cancelAnimationFrame(frame.current);
    frame.current = requestAnimationFrame(() => { const el = body.current; if (el) setScroll({ x: el.scrollLeft, y: el.scrollTop }); });
  };

  const goError = (line: string) => {
    const merge = MERGE_ERROR.exec(line);
    const at = merge ? readRange(merge[2]) : null;
    const sheetAt = merge ? book?.sheets.findIndex((x) => x.name === merge[1]) ?? -1 : -1;
    if (at && sheetAt >= 0) {
      setFilters((v) => ({ ...v, [book!.sheets[sheetAt].file]: {} }));
      setActive(sheetAt);
      setSel({ r1: at.r1, c1: at.c1, r2: at.r2, c2: at.c2 });
      focusGrid();
      return;
    }
    const hitAt = /^(.*)!([A-Z]{1,3})(\d+):/.exec(line);
    const index = hitAt ? book?.sheets.findIndex((x) => x.name === hitAt[1]) ?? -1 : -1;
    if (!hitAt || index < 0) return;
    setFilters((v) => ({ ...v, [book!.sheets[index].file]: {} }));
    setActive(index);
    const r = Number(hitAt[3]) - 1;
    const c = [...hitAt[2]].reduce((n, ch) => n * 26 + ch.charCodeAt(0) - 64, 0) - 1;
    setSel({ r1: r, c1: c, r2: r, c2: c });
    focusGrid();
  };

  const cell = (r: number, c: number, ox: number, oy: number) => {
    const merged = mergeAt(r, c);
    const endR = merged?.r2 ?? r;
    const endC = merged?.c2 ?? c;
    const k = keyOf(file, r, c);
    const waiting = k in pending;
    const text = waiting ? pending[k] : sheet?.values[r]?.[c] ?? '';
    const kind = waiting ? 'p' : sheet?.kinds[r]?.[c] ?? ' ';
    const on = r === sel.r1 && c === sel.c1;
    const picked = !single && overlaps(area, merged || { r1: r, c1: c, r2: r, c2: c });
    const style = getStyle(r, c);
    return (
      <div key={`${r}:${c}`} data-r={r} data-c={c}
        className={`sh-cell k-${kind === ' ' ? 's' : kind}${picked ? ' sel' : ''}${on ? ' on' : ''}${merged ? ' merged' : ''}`}
        style={{ left: lefts[c] - ox, top: (pos(r) - oy) * ROW_H, width: lefts[endC + 1] - lefts[c], height: Math.max(1, pos(endR + 1) - pos(r)) * ROW_H,
          fontWeight: style.bold === undefined ? undefined : style.bold ? 700 : 400, fontStyle: waiting ? 'italic' : style.italic ? 'italic' : 'normal',
          color: kind === 'e' || waiting ? undefined : style.color, backgroundColor: style.fill, textAlign: style.align }}
        title={kind === 'e' ? inputAt(r, c) : undefined}>{text}</div>
    );
  };

  const st = build?.status || 'idle';
  const errors = st === 'error' ? build?.errors ?? [] : [];
  const editing = edit !== null;
  const editMerge = mergeAt(sel.r1, sel.c1);
  const endR = editMerge?.r2 ?? sel.r1;
  const endC = editMerge?.c2 ?? sel.c1;
  const activeLeft = HEAD_W + lefts[sel.c1] - (sel.c1 < frozenCols ? 0 : scroll.x);
  const activeTop = HEAD_H + pos(sel.r1) * ROW_H - (sel.r1 < frozen ? 0 : scroll.y);
  const edgeX = HEAD_W + (sel.c1 < frozenCols ? 0 : frozenW);
  const edgeY = HEAD_H + (sel.r1 < frozen ? 0 : frozenCount * ROW_H);
  const hidden = (!isShown(sel.r1) && !editMerge) || activeLeft < edgeX - 1 || activeTop < edgeY - 1 || activeTop > size.h || activeLeft > size.w;
  const activeW = Math.max(1, (sel.c1 < frozenCols ? lefts[Math.min(endC + 1, frozenCols)] - lefts[sel.c1] : 0), (lefts[endC + 1] ?? 0) - (lefts[sel.c1] ?? 0) - (sel.c1 < frozenCols && endC >= frozenCols ? scroll.x : 0));
  const editW = editing && !editMerge ? Math.min(Math.max(activeW, 14 + (edit?.length ?? 0) * 7.6), Math.max(activeW, size.w - activeLeft - 8)) : activeW;
  const editH = Math.max(ROW_H, (sel.r1 < frozen ? pos(Math.min(endR + 1, frozen)) - pos(sel.r1) : 0) * ROW_H, (pos(endR + 1) - pos(sel.r1)) * ROW_H - (sel.r1 < frozen && endR >= frozen ? scroll.y : 0));
  const cols: number[] = [];
  for (let c = col0; c < col1; c += 1) cols.push(c);
  const rows: number[] = [];
  for (let r = row0; r < row1; r += 1) rows.push(rowAt(r));
  const frozenRows = Array.from({ length: frozenCount }, (_, r) => rowAt(r));
  const fixedCols = Array.from({ length: frozenCols }, (_, c) => c);
  const gridLines = { backgroundSize: `100% ${ROW_H}px` };
  const pane = (rs: number[], cs: number[], ox: number, oy: number) => {
    if (!rs.length || !cs.length) return null;
    const cells = new Map<string, { r: number; c: number }>();
    for (const r of rs) for (const c of cs) {
      const a = anchor(r, c);
      cells.set(`${a.r}:${a.c}`, a);
    }
    return [...cells.values()].map(({ r, c }) => cell(r, c, ox, oy));
  };
  const head = (cs: number[], ox: number) => cs.map((c) => (
    <div key={c} data-c={c} className={`sh-head${c >= area.c1 && c <= area.c2 ? ' on' : ''}`} style={{ left: lefts[c] - ox, width: lefts[c + 1] - lefts[c], height: HEAD_H }}>
      {colName(c)}
      <button className={`sh-filter-btn${filter[c]?.length ? ' active' : ''}`} title={s.filterTip} aria-label={`${s.filter}: ${colName(c)}`}
        onMouseDown={(e) => { e.preventDefault(); e.stopPropagation(); }} onDoubleClick={(e) => e.stopPropagation()}
        onClick={(e) => { commit(); const rect = e.currentTarget.getBoundingClientRect(); setFilterMenu({ col: c, x: rect.left, y: rect.bottom }); }}>⌄</button>
      <span className="sh-resize" onMouseDown={(e) => startResize(e, c)} />
    </div>
  ));

  return (
    <section className="pdf-side sheets-side">
      <header className="pdf-toolbar" data-tauri-drag-region onMouseDown={(e) => {
        if ((e.target as Element).closest('button')) { e.preventDefault(); commit(); focusGrid(); }
      }}>
        {(st === 'building' || (st === 'error' && showErrors)) && <span className={`pill ${st}`}><span className="pill-dot" />{s.status[st] || st}</span>}
        <span className="muted ellipsis">{note || (readOnly ? s.readOnly : '')}</span>
        <span className="spacer" data-tauri-drag-region />
        <button className="btn sm" disabled={!sheet} onClick={attach} title={s.sendTip}><IChat size={13} /> {s.send}</button>
        <button className="icon-btn" onClick={() => buildApi.now(path)} title={s.rebuild}><IRefresh /></button>
        <button className="icon-btn" disabled={readOnly} onClick={() => void importFile()} title={s.importTip}><IDownload /></button>
        <button className="btn sm" disabled={!sheet} onClick={() => void exportXlsx()} title={s.exportTip}><IExport size={13} /> {s.export}</button>
      </header>
      {errors.length > 0 && showErrors && (
        <div className="build-errors sh-errors">
          <button className="sh-errors-x" onClick={dismiss} title={culprits() > 0 || badMerges().length > 0 ? s.revertTip : t.common.close}>×</button>
          {errors.map((line, i) => <div key={i} className="sh-error" onClick={() => goError(line)}>{line}</div>)}
        </div>
      )}
      <FormatBar onClose={focusGrid} disabled={readOnly || !sheet} style={getStyle(sel.r1, sel.c1)} format={format} merged={merged} canMerge={!single && (area.r2 - area.r1 + 1) * (area.c2 - area.c1 + 1) <= 1000000}
        frozen={{ rows: frozen, cols: frozenCols }} at={{ row: sel.r1, col: sel.c1 }} onStyle={onStyle}
        onFormat={(value) => changeSheet((entry) => { const formats = entry.formats ||= {}; formats[range] = value || 'General'; })}
        onMerge={() => {
          if (!merged && sheet) {
            const rows = rowsNow(sheet);
            const edits: Edit[] = [];
            for (let r = selection.r1; r <= Math.min(selection.r2, rows.length - 1); r += 1) {
              for (let c = selection.c1; c <= Math.min(selection.c2, (rows[r]?.length ?? 0) - 1); c += 1) {
                if ((r !== selection.r1 || c !== selection.c1) && rows[r]?.[c]) edits.push({ r, c, text: '' });
              }
            }
            write(edits);
          }
          changeSheet((entry) => {
            entry.merges = (entry.merges || []).filter((key) => { const a = readRange(key); return !a || !overlaps(a, selection); });
            if (!merged) entry.merges.push(range);
          });
        }}
        onFreeze={(rows, cols) => changeSheet((entry) => { entry.freeze = { ...entry.freeze, rows: clamp(rows, 0, MAX_FROZEN), cols: clamp(cols, 0, MAX_FROZEN) }; })}
        onChart={(type) => changeSheet((entry) => { (entry.charts ||= []).push({ type, title: '', range }); })} />
      <div className="sh-bar">
        <span className="sh-name">{rangeRef(area)}</span>
        <span className="sh-fx">fx</span>
        <input ref={bar} className="sh-input" spellCheck={false} readOnly={readOnly || !sheet}
          value={edit ?? inputAt(sel.r1, sel.c1)}
          onFocus={() => { if (editRef.current === null && !readOnly && sheet) { setSel((v) => ({ r1: v.r1, c1: v.c1, r2: v.r1, c2: v.c1 })); setEdit(inputAt(sel.r1, sel.c1)); } }}
          onChange={(e) => setEdit(e.target.value)}
          onBlur={(e) => { if (e.relatedTarget !== editor.current) commit(); }}
          onKeyDown={(e) => {
            if (e.nativeEvent.isComposing) return;
            if (e.key === 'Enter') { e.preventDefault(); commit(); move(1, 0); focusGrid(); } else if (e.key === 'Escape') { e.preventDefault(); setEdit(null); focusGrid(); }
          }} />
      </div>
      {!loaded ? <div className="sh-empty muted">{t.workspace.opening}</div>
        : !sheet ? <div className="sh-empty muted">{book ? s.empty : s.noBook(main)}</div>
        : (
          <div className={`sh-grid${readOnly ? ' locked' : ''}`} ref={grid} onMouseDown={onDown} onDoubleClick={onDouble}>
            <div className="sh-corner" data-all="" style={{ width: HEAD_W, height: HEAD_H }} />
            <div className="sh-heads" style={{ left: HEAD_W + frozenW, height: HEAD_H }}>
              <div style={{ transform: `translateX(${-scroll.x}px)` }}>{head(cols, frozenW)}</div>
            </div>
            {frozenCols > 0 && <div className="sh-heads sh-fixed-heads sh-col-edge" style={{ left: HEAD_W, width: frozenW, height: HEAD_H }}>
              <div>{head(fixedCols, 0)}</div>
            </div>}
            {frozen > 0 && (
              <div className="sh-frozen" style={{ top: HEAD_H, height: frozenCount * ROW_H }}>
                {frozenRows.map((r) => <div key={r} data-r={r} className={`sh-num${r >= area.r1 && r <= area.r2 ? ' on' : ''}`} style={{ top: pos(r) * ROW_H, width: HEAD_W, height: ROW_H }}>{r + 1}</div>)}
                <div className="sh-frozen-cells" style={{ left: HEAD_W + frozenW, ...gridLines }}>
                  <div style={{ transform: `translateX(${-scroll.x}px)`, width: lefts[nCols] - frozenW }}>{pane(frozenRows, cols, frozenW, 0)}</div>
                </div>
                {frozenCols > 0 && <div className="sh-frozen-cells sh-col-edge" style={{ left: HEAD_W, width: frozenW, right: 'auto', ...gridLines }}>
                  <div>{pane(frozenRows, fixedCols, 0, 0)}</div>
                </div>}
              </div>
            )}
            <div className="sh-nums" style={{ top: HEAD_H + frozenCount * ROW_H, width: HEAD_W }}>
              <div style={{ transform: `translateY(${-scroll.y}px)` }}>
                {rows.map((r) => <div key={r} data-r={r} className={`sh-num${r >= area.r1 && r <= area.r2 ? ' on' : ''}`} style={{ top: (pos(r) - frozenCount) * ROW_H, width: HEAD_W, height: ROW_H }}>{r + 1}</div>)}
              </div>
            </div>
            <div className="sh-body" ref={body} onScroll={onScroll} style={{ left: HEAD_W, top: HEAD_H }}>
              <div className="sh-space" style={{ width: lefts[nCols], height: rowCount * ROW_H, ...gridLines }}>
                {pane(rows, cols, 0, 0)}
                {sheet.charts.map((chart, index) => {
                  const at = chart.source ?? index;
                  return (
                    <ChartBox key={index} locked={readOnly} left={lefts[chart.anchor[1]] ?? lefts[nCols]} top={pos(chart.anchor[0]) * ROW_H} width={chart.width} height={chart.height}
                      onMove={(x, y) => changeSheet((entry) => { const c = entry.charts?.[at]; if (c) c.anchor = cellRef(rowAt(Math.round(y / ROW_H)), clamp(firstAfter(lefts, x + (lefts[1] - lefts[0]) / 2), 0, nCols - 1)); })}
                      onResize={(w, h) => changeSheet((entry) => { const c = entry.charts?.[at]; if (c) { c.width = w; c.height = h; } })}>
                      {(w, h) => <Chart data={w === chart.width && h === chart.height ? chart : { ...chart, width: w, height: h }} onRemove={readOnly ? undefined : () => changeSheet((entry) => { entry.charts?.splice(at, 1); })} />}
                    </ChartBox>
                  );
                })}
              </div>
            </div>
            {frozenCols > 0 && <div className="sh-fixed-cols sh-col-edge" style={{ left: HEAD_W, width: frozenW, top: HEAD_H + frozenCount * ROW_H, ...gridLines }}>
              <div style={{ transform: `translateY(${-scroll.y}px)` }}>{pane(rows, fixedCols, 0, frozenCount)}</div>
            </div>}
            <textarea ref={editor} className={`sh-editor${editing ? ' on' : ''}${hidden ? ' off' : ''}`} rows={1} spellCheck={false} autoFocus
              readOnly={readOnly} value={edit ?? ''} onChange={(e) => { if (!readOnly) setEdit(e.target.value); }}
              onKeyDown={onKey} onPaste={onPaste}
              onBlur={(e) => { if (e.relatedTarget !== bar.current) commit(); }}
              style={{ left: clamp(activeLeft, HEAD_W, Math.max(HEAD_W, size.w - 20)), top: clamp(activeTop, HEAD_H, Math.max(HEAD_H, size.h - ROW_H)), width: editW, height: editH }} />
          </div>
        )}
      {filterMenu && filterSheet && <FilterMenu key={`${file}:${filterMenu.col}`} x={filterMenu.x} y={filterMenu.y}
        buckets={distinct(filterSheet, filterMenu.col, filterHeaderRows)} hidden={filter[filterMenu.col] || []} canSort={!readOnly}
        canApply={!readOnly && filterable(filterMenu.col)}
        onSort={(descending) => sort(filterMenu.col, descending)}
        onApply={(hidden) => saveFilter(filterMenu.col, hidden)}
        onClose={() => { setFilterMenu(null); focusGrid(); }} />}
      <footer className="sh-tabs" onMouseDown={(e) => {
        if ((e.target as Element).closest('button')) { e.preventDefault(); focusGrid(); }
      }}>
        <button className="icon-btn sm" disabled={readOnly || !book} onClick={() => void addSheet()} title={s.addSheet}><IPlus size={14} /></button>
        <div className="sh-tablist">
          {book?.sheets.map((x, i) => (
            renaming?.index === i
              ? <input key={x.file} className="sh-tab-edit" autoFocus value={renaming.text} onChange={(e) => setRenaming({ index: i, text: e.target.value })}
                onBlur={() => void rename()} onKeyDown={(e) => { if (e.key === 'Enter') void rename(); else if (e.key === 'Escape') setRenaming(null); }} />
              : <button key={x.file} className={`sh-tab${i === active ? ' on' : ''}`} title={x.file}
                onClick={() => { commit(); setActive(i); setFilterMenu(null); setSel(ORIGIN); body.current?.scrollTo(0, 0); focusGrid(); }}
                onDoubleClick={() => !readOnly && setRenaming({ index: i, text: x.name })}
                onContextMenu={(e) => { e.preventDefault(); setMenu({ x: e.clientX, y: Math.max(8, e.clientY - 110), index: i }); }}>{x.name}</button>
          ))}
        </div>
        {visible && <><span className="sh-count muted">{s.filtered(Math.max(0, visible.length - filterHeaderRows), Math.max(0, sheet!.rows - filterHeaderRows))}</span>
          <button className="btn sm" disabled={readOnly} onMouseDown={(e) => e.preventDefault()} onClick={() => saveFilter()}>{s.filterClear}</button></>}
        <span className="sh-count muted">{single ? '' : s.size(area.r2 - area.r1 + 1, area.c2 - area.c1 + 1)}</span>
      </footer>
      {menu && book?.sheets[menu.index] && (
        <div className="menu sl-menu" style={{ left: menu.x, top: menu.y }} onMouseDown={(e) => { e.preventDefault(); e.stopPropagation(); }}>
          <button disabled={readOnly} onClick={() => { setRenaming({ index: menu.index, text: book.sheets[menu.index].name }); setMenu(null); }}><IEdit size={13} /> {s.rename}</button>
          <button onClick={() => { onSource(book.sheets[menu.index].file); setMenu(null); }}><ICode size={13} /> {s.openSource}</button>
          <button className="danger" disabled={readOnly || book.sheets.length < 2} onClick={() => { const i = menu.index; setMenu(null); void removeSheet(i); }}><ITrash size={13} /> {s.remove}</button>
        </div>
      )}
    </section>
  );
}
