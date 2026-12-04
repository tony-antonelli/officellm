import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from 'react';
import { save } from '@tauri-apps/plugin-dialog';
import { buildApi, filesApi } from '../../shared/api/client';
import { useT } from '../../shared/i18n';
import type { BuildState } from '../../shared/types';
import { PdfPane } from './pdfpane.js';
import { IExport, IMinus, IPlus, IRefresh, IRegion } from '../../shared/ui/Icons';
import { useTabActive, useTabActiveRef } from '../../shared/ui/TabContext';

const SLEEP_MS = 2 * 60_000;

export type PdfHandle = { pane: () => PdfPane | null };

export default forwardRef<PdfHandle, {
  path: string; name: string; build: BuildState | null; onAttach: (a: any, update?: boolean) => void;
  onSource: (s: { file: string; line: number }) => void;
}>(function PdfPanel({ path, name, build, onAttach, onSource }, ref) {
  const t = useT();
  const host = useRef<HTMLDivElement>(null);
  const pane = useRef<PdfPane | null>(null);
  const live = useTabActiveRef();
  const visible = useTabActive();
  const [scale, setScale] = useState(100);
  const [page, setPage] = useState('');
  const [region, setRegion] = useState(false);
  const [note, setNote] = useState('');
  const attachRef = useRef(onAttach);
  attachRef.current = onAttach;
  const sourceRef = useRef(onSource);
  sourceRef.current = onSource;

  useImperativeHandle(ref, () => ({ pane: () => pane.current }), []);

  useEffect(() => {
    const p = new PdfPane(host.current!, {
      project: path,
      onAttach: (a: any, u?: boolean) => attachRef.current(a, u),
      onScale: setScale,
      onPage: setPage,
      onSource: (s: { file: string; line: number } | null) => {
        if (s) sourceRef.current(s);
        else { setNote(t.editor.notFound); setTimeout(() => setNote(''), 3000); }
      },
    });
    pane.current = p;
    return () => { p.destroy(); pane.current = null; };
  }, [path]);

  useEffect(() => {
    if (!build) return;
    if (build.status === 'error') pane.current?.buildFailed();
    if (build.status !== 'building' && build.version) pane.current?.load(build.version);
    if (build.status !== 'building' && !build.version) pane.current?.ready.then(() => pane.current?.showEmpty(build.status === 'error' ? t.pdf.failedEmpty : t.pdf.empty));
  }, [build?.status, build?.version]);

  useEffect(() => { pane.current?.setRegionMode(region); }, [region]);
  useEffect(() => {
    if (visible) {
      void pane.current?.wake();
      requestAnimationFrame(() => pane.current?.refit());
      return;
    }
    const id = setTimeout(() => void pane.current?.sleep(), SLEEP_MS);
    return () => clearTimeout(id);
  }, [visible]);
  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      if (!live.current) return;
      const t = e.target as HTMLElement;
      const typing = t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable);
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'l') { if (pane.current?.addSelection()) e.preventDefault(); }
      else if (!typing && e.key.toLowerCase() === 'r' && !e.metaKey && !e.ctrlKey) setRegion((v) => !v);
      else if (e.key === 'Escape') setRegion(false);
    };
    window.addEventListener('keydown', k);
    return () => window.removeEventListener('keydown', k);
  }, []);

  const exportPdf = async () => {
    const dest = await save({ title: t.pdf.exportTitle, defaultPath: `${name}.pdf`, filters: [{ name: 'PDF', extensions: ['pdf'] }] });
    if (!dest) return;
    try { await filesApi.exportPdf(path, dest); setNote(t.pdf.exported(dest.split('/').pop() || dest)); }
    catch (e) { setNote(String(e)); }
    setTimeout(() => setNote(''), 4000);
  };

  const st = build?.status || 'idle';
  const info = st === 'building' ? build?.reason : build?.finishedAt ? `${(build.durationMs / 1000).toFixed(1)} s · ${new Date(build.finishedAt).toLocaleTimeString(t.locale)}` : '';
  const errs = (build?.errors || []).filter((l) => !/^warning/.test(l));

  return (
    <section className="pdf-side">
      <header className="pdf-toolbar" data-tauri-drag-region>
        <span className={`pill ${st}`}><span className="pill-dot" />{t.pdf.status[st] || st}</span>
        <span className="muted ellipsis">{note || info}</span>
        <span className="spacer" data-tauri-drag-region />
        <button className={`tool-btn ${region ? 'active' : ''}`} onClick={() => setRegion((v) => !v)} title={t.pdf.regionTip}><IRegion /> {t.pdf.region}</button>
        <div className="seg">
          <button onClick={() => pane.current?.zoomOut()} title={t.pdf.zoomOut}><IMinus /></button>
          <button className="zoom-level" onClick={() => pane.current?.fitWidth()} title={t.pdf.fitWidth}>{scale}%</button>
          <button onClick={() => pane.current?.zoomIn()} title={t.pdf.zoomIn}><IPlus /></button>
        </div>
        <span className="page-info">{page}</span>
        <button className="icon-btn" onClick={() => buildApi.now(path)} title={t.pdf.rebuild}><IRefresh /></button>
        <button className="btn primary sm" onClick={exportPdf} title={t.pdf.exportTip}><IExport /> {t.pdf.exportTitle}</button>
      </header>
      {st === 'error' && <div className="build-errors">{errs.join('\n')}{build?.log ? `\n\n${build.log}` : ''}</div>}
      <div className="pdf-panel" ref={host} />
    </section>
  );
});
