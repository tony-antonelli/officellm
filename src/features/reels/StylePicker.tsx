import { useEffect, useMemo, useState } from 'react';
import { createPortal } from 'react-dom';
import { convertFileSrc } from '@tauri-apps/api/core';
import { reelsApi, type ReelStyle } from '../../shared/api/client';
import { useT } from '../../shared/i18n';
import { IClose } from '../../shared/ui/Icons';

export default function StylePicker({ current, onPick, onClose }: { current?: string; onPick: (s: ReelStyle) => void; onClose: () => void }) {
  const r = useT().reels;
  const [list, setList] = useState<ReelStyle[] | null>(null);
  const [error, setError] = useState('');
  const [q, setQ] = useState('');
  const [cat, setCat] = useState('');

  useEffect(() => { reelsApi.styles().then(setList).catch((e) => setError(String(e))); }, []);
  const cats = useMemo(() => [...new Set((list ?? []).map((s) => s.category).filter(Boolean))], [list]);
  const shown = (list ?? []).filter((s) => (!cat || s.category === cat)
    && (!q || `${s.id} ${s.name} ${s.blurb} ${s.genre}`.toLowerCase().includes(q.toLowerCase())));

  return createPortal(
    <div className="modal-back" onMouseDown={(e) => { if (e.target === e.currentTarget) onClose(); }}>
      <div className="modal reels-styles" role="dialog" aria-modal="true" aria-label={r.styles} onKeyDown={(e) => { if (e.key === 'Escape') onClose(); }}>
        <div className="modal-head">
          <div className="modal-title">{r.styles}</div>
          <div className="modal-sub">{r.stylesSub}</div>
          <button className="icon-btn modal-x" onClick={onClose} title={r.close}><IClose /></button>
        </div>
        <div className="reels-styles-bar">
          <input autoFocus placeholder={r.styleSearch} value={q} onChange={(e) => setQ(e.target.value)} />
          <div className="seg">
            <button className={!cat ? 'active' : ''} onClick={() => setCat('')}>{r.allStyles}</button>
            {cats.map((c) => <button key={c} className={cat === c ? 'active' : ''} onClick={() => setCat(c)}>{c}</button>)}
          </div>
        </div>
        <div className="reels-styles-grid">
          {!list && <div className="muted">{error || '…'}</div>}
          {shown.map((s) => (
            <button key={s.id} className={`reels-style${s.id === current ? ' on' : ''}`} onClick={() => onPick(s)} title={s.blurb}>
              <span className="reels-style-shot">{s.thumb && <img src={convertFileSrc(s.thumb)} alt="" loading="lazy" />}</span>
              <span className="reels-style-name">{s.id} · {s.name}</span>
              <span className="reels-style-blurb">{s.blurb}</span>
            </button>
          ))}
        </div>
      </div>
    </div>,
    document.body,
  );
}
