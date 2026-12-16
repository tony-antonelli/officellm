import { useState } from 'react';
import { baseName } from '../../shared/format';
import { useT } from '../../shared/i18n';
import { IFile } from '../../shared/ui/Icons';
import { useTabHold } from '../../shared/tabHold';

export type Pending = { mode: 'truth' | 'res-files' | 'res-link'; paths: string[] };

export default function AddDialog({ pending, onCancel, onDone }: { pending: Pending; onCancel: () => void; onDone: (title: string, description: string, url: string) => void }) {
  const t = useT();
  const [title, setTitle] = useState(pending.paths.length === 1 ? baseName(pending.paths[0]).replace(/\.[^.]+$/, '') : '');
  const [desc, setDesc] = useState('');
  const [url, setUrl] = useState('');
  useTabHold(true);
  const isTruth = pending.mode === 'truth';
  const isLink = pending.mode === 'res-link';
  const ok = isLink ? /^https?:\/\//.test(url.trim()) : true;
  return (
    <div className="modal-back" onMouseDown={(e) => { if (e.target === e.currentTarget) onCancel(); }}>
      <div className="modal">
        <div className="modal-head">
          <div className="modal-title">{isTruth ? t.addDialog.truthTitle : isLink ? t.addDialog.linkTitle : t.addDialog.resTitle}</div>
          <div className="modal-sub">{isTruth ? t.addDialog.truthSub : t.addDialog.resSub}</div>
        </div>
        {!isLink && (
          <div className="pick-list">
            {pending.paths.map((p) => <div key={p} className="pick-item"><IFile size={14} /><code className="ellipsis">{p}</code></div>)}
          </div>
        )}
        {isLink && <label className="field"><span>{t.addDialog.url}</span><input autoFocus value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://…" /></label>}
        {!isTruth && (pending.paths.length <= 1) && <label className="field"><span>{t.addDialog.name}</span><input value={title} onChange={(e) => setTitle(e.target.value)} placeholder={t.addDialog.namePlaceholder} /></label>}
        <label className="field">
          <span>{t.addDialog.description}</span>
          <textarea autoFocus={!isLink} rows={3} value={desc} onChange={(e) => setDesc(e.target.value)}
            placeholder={isTruth ? t.addDialog.truthPlaceholder : t.addDialog.resPlaceholder} />
        </label>
        <div className="modal-foot">
          <button className="btn ghost" onClick={onCancel}>{t.common.cancel}</button>
          <button className="btn primary" disabled={!ok} onClick={() => onDone(title.trim(), desc.trim(), url.trim())}>{t.common.add}</button>
        </div>
      </div>
    </div>
  );
}
