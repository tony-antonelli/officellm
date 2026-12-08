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
  applyEdits, BAD_NAME, cellRef, COL_W, colName, entryOf, HEAD_H, HEAD_W, inRange, MAX_COLS, MAX_ROWS, MAX_W, MIN_COLS, MIN_ROWS, MIN_W,
  normal, parseBook, parseClip, rangeRef, ROW_H, shiftFormula, slugOf, SPARE_COLS, SPARE_ROWS, toClip, toCsv, unique,
  type BuiltBook, type BuiltSheet, type Edit, type Range, type RawBook,
} from './book';
import './sheets.css';

type Menu = { x: number; y: number; index: number };
type Clip = { text: string; inputs: string[][]; r: number; c: number };

const HISTORY = 50;
const COPY_LIMIT = 200000;
const ATTACH_CELLS = 80;
const MAX_FROZEN = 20;
const OVERSCAN = 2;
const ORIGIN: Range = { r1: 0, c1: 0, r2: 0, c2: 0 };
const clamp = (n: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, n));
const keyOf = (file: string, r: number, c: number) => `${file}|${r}|${c}`;

function firstAfter(lefts: number[], x: number) {
  let lo = 0;
  let hi = lefts.length - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (lefts[mid + 1] <= x) lo = mid + 1; else hi = mid;
  }
  return lo;
}

export default function SheetsPanel({ path, m, build, onAttach, onSource, readOnly }: {
  path: string; m: Manifest; build: BuildState | null; readOnly?: boolean;
  onAttach: (a: SheetAttachment) => void; onSource: (file: string, line?: number) => void;
}) {
  const t = useT();
  const s = t.sheets;
  const main = m.main || 'book.json';
  const [book, setBook] = useState<BuiltBook | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [active, setActive] = useState(0);
  const [sel, setSel] = useState<Range>(ORIGIN);
  const [edit, setEditState] = useState<string | null>(null);
  const [pending, setPending] = useState<Record<string, string>>({});
  const [scroll, setScroll] = useState({ x: 0, y: 0 });
  const [size, setSize] = useState({ w: 800, h: 500 });
  const [live, setLive] = useState<Record<string, number>>({});
  const [note, setNote] = useState('');
  const [menu, setMenu] = useState<Menu | null>(null);
  const [renaming, setRenaming] = useState<{ index: number; text: string } | null>(null);
  const [showErrors, setShowErrors] = useState(true);
  const drafts = useRef<Record<string, string[][]>>({});
  const writtenAt = useRef<Record<string, number>>({});
  const history = useRef<{ file: string; rows: string[][] }[]>([]);
  const clip = useRef<Clip | null>(null);
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const editRef = useRef<string | null>(null);
  const wantSheet = useRef<string | null>(null);
  const grid = useRef<HTMLDivElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const editor = useRef<HTMLTextAreaElement>(null);
  const bar = useRef<HTMLInputElement>(null);
  const frame = useRef(0);

  const flash = useCallback((text: string) => { setNote(text); window.setTimeout(() => setNote(''), 3500); }, []);
  const setEdit = (v: string | null) => { editRef.current = v; setEditState(v); };

  const startedAt = build?.startedAt ?? 0;
  const load = useCallback(() => filesApi.readPdf(path)
    .then((bytes) => {
      const next = parseBook(bytes);
      if (!next) return;
      const fresh: string[] = [];
      for (const sh of next.sheets) {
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
      setBook(next);
      setActive((a) => {
        const wanted = wantSheet.current ? next.sheets.findIndex((x) => x.name === wantSheet.current) : -1;
        if (wanted >= 0) wantSheet.current = null;
        return wanted >= 0 ? wanted : clamp(a, 0, Math.max(0, next.sheets.length - 1));
      });
    })
    .catch(() => {})
    .finally(() => setLoaded(true)), [path, startedAt]);

  const finishedAt = build?.finishedAt ?? 0;
  useEffect(() => { if (build?.status !== 'building') void load(); }, [load, finishedAt, build?.status]);
  useEffect(() => { if (build?.status === 'error') setShowErrors(true); }, [finishedAt, build?.status]);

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
  const frozen = sheet ? clamp(sheet.freeze.rows, 0, MAX_FROZEN) : 0;
  const nRows = Math.min(MAX_ROWS, Math.max(MIN_ROWS, Math.max(sheet?.rows ?? 0, sel.r1 + 1, sel.r2 + 1) + SPARE_ROWS));
  const nCols = Math.min(MAX_COLS, Math.max(MIN_COLS, Math.max(sheet?.cols ?? 0, sel.c1 + 1, sel.c2 + 1) + SPARE_COLS));

  const lefts = useMemo(() => {
    const out = new Array<number>(nCols + 1);
    out[0] = 0;
    for (let c = 0; c < nCols; c += 1) {
      const name = colName(c);
      out[c + 1] = out[c] + clamp(live[name] ?? sheet?.widths[name] ?? COL_W, MIN_W, MAX_W);
    }
    return out;
  }, [nCols, sheet, live]);

  const viewW = Math.max(0, size.w - HEAD_W);
  const viewH = Math.max(0, size.h - HEAD_H - frozen * ROW_H);
  const row0 = clamp(frozen + Math.floor(scroll.y / ROW_H) - OVERSCAN, frozen, nRows);
  const row1 = Math.min(nRows, frozen + Math.ceil((scroll.y + viewH) / ROW_H) + OVERSCAN);
  const col0 = Math.max(0, firstAfter(lefts, scroll.x) - OVERSCAN);
  const col1 = Math.min(nCols, firstAfter(lefts, scroll.x + viewW) + 1 + OVERSCAN);
  const area = normal(sel);
  const single = area.r1 === area.r2 && area.c1 === area.c2;

  const reveal = useCallback((r: number, c: number) => {
    const el = body.current;
    if (!el) return;
    if (r >= frozen) {
      const top = (r - frozen) * ROW_H;
      if (top < el.scrollTop) el.scrollTop = top;
      else if (top + ROW_H > el.scrollTop + el.clientHeight) el.scrollTop = top + ROW_H - el.clientHeight;
    }
    const left = lefts[c] ?? 0;
    const right = lefts[c + 1] ?? left;
    if (left < el.scrollLeft) el.scrollLeft = left;
    else if (right > el.scrollLeft + el.clientWidth) el.scrollLeft = right - el.clientWidth;
  }, [frozen, lefts]);

  useEffect(() => { reveal(sel.r2, sel.c2); }, [sel.r2, sel.c2, active]);

  const focusGrid = () => editor.current?.focus({ preventScroll: true });

  const write = (edits: Edit[]) => {
    if (readOnly || !sheet || !edits.length) return;
    const before = rowsNow(sheet);
    const next = applyEdits(before, edits);
    history.current.push({ file, rows: before });
    if (history.current.length > HISTORY) history.current.shift();
    store(file, next, edits);
  };

  const store = (target: string, rows: string[][], edits: Edit[] | null) => {
    drafts.current[target] = rows;
    writtenAt.current[target] = Date.now();
    setPending((p) => {
      const next = edits ? { ...p } : Object.fromEntries(Object.entries(p).filter(([k]) => !k.startsWith(`${target}|`)));
      for (const e of edits || []) next[keyOf(target, e.r, e.c)] = e.text;
      return next;
    });
    const text = toCsv(rows);
    queue.current = queue.current.then(() => filesApi.writeSource(path, target, text)).catch((e) => flash(String(e)));
  };

  const undo = () => {
    const last = history.current.pop();
    if (!last || readOnly) return;
    store(last.file, last.rows, null);
    const index = book?.sheets.findIndex((x) => x.file === last.file) ?? -1;
    if (index >= 0) setActive(index);
  };

  const commit = () => {
    const text = editRef.current;
    if (text === null) return;
    setEdit(null);
    if (text !== inputAt(sel.r1, sel.c1)) write([{ r: sel.r1, c: sel.c1, text }]);
  };

  const beginEdit = (text: string) => {
    if (readOnly || !sheet) return;
    setSel((v) => ({ r1: v.r1, c1: v.c1, r2: v.r1, c2: v.c1 }));
    setEdit(text);
    requestAnimationFrame(() => { const el = editor.current; if (el) { el.focus({ preventScroll: true }); el.setSelectionRange(text.length, text.length); } });
  };

  const move = (dr: number, dc: number, extend = false) => setSel((v) => {
    if (extend) return { ...v, r2: clamp(v.r2 + dr, 0, nRows - 1), c2: clamp(v.c2 + dc, 0, nCols - 1) };
    const r = clamp(v.r1 + dr, 0, MAX_ROWS - 1);
    const c = clamp(v.c1 + dc, 0, MAX_COLS - 1);
    return { r1: r, c1: c, r2: r, c2: c };
  });

  const jump = (r: number, c: number, extend: boolean) => setSel((v) => (extend ? { ...v, r2: r, c2: c } : { r1: r, c1: c, r2: r, c2: c }));

  const clear = () => {
    if (!sheet) return;
    const rows = rowsNow(sheet);
    const edits: Edit[] = [];
    for (let r = area.r1; r <= Math.min(area.r2, rows.length - 1); r += 1) {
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
    let count = 0;
    for (let r = area.r1; r <= Math.max(r2, area.r1); r += 1) {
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
      if (count > COPY_LIMIT) break;
    }
    const text = toClip(shown);
    clip.current = { text, inputs, r: area.r1, c: area.c1 };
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
    const rows = fill ? area.r2 - area.r1 + 1 : h;
    const cols = fill ? area.c2 - area.c1 + 1 : w;
    if (rows * cols > COPY_LIMIT) { flash(s.tooBig); return; }
    for (let i = 0; i < rows; i += 1) {
      for (let j = 0; j < cols; j += 1) {
        const r = area.r1 + i;
        const c = area.c1 + j;
        if (r >= MAX_ROWS || c >= MAX_COLS) continue;
        const raw = data[fill ? 0 : i]?.[fill ? 0 : j] ?? '';
        const value = own ? shiftFormula(raw, r - own.r - (fill ? 0 : i), c - own.c - (fill ? 0 : j)) : raw;
        if (value !== inputAt(r, c)) edits.push({ r, c, text: value });
      }
    }
    write(edits);
    setSel({ r1: area.r1, c1: area.c1, r2: area.r1 + rows - 1, c2: area.c1 + cols - 1 });
  };

  const attach = () => {
    if (!sheet) return;
    const cells: string[] = [];
    const preview: string[] = [];
    let filled = 0;
    const lastRow = Math.min(area.r2, Math.max(sheet.rows, rowsNow(sheet).length) - 1);
    for (let r = area.r1; r <= lastRow; r += 1) {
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

  const persist = async (change: (b: RawBook) => void) => {
    if (readOnly) return;
    try {
      const raw = JSON.parse(await filesApi.readSource(path, main)) as RawBook;
      change(raw);
      await filesApi.writeSource(path, main, `${JSON.stringify(raw, null, 2)}\n`);
    } catch (e) { flash(String(e)); }
  };

  const addSheet = async () => {
    if (!book || readOnly) return;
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
    if (!r || !book) return;
    const name = r.text.trim();
    if (!name || name === book.sheets[r.index]?.name) return;
    if (BAD_NAME.test(name) || name.length > 31) { flash(s.nameBad); return; }
    if (book.sheets.some((x, i) => i !== r.index && x.name.toLowerCase() === name.toLowerCase())) { flash(s.nameTaken); return; }
    wantSheet.current = name;
    await persist((b) => { const e = entryOf(b, r.index); if (e) e.name = name; });
  };

  const removeSheet = async (index: number) => {
    const target = book?.sheets[index];
    if (!target || (book?.sheets.length ?? 0) < 2) return;
    if (!(await ask(s.removeConfirm(target.name), { title: s.remove, kind: 'warning' }))) return;
    await persist((b) => { b.sheets?.splice(index, 1); });
  };

  const exportXlsx = async () => {
    const dest = await save({ title: s.exportTitle, defaultPath: `${m.name}.xlsx`, filters: [{ name: 'Excel', extensions: ['xlsx'] }] });
    if (!dest) return;
    try { await queue.current; await filesApi.exportSheetsXlsx(path, dest); await revealItemInDir(dest); } catch (e) { flash(String(e)); }
  };

  const importFile = async () => {
    const src = await open({ title: s.importTitle, multiple: false, filters: [{ name: s.filesFilter, extensions: ['xlsx', 'csv', 'tsv'] }] });
    if (!src || Array.isArray(src)) return;
    try {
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
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
      document.body.classList.remove('resizing');
      if (width !== from) void persist((b) => { const en = entryOf(b, active); if (en) en.widths = { ...(en.widths || {}), [name]: width }; });
    };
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
    const lastR = Math.max(0, (sheet?.rows ?? 1) - 1);
    const lastC = Math.max(0, (sheet?.cols ?? 1) - 1);
    if (h.all) setSel({ r1: 0, c1: 0, r2: lastR, c2: lastC });
    else if (h.c < 0) setSel((v) => (extend ? { ...v, c1: 0, r2: h.r, c2: nCols - 1 } : { r1: h.r, c1: 0, r2: h.r, c2: Math.max(lastC, 0) }));
    else if (h.r < 0) setSel((v) => (extend ? { ...v, r1: 0, r2: nRows - 1, c2: h.c } : { r1: 0, c1: h.c, r2: Math.max(lastR, 0), c2: h.c }));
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
    if (h.all) return;
    const onMove = (ev: MouseEvent) => {
      const over = hit(document.elementFromPoint(ev.clientX, ev.clientY));
      if (!over || over.all) return;
      setSel((v) => ({ ...v, r2: over.r < 0 ? v.r2 : over.r, c2: over.c < 0 ? v.c2 : over.c }));
    };
    const onUp = () => { window.removeEventListener('mousemove', onMove); window.removeEventListener('mouseup', onUp); };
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
    const lastR = Math.max(0, (sheet?.rows ?? 1) - 1);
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
      else if (k === 'x') { if (copy()) window.setTimeout(clear, 0); } else if (k === 'a') { e.preventDefault(); setSel({ r1: 0, c1: 0, r2: lastR, c2: lastC }); } else if (k === 'z') { e.preventDefault(); undo(); } else if (k === 'l') { e.preventDefault(); attach(); }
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
    const hitAt = /^(.*)!([A-Z]{1,3})(\d+):/.exec(line);
    const index = hitAt ? book?.sheets.findIndex((x) => x.name === hitAt[1]) ?? -1 : -1;
    if (!hitAt || index < 0) return;
    setActive(index);
    const r = Number(hitAt[3]) - 1;
    const c = [...hitAt[2]].reduce((n, ch) => n * 26 + ch.charCodeAt(0) - 64, 0) - 1;
    setSel({ r1: r, c1: c, r2: r, c2: c });
    focusGrid();
  };

  const cell = (r: number, c: number, top: number) => {
    const k = keyOf(file, r, c);
    const waiting = k in pending;
    const text = waiting ? pending[k] : sheet?.values[r]?.[c] ?? '';
    const kind = waiting ? 'p' : sheet?.kinds[r]?.[c] ?? ' ';
    const on = r === sel.r1 && c === sel.c1;
    const picked = !single && inRange(area, r, c);
    if (!text && !on && !picked) return null;
    return (
      <div key={`${r}:${c}`} data-r={r} data-c={c}
        className={`sh-cell k-${kind === ' ' ? 's' : kind}${picked ? ' sel' : ''}${on ? ' on' : ''}`}
        style={{ left: lefts[c], top, width: lefts[c + 1] - lefts[c] }} title={kind === 'e' ? inputAt(r, c) : undefined}>{text}</div>
    );
  };

  const st = build?.status || 'idle';
  const errors = st === 'error' ? build?.errors ?? [] : [];
  const editing = edit !== null;
  const activeLeft = HEAD_W + lefts[sel.c1] - scroll.x;
  const activeTop = HEAD_H + (sel.r1 < frozen ? sel.r1 * ROW_H : frozen * ROW_H + (sel.r1 - frozen) * ROW_H - scroll.y);
  const hidden = activeLeft < HEAD_W - 1 || (sel.r1 >= frozen && activeTop < HEAD_H + frozen * ROW_H - 1) || activeTop > size.h || activeLeft > size.w;
  const activeW = (lefts[sel.c1 + 1] ?? 0) - (lefts[sel.c1] ?? 0);
  const editW = editing ? Math.min(Math.max(activeW, 14 + (edit?.length ?? 0) * 7.6), Math.max(activeW, size.w - activeLeft - 8)) : activeW;
  const cols: number[] = [];
  for (let c = col0; c < col1; c += 1) cols.push(c);
  const rows: number[] = [];
  for (let r = row0; r < row1; r += 1) rows.push(r);
  const frozenRows: number[] = [];
  for (let r = 0; r < frozen; r += 1) frozenRows.push(r);
  const gridLines = { backgroundSize: `100% ${ROW_H}px` };

  return (
    <section className="pdf-side sheets-side">
      <header className="pdf-toolbar" data-tauri-drag-region>
        {(st === 'building' || st === 'error') && <span className={`pill ${st}`}><span className="pill-dot" />{s.status[st] || st}</span>}
        <span className="muted ellipsis">{note || (readOnly ? s.readOnly : '')}</span>
        <span className="spacer" data-tauri-drag-region />
        <button className="btn sm" disabled={!sheet} onClick={attach} title={s.sendTip}><IChat size={13} /> {s.send}</button>
        <button className="icon-btn" onClick={() => buildApi.now(path)} title={s.rebuild}><IRefresh /></button>
        <button className="icon-btn" disabled={readOnly} onClick={() => void importFile()} title={s.importTip}><IDownload /></button>
        <button className="btn sm" disabled={!sheet} onClick={() => void exportXlsx()} title={s.exportTip}><IExport size={13} /> {s.export}</button>
      </header>
      {errors.length > 0 && showErrors && (
        <div className="build-errors sh-errors">
          <button className="sh-errors-x" onClick={() => setShowErrors(false)} title={t.common.close}>×</button>
          {errors.map((line, i) => <div key={i} className="sh-error" onClick={() => goError(line)}>{line}</div>)}
        </div>
      )}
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
            <div className="sh-heads" style={{ left: HEAD_W, height: HEAD_H }}>
              <div style={{ transform: `translateX(${-scroll.x}px)` }}>
                {cols.map((c) => (
                  <div key={c} data-c={c} className={`sh-head${c >= area.c1 && c <= area.c2 ? ' on' : ''}`} style={{ left: lefts[c], width: lefts[c + 1] - lefts[c], height: HEAD_H }}>
                    {colName(c)}
                    <span className="sh-resize" onMouseDown={(e) => startResize(e, c)} />
                  </div>
                ))}
              </div>
            </div>
            {frozen > 0 && (
              <div className="sh-frozen" style={{ top: HEAD_H, height: frozen * ROW_H }}>
                {frozenRows.map((r) => <div key={r} data-r={r} className={`sh-num${r >= area.r1 && r <= area.r2 ? ' on' : ''}`} style={{ top: r * ROW_H, width: HEAD_W, height: ROW_H }}>{r + 1}</div>)}
                <div className="sh-frozen-cells" style={{ left: HEAD_W, ...gridLines }}>
                  <div style={{ transform: `translateX(${-scroll.x}px)`, width: lefts[nCols] }}>
                    {frozenRows.map((r) => cols.map((c) => cell(r, c, r * ROW_H) ?? <div key={`${r}:${c}`} data-r={r} data-c={c} className="sh-cell" style={{ left: lefts[c], top: r * ROW_H, width: lefts[c + 1] - lefts[c] }} />))}
                  </div>
                </div>
              </div>
            )}
            <div className="sh-nums" style={{ top: HEAD_H + frozen * ROW_H, width: HEAD_W }}>
              <div style={{ transform: `translateY(${-scroll.y}px)` }}>
                {rows.map((r) => <div key={r} data-r={r} className={`sh-num${r >= area.r1 && r <= area.r2 ? ' on' : ''}`} style={{ top: (r - frozen) * ROW_H, width: HEAD_W, height: ROW_H }}>{r + 1}</div>)}
              </div>
            </div>
            <div className="sh-body" ref={body} onScroll={onScroll} style={{ left: HEAD_W, top: HEAD_H + frozen * ROW_H }}>
              <div className="sh-space" style={{ width: lefts[nCols], height: (nRows - frozen) * ROW_H, ...gridLines }}>
                {cols.map((c) => <div key={`v${c}`} className="sh-vline" style={{ left: lefts[c + 1] - 1 }} />)}
                {rows.map((r) => cols.map((c) => cell(r, c, (r - frozen) * ROW_H) ?? <div key={`${r}:${c}`} data-r={r} data-c={c} className="sh-cell" style={{ left: lefts[c], top: (r - frozen) * ROW_H, width: lefts[c + 1] - lefts[c] }} />))}
              </div>
            </div>
            <textarea ref={editor} className={`sh-editor${editing ? ' on' : ''}${hidden ? ' off' : ''}`} rows={1} spellCheck={false} autoFocus
              readOnly={readOnly} value={edit ?? ''} onChange={(e) => { if (!readOnly) setEdit(e.target.value); }}
              onKeyDown={onKey} onPaste={onPaste}
              onBlur={(e) => { if (e.relatedTarget !== bar.current) commit(); }}
              style={{ left: clamp(activeLeft, HEAD_W, Math.max(HEAD_W, size.w - 20)), top: clamp(activeTop, HEAD_H, Math.max(HEAD_H, size.h - ROW_H)), width: editW, height: ROW_H }} />
          </div>
        )}
      <footer className="sh-tabs">
        <button className="icon-btn sm" disabled={readOnly || !book} onClick={() => void addSheet()} title={s.addSheet}><IPlus size={14} /></button>
        <div className="sh-tablist">
          {book?.sheets.map((x, i) => (
            renaming?.index === i
              ? <input key={x.file} className="sh-tab-edit" autoFocus value={renaming.text} onChange={(e) => setRenaming({ index: i, text: e.target.value })}
                onBlur={() => void rename()} onKeyDown={(e) => { if (e.key === 'Enter') void rename(); else if (e.key === 'Escape') setRenaming(null); }} />
              : <button key={x.file} className={`sh-tab${i === active ? ' on' : ''}`} title={x.file}
                onClick={() => { commit(); setActive(i); setSel(ORIGIN); body.current?.scrollTo(0, 0); focusGrid(); }}
                onDoubleClick={() => !readOnly && setRenaming({ index: i, text: x.name })}
                onContextMenu={(e) => { e.preventDefault(); setMenu({ x: e.clientX, y: Math.max(8, e.clientY - 110), index: i }); }}>{x.name}</button>
          ))}
        </div>
        <span className="sh-count muted">{single ? '' : s.size(area.r2 - area.r1 + 1, area.c2 - area.c1 + 1)}</span>
      </footer>
      {menu && book?.sheets[menu.index] && (
        <div className="menu sl-menu" style={{ left: menu.x, top: menu.y }} onMouseDown={(e) => e.stopPropagation()}>
          <button disabled={readOnly} onClick={() => { setRenaming({ index: menu.index, text: book.sheets[menu.index].name }); setMenu(null); }}><IEdit size={13} /> {s.rename}</button>
          <button onClick={() => { onSource(book.sheets[menu.index].file); setMenu(null); }}><ICode size={13} /> {s.openSource}</button>
          <button className="danger" disabled={readOnly || book.sheets.length < 2} onClick={() => { const i = menu.index; setMenu(null); void removeSheet(i); }}><ITrash size={13} /> {s.remove}</button>
        </div>
      )}
    </section>
  );
}
