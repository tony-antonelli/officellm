// Khung PDF bên phải: trạng thái build, khoanh vùng, zoom, xuất PDF.
import { forwardRef, useEffect, useImperativeHandle, useRef, useState } from 'react';
import { save } from '@tauri-apps/plugin-dialog';
import { api, type BuildState } from '../lib/api';
import { PdfPane } from '../lib/pdfpane.js';
import { IExport, IMinus, IPlus, IRefresh, IRegion } from './Icons';

export type PdfHandle = { pane: () => PdfPane | null };

const STATUS: Record<string, string> = { building: 'Đang build…', ok: 'Đã build', error: 'Lỗi build', idle: 'Sẵn sàng' };

export default forwardRef<PdfHandle, {
  path: string; name: string; build: BuildState | null; onAttach: (a: any, update?: boolean) => void;
}>(function PdfPanel({ path, name, build, onAttach }, ref) {
  const host = useRef<HTMLDivElement>(null);
  const pane = useRef<PdfPane | null>(null);
  const [scale, setScale] = useState(100);
  const [page, setPage] = useState('');
  const [region, setRegion] = useState(false);
  const [note, setNote] = useState('');
  const attachRef = useRef(onAttach);
  attachRef.current = onAttach;

  useImperativeHandle(ref, () => ({ pane: () => pane.current }), []);

  useEffect(() => {
    const p = new PdfPane(host.current!, {
      project: path,
      onAttach: (a: any, u?: boolean) => attachRef.current(a, u),
      onScale: setScale,
      onPage: setPage,
    });
    pane.current = p;
    return () => { p.destroy(); pane.current = null; };
  }, [path]);

  useEffect(() => {
    if (!build) return;
    if (build.status === 'error') pane.current?.buildFailed();
    if (build.status !== 'building' && build.version) pane.current?.load(build.version);
    if (build.status !== 'building' && !build.version) pane.current?.ready.then(() => pane.current?.showEmpty(build.status === 'error' ? 'Build lỗi, chưa có PDF.' : 'Chưa có PDF. Bản đầu tiên sẽ hiện ở đây khi build xong.'));
  }, [build?.status, build?.version]);

  useEffect(() => { pane.current?.setRegionMode(region); }, [region]);
  useEffect(() => {
    const k = (e: KeyboardEvent) => {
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
    const dest = await save({ title: 'Xuất PDF', defaultPath: `${name}.pdf`, filters: [{ name: 'PDF', extensions: ['pdf'] }] });
    if (!dest) return;
    try { await api.exportPdf(path, dest); setNote(`Đã xuất ${dest.split('/').pop()}`); }
    catch (e) { setNote(String(e)); }
    setTimeout(() => setNote(''), 4000);
  };

  const st = build?.status || 'idle';
  const info = st === 'building' ? build?.reason : build?.finishedAt ? `${(build.durationMs / 1000).toFixed(1)} s · ${new Date(build.finishedAt).toLocaleTimeString('vi-VN')}` : '';
  const errs = (build?.errors || []).filter((l) => !/^warning/.test(l));

  return (
    <section className="pdf-side">
      <header className="pdf-toolbar" data-tauri-drag-region>
        <span className={`pill ${st}`}><span className="pill-dot" />{STATUS[st] || st}</span>
        <span className="muted ellipsis">{note || info}</span>
        <span className="spacer" data-tauri-drag-region />
        <button className={`tool-btn ${region ? 'active' : ''}`} onClick={() => setRegion((v) => !v)} title="Khoanh một vùng để đưa vào chat (R)"><IRegion /> Khoanh vùng</button>
        <div className="seg">
          <button onClick={() => pane.current?.zoomOut()} title="Thu nhỏ"><IMinus /></button>
          <button className="zoom-level" onClick={() => pane.current?.fitWidth()} title="Vừa chiều rộng">{scale}%</button>
          <button onClick={() => pane.current?.zoomIn()} title="Phóng to"><IPlus /></button>
        </div>
        <span className="page-info">{page}</span>
        <button className="icon-btn" onClick={() => api.buildNow(path)} title="Build lại ngay"><IRefresh /></button>
        <button className="btn primary sm" onClick={exportPdf} title="Lưu bản PDF ra nơi khác"><IExport /> Xuất PDF</button>
      </header>
      {st === 'error' && <div className="build-errors">{errs.join('\n')}{build?.log ? `\n\n${build.log}` : ''}</div>}
      <div className="pdf-panel" ref={host} />
    </section>
  );
});
