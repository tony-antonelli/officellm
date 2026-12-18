import Viewers from '../sync/Viewers';
import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from 'react';
import { save } from '@tauri-apps/plugin-dialog';
import { buildApi, filesApi } from '../../shared/api/client';
import { useT } from '../../shared/i18n';
import type { BuildState, Comment, Peer } from '../../shared/types';
import { createPortal } from 'react-dom';
import { PdfPane } from './pdfpane.js';
import { exportDoc, type DocFormat } from './exportDoc';
import { IS_WEB } from '../../shared/platform';
import MarginComments, { type MarginDraft, type MarginLayout } from '../collab/MarginComments';
import { IChevron, IClose, IExport, IMinus, IPlus, IPointer, IRefresh, IRegion, ISearch } from '../../shared/ui/Icons';
import { useTabActive, useTabActiveRef } from '../../shared/ui/TabContext';
import { memoryPolicy, onMemoryRelease, useAway } from '../../shared/memory';
import { useTabHold } from '../../shared/tabHold';

export type PdfComment = { file: string | null; line: number; quote: string; page: number; y: number };

export type PdfHandle = { openExport: () => void; pane: () => PdfPane | null; goToPage: (n: number) => void; find: (q: string) => void; cite: (tries: string[], page?: number | null) => Promise<boolean> };

export default forwardRef<PdfHandle, {
  path: string; name: string; build: BuildState | null; onAttach: (a: any, update?: boolean) => void;
  exam?: boolean;
  onSource: (s: { file: string; line: number }) => void;
  canComment?: boolean; fallbackFile?: string | null; notes?: Comment[]; onChanged?: () => void; statusSlot?: HTMLElement | null;
  focus?: { id: string; nonce: number } | null; onFocused?: (found: boolean) => void;
  onPageNumber?: (n: number) => void; viewers?: Peer[]; viewPage?: number; onJump?: (p: Peer) => void; joining?: boolean;
}>(function PdfPanel({ path, name, build, onAttach, onSource, exam, canComment, fallbackFile, notes, onChanged, statusSlot, focus, onFocused, onPageNumber, viewers = [], viewPage = 0, onJump, joining }, ref) {
  const pageNumberRef = useRef(onPageNumber);
  pageNumberRef.current = onPageNumber;
  const t = useT();
  const host = useRef<HTMLDivElement>(null);
  const pane = useRef<PdfPane | null>(null);
  const live = useTabActiveRef();
  const visible = useTabActive();
  const away = useAway();
  const [scale, setScale] = useState(100);
  const [page, setPage] = useState('');
  const [region, setRegion] = useState(false);
  const side = useRef<HTMLElement>(null);
  const [note, setNote] = useState('');
  const noteTimer = useRef(0);
  const [busy, setBusy] = useState(false);
  const [teacherCopy, setTeacherCopy] = useState<string | null>(null);
  useEffect(() => {
    if (!exam || IS_WEB) return;
    let active = true;
    filesApi.inspectPaths(path, ['giao-vien.tex']).then(([file]) => {
      if (active) setTeacherCopy(file?.exists && !file.isDir ? path : null);
    }).catch(() => { if (active) setTeacherCopy(null); });
    return () => { active = false; };
  }, [exam, path, build?.finishedAt]);
  useTabHold(busy);
  const [exportAt, setExportAt] = useState<{ x: number; y: number } | null>(null);
  const exportBtn = useRef<HTMLButtonElement>(null);
  const openExportRef = useRef(() => {});
  const [finding, setFinding] = useState(false);
  const [query, setQuery] = useState('');
  const [found, setFound] = useState<{ current: number; total: number; state: number | null }>({ current: 0, total: 0, state: null });
  const findBox = useRef<HTMLInputElement>(null);
  const attachRef = useRef(onAttach);
  attachRef.current = onAttach;
  const sourceRef = useRef(onSource);
  sourceRef.current = onSource;
  const [draft, setDraft] = useState<MarginDraft | null>(null);
  const [layout, setLayout] = useState<MarginLayout | null>(null);
  const [margin, setMargin] = useState<HTMLElement | null>(null);
  const notesRef = useRef<Comment[]>([]);
  notesRef.current = notes ?? [];
  const draftRef = useRef<MarginDraft | null>(null);
  draftRef.current = draft;
  const fallbackRef = useRef(fallbackFile);
  fallbackRef.current = fallbackFile;
  const relayout = () => {
    const p = pane.current;
    if (!p) return;
    const d = draftRef.current;
    const items = [...notesRef.current.map((c) => ({ id: c.id, quote: c.quote })), ...(d ? [{ id: 'draft', page: d.page, y: d.y }] : [])];
    const apply = (merge: boolean) => (l: unknown) => {
      if (pane.current !== p || !l) return;
      const next = l as MarginLayout;
      setLayout((prev) => (merge && prev ? { ...next, tops: { ...prev.tops, ...next.tops } } : next));
    };
    void p.anchors(items, true).then(apply(true)).then(() => p.anchors(items, false)).then(apply(false));
  };
  const relayoutRef = useRef(relayout);
  relayoutRef.current = relayout;
  const openFindRef = useRef(() => {});
  const focusedRef = useRef(0);
  const focusedCb = useRef(onFocused);
  focusedCb.current = onFocused;
  useEffect(() => {
    if (!focus) return;
    const id = setTimeout(() => { if (focusedRef.current !== focus.nonce) { focusedRef.current = focus.nonce; focusedCb.current?.(false); } }, 6000);
    return () => clearTimeout(id);
  }, [focus?.nonce]);
  useEffect(() => {
    if (!focus || focusedRef.current === focus.nonce) return;
    const top = layout?.tops[focus.id];
    const c = pane.current?.container as HTMLElement | undefined;
    if (top == null || !c) return;
    focusedRef.current = focus.nonce;
    c.scrollTo({ top: Math.max(0, top - c.clientHeight / 3), behavior: 'smooth' });
    focusedCb.current?.(true);
  }, [focus?.nonce, layout]);

  useImperativeHandle(ref, () => ({
    openExport: () => openExportRef.current(),
    pane: () => pane.current,
    goToPage: (n: number) => {
      const v = (pane.current as unknown as { viewer?: { pagesCount: number; scrollPageIntoView: (o: { pageNumber: number }) => void } } | null)?.viewer;
      if (v && n >= 1 && n <= v.pagesCount) v.scrollPageIntoView({ pageNumber: n });
    },
    find: (q: string) => { void pane.current?.find(q); },
    cite: async (tries: string[], page?: number | null) => {
      const p = pane.current;
      if (!p) return false;
      for (const q of tries) if (q && await p.locate(q)) return true;
      const v = (p as unknown as { viewer?: { pagesCount: number; scrollPageIntoView: (o: { pageNumber: number }) => void } }).viewer;
      if (page && v && page <= v.pagesCount) v.scrollPageIntoView({ pageNumber: page });
      return false;
    },
  }), []);

  useEffect(() => {
    const p = new PdfPane(host.current!, {
      project: path,
      onAttach: (a: any, u?: boolean) => attachRef.current(a, u),
      onScale: setScale,
      onFind: setFound,
      onPage: setPage,
      onPageNumber: (n: number) => pageNumberRef.current?.(n),
      onLayout: () => relayoutRef.current(),
      onComment: (c: PdfComment) => {
        const file = c.file ?? fallbackRef.current;
        if (!file) return;
        const quote = c.file ? c.quote : `${t.pdf.pageRef(String(c.page))} · ${c.quote}`;
        setDraft({ file, line: c.line || 1, quote, page: c.page, y: c.y });
      },
      onSource: (s: { file: string; line: number } | null) => {
        if (s) sourceRef.current(s);
        else { setNote(t.editor.notFound); setTimeout(() => setNote(''), 3000); }
      },
    });
    pane.current = p;
    setMargin(p.margin);
    return () => { p.destroy(); pane.current = null; };
  }, [path]);

  useEffect(() => {
    if (!build) return;
    if (joining && !build.version) { pane.current?.ready.then(() => pane.current?.showEmpty(t.pdf.joining)); return; }
    if (build.status === 'error') pane.current?.buildFailed();
    if (build.status !== 'building' && build.version) pane.current?.load(build.version);
    if (build.status !== 'building' && !build.version) pane.current?.ready.then(() => pane.current?.showEmpty(build.status === 'error' ? t.pdf.failedEmpty : t.pdf.empty));
  }, [build?.status, build?.version, joining]);

  useEffect(() => { pane.current?.setRegionMode(region); }, [region]);
  useEffect(() => { if (pane.current) pane.current.canComment = !!canComment; if (!canComment) setDraft(null); }, [canComment]);
  useEffect(() => {
    if (!finding) return;
    if (!query.trim()) { setFound({ current: 0, total: 0, state: null }); void pane.current?.clearFind(); return; }
    const id = setTimeout(() => void pane.current?.find(query), 180);
    return () => clearTimeout(id);
  }, [query, finding, build?.version]);
  const openFind = () => { setFinding(true); requestAnimationFrame(() => { findBox.current?.focus(); findBox.current?.select(); }); };
  const closeFind = () => { setFinding(false); setFound({ current: 0, total: 0, state: null }); void pane.current?.clearFind(); };
  openFindRef.current = openFind;
  const step = (previous: boolean) => { if (query.trim()) void pane.current?.find(query, { again: true, previous }); };
  useEffect(() => {
    if (visible && !away) {
      void pane.current?.wake();
      requestAnimationFrame(() => pane.current?.refit());
      return;
    }
    if (away) { void pane.current?.sleep(); return; }
    const id = setTimeout(() => void pane.current?.sleep(), memoryPolicy().pdfSleepMs);
    return () => clearTimeout(id);
  }, [visible, away]);
  useEffect(() => onMemoryRelease(() => {
    if (live.current) pane.current?.trim(1);
    else void pane.current?.sleep();
  }), []);
  useEffect(() => {
    if (!region) return;
    const out = (e: PointerEvent) => { if (!side.current?.contains(e.target as Node)) setRegion(false); };
    window.addEventListener('pointerdown', out, true);
    return () => window.removeEventListener('pointerdown', out, true);
  }, [region]);
  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      if (!live.current) return;
      const t = e.target as HTMLElement;
      const typing = t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable);
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'f' && !t?.closest?.('.cm-editor, .chat, textarea')) { e.preventDefault(); openFindRef.current(); }
      else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'l') { if (pane.current?.addSelection()) e.preventDefault(); }
      else if (!typing && e.key.toLowerCase() === 'r' && !e.metaKey && !e.ctrlKey) setRegion((v) => !v);
      else if (e.key === 'Escape') setRegion(false);
    };
    window.addEventListener('keydown', k);
    return () => window.removeEventListener('keydown', k);
  }, []);

  const say = (text: string, ms = 4000) => {
    clearTimeout(noteTimer.current);
    setNote(text);
    noteTimer.current = window.setTimeout(() => setNote(''), ms);
  };
  const hold = (text: string) => { clearTimeout(noteTimer.current); setNote(text); };
  const exportAs = async (title: string, label: string, ext: string, run: (dest: string) => Promise<string[] | void>, fileName = name) => {
    if (busy) return;
    const dest = await save({ title, defaultPath: `${fileName}.${ext}`, filters: [{ name: label, extensions: [ext] }] });
    if (!dest) return;
    setBusy(true);
    try {
      const warnings = (await run(dest)) || [];
      say([t.pdf.exported(dest.split(/[\\/]/).pop() || dest), ...warnings].join(' · '), warnings.length ? 10_000 : 4000);
    } catch (e) { say(String(e), 10_000); }
    finally { setBusy(false); }
  };
  const exportPdf = () => exportAs(exam ? t.pdf.examStudent : t.pdf.exportTitle, 'PDF', 'pdf',
    (dest) => filesApi.exportPdf(path, dest), exam ? `${name} - ${t.pdf.examStudentName}` : name);
  const exportTeacher = () => exportAs(t.pdf.examTeacher, 'PDF', 'pdf',
    (dest) => filesApi.exportExamTeacherPdf(path, dest), `${name} - ${t.pdf.examTeacherName}`);
  const exportSource = () => exportAs(t.pdf.sourceTitle, 'ZIP', 'zip', (dest) => filesApi.exportDocSource(path, dest));
  const convert = (format: DocFormat) =>
    exportAs(format === 'docx' ? t.pdf.wordTitle : t.pdf.markdownTitle, format === 'docx' ? 'Word' : 'Markdown', format, (dest) =>
      exportDoc(path, format, dest, (s) => hold(s.kind === 'download' ? t.pdf.gettingPandoc(s.percent) : t.pdf.converting)));
  const openExport = () => {
    if (busy) return;
    if (IS_WEB) { void exportPdf(); return; }
    const r = exportBtn.current?.getBoundingClientRect();
    if (r) setExportAt((v) => (v ? null : { x: Math.max(8, r.right - 240), y: r.bottom + 4 }));
  };
  openExportRef.current = openExport;
  useEffect(() => {
    if (!exportAt) return;
    const close = () => setExportAt(null);
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape') close(); };
    window.addEventListener('mousedown', close);
    window.addEventListener('keydown', key);
    return () => { window.removeEventListener('mousedown', close); window.removeEventListener('keydown', key); };
  }, [exportAt]);
  const pick = (run: () => Promise<void>) => () => { setExportAt(null); void run(); };

  const st = build?.status || 'idle';
  const info = st === 'building' ? build?.reason : build?.finishedAt ? `${(build.durationMs / 1000).toFixed(1)} s · ${new Date(build.finishedAt).toLocaleTimeString(t.locale)}` : '';

  const zoomBar = (
    <>
      {page && <span className="sb-item sb-page">{page}</span>}
      <span className="sb-item sb-zoom">
        <button type="button" className="sb-zbtn" onClick={() => pane.current?.zoomOut()} title={t.pdf.zoomOut}><IMinus size={11} /></button>
        <input
          type="range" min={25} max={300} step={5} value={Math.min(300, Math.max(25, scale))}
          aria-label={t.pdf.zoom} title={t.pdf.zoom}
          onChange={(e) => pane.current?.setZoom(Number(e.target.value))}
          style={{ ['--fill' as string]: `${((Math.min(300, Math.max(25, scale)) - 25) / 275) * 100}%` }}
        />
        <button type="button" className="sb-zbtn" onClick={() => pane.current?.zoomIn()} title={t.pdf.zoomIn}><IPlus size={11} /></button>
        <button type="button" className="sb-zlevel" onClick={() => pane.current?.fitWidth()} title={t.pdf.fitWidth}>{scale}%</button>
      </span>
    </>
  );

  return (
    <section className="pdf-side" ref={side}>
      <Viewers people={viewers} page={viewPage} onJump={onJump} />
      {statusSlot && visible && createPortal(zoomBar, statusSlot)}
      <header className="pdf-toolbar" data-tauri-drag-region>
        {(st === 'building' || st === 'error') && <span className={`pill ${st}`}><span className="pill-dot" />{t.pdf.status[st] || st}</span>}
        <span className="muted ellipsis" title={note || undefined}>{note || (st === 'building' ? info : '')}</span>
        <span className="spacer" data-tauri-drag-region />
        <button className={`icon-btn ${finding ? 'on' : ''}`} onClick={() => (finding ? closeFind() : openFind())} title={t.pdf.findTip}><ISearch /></button>
        <div className="seg">
          <button className={region ? '' : 'active'} onClick={() => setRegion(false)} title={t.pdf.selectTip}><IPointer /></button>
          <button className={region ? 'active' : ''} onClick={() => setRegion((v) => !v)} title={t.pdf.regionTip}><IRegion /></button>
        </div>
        {!statusSlot && <span className="page-info">{page}</span>}
        <button className="icon-btn" onClick={() => buildApi.now(path)} title={t.pdf.rebuild}><IRefresh /></button>
        <button ref={exportBtn} className="btn primary sm" disabled={busy} onMouseDown={(e) => e.stopPropagation()} onClick={openExport} title={IS_WEB ? t.pdf.exportPdfTip : t.pdf.exportTip}
          aria-haspopup={IS_WEB ? undefined : 'menu'} aria-expanded={IS_WEB ? undefined : !!exportAt}>
          <IExport /> {IS_WEB ? t.pdf.exportTitle : t.pdf.export} {!IS_WEB && <IChevron size={12} />}
        </button>
      </header>
      {exportAt && createPortal(
        <div className="menu sl-menu sl-export" style={{ left: exportAt.x, top: exportAt.y }} onMouseDown={(e) => e.stopPropagation()}>
          <button onClick={pick(exportPdf)}><span>{exam ? t.pdf.examStudent : t.pdf.asPdf}</span><small>{exam ? t.pdf.examStudentNote : t.pdf.asPdfNote}</small></button>
          {exam && teacherCopy === path && <button onClick={pick(exportTeacher)}><span>{t.pdf.examTeacher}</span><small>{t.pdf.examTeacherNote}</small></button>}
          <button onClick={pick(exportSource)}><span>{t.pdf.asSource}</span><small>{exam && teacherCopy === path ? t.pdf.examSourceNote : t.pdf.asSourceNote}</small></button>
          <button onClick={pick(() => convert('docx'))}><span>{t.pdf.asWord}</span><small>{t.pdf.asWordNote}</small></button>
          <button onClick={pick(() => convert('md'))}><span>{t.pdf.asMarkdown}</span><small>{t.pdf.asMarkdownNote}</small></button>
        </div>, document.body)}
      {finding && (
        <div className="pdf-find" role="search">
          <ISearch size={13} />
          <input
            ref={findBox} value={query} placeholder={t.pdf.findPlaceholder} aria-label={t.pdf.findPlaceholder}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') { e.preventDefault(); step(e.shiftKey); }
              if (e.key === 'Escape') { e.preventDefault(); closeFind(); }
            }}
          />
          <span className={`pdf-find-count ${query.trim() && found.state === 1 ? 'none' : ''}`}>
            {query.trim() ? (found.state === 1 ? t.pdf.findNone : found.total ? `${found.current}/${found.total}` : '…') : ''}
          </span>
          <button className="icon-btn xs flip" title={t.pdf.findPrev} disabled={!found.total} onClick={() => step(true)}><IChevron size={13} /></button>
          <button className="icon-btn xs" title={t.pdf.findNext} disabled={!found.total} onClick={() => step(false)}><IChevron size={13} /></button>
          <button className="icon-btn xs" title={t.pdf.findClose} onClick={closeFind}><IClose size={12} /></button>
        </div>
      )}
      <div className="pdf-panel" ref={host} />
      {margin && canComment !== undefined && (
        <MarginComments host={margin} path={path} notes={notes ?? []} draft={draft} layout={layout} focus={focus}
          onLayout={relayout} onOpen={(f, l) => onSource({ file: f, line: l })}
          onCancel={() => setDraft(null)} onChanged={() => onChanged?.()} />
      )}
    </section>
  );
});
