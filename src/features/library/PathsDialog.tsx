import { open } from '@tauri-apps/plugin-dialog';
import { useEffect, useMemo, useState } from 'react';
import { filesApi } from '../../shared/api/client';
import { baseName, fmtSize } from '../../shared/format';
import { useT } from '../../shared/i18n';
import { useTabHold } from '../../shared/tabHold';
import type { FileStat } from '../../shared/types';
import { ICheck, IClose, IFile, IFolder, IInfo, ILink, IPen, ITruth } from '../../shared/ui/Icons';

const lines = (text: string) => text.split('\n').map((l) => l.trim()).filter(Boolean);

export default function PathsDialog({ project, onCancel, onDone }: {
  project: string; onCancel: () => void; onDone: (paths: string[], description: string) => Promise<void>;
}) {
  const t = useT();
  const d = t.addDialog;
  const [text, setText] = useState('');
  const [desc, setDesc] = useState('');
  const [checked, setChecked] = useState<FileStat[]>([]);
  const [checking, setChecking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  useTabHold(true);
  const inputs = useMemo(() => lines(text), [text]);

  useEffect(() => {
    if (!inputs.length) { setChecked([]); return; }
    setChecking(true);
    const h = setTimeout(() => {
      filesApi.inspectPaths(project, inputs)
        .then(setChecked)
        .catch(() => setChecked([]))
        .finally(() => setChecking(false));
    }, 220);
    return () => clearTimeout(h);
  }, [inputs, project]);

  const found = checked.filter((c) => c.exists);

  const browse = async (directory: boolean) => {
    const r = await open({ directory, multiple: true, title: directory ? t.library.attachFolder : t.library.attachFile });
    if (!r) return;
    const picked = Array.isArray(r) ? r : [r];
    setText((cur) => [...lines(cur), ...picked].join('\n'));
  };

  const submit = async () => {
    setBusy(true);
    setError('');
    try {
      await onDone(found.map((f) => f.path), desc.trim());
    } catch (e) {
      setError(String((e as { message?: string })?.message ?? e));
      setBusy(false);
    }
  };

  return (
    <div className="modal-back" onMouseDown={(e) => { if (e.target === e.currentTarget) onCancel(); }}>
      <div className="modal paths-modal" role="dialog" aria-labelledby="paths-title">
        <div className="paths-head">
          <span className="skill-tile green md" aria-hidden="true"><ITruth size={16} /></span>
          <div>
            <div className="modal-title" id="paths-title">{d.pathsTitle}</div>
            <div className="modal-sub">{d.pathsSub}</div>
          </div>
        </div>

        <div className="field">
          <div className="paths-label">
            <span><ILink size={13} /> {d.paths}</span>
            <span className="grow" />
            <button type="button" className="btn ghost sm" onClick={() => browse(true)}><IFolder size={13} /> {t.library.folder}</button>
            <button type="button" className="btn ghost sm" onClick={() => browse(false)}><IFile size={13} /> {t.library.file}</button>
          </div>
          <textarea
            className="paths-input" autoFocus rows={4} spellCheck={false} value={text}
            placeholder={d.pathsPlaceholder} onChange={(e) => setText(e.target.value)}
          />
          <div className="paths-hint"><IInfo size={12} /> {d.pathsHint}</div>
        </div>

        {inputs.length > 0 && (
          <div className="paths-check" aria-live="polite">
            {checked.map((c) => (
              <div key={c.path} className={`paths-item ${c.exists ? '' : 'bad'}`}>
                <span className="paths-item-ic">{!c.exists ? <IClose size={12} /> : c.isDir ? <IFolder size={13} /> : <IFile size={13} />}</span>
                <span className="paths-item-name">{baseName(c.path) || c.path}</span>
                <code className="paths-item-path ellipsis" title={c.path}>{c.path}</code>
                <span className="paths-item-side">{!c.exists ? d.notFound : c.isDir ? t.library.folder : fmtSize(c.size)}</span>
              </div>
            ))}
            <div className="paths-summary">
              {checking ? <><span className="spinner sm" /> {d.checking}</> : <><ICheck size={12} /> {d.found(found.length)}</>}
            </div>
          </div>
        )}

        <label className="field">
          <span><IPen size={13} /> {d.description}</span>
          <textarea rows={2} value={desc} onChange={(e) => setDesc(e.target.value)} placeholder={d.truthPlaceholder} />
        </label>

        {error && <div className="agent-error" role="alert">{error}</div>}
        <div className="modal-foot">
          <button className="btn ghost" onClick={onCancel}><IClose size={12} /> {t.common.cancel}</button>
          <button className="btn primary" disabled={busy || checking || !found.length} onClick={submit}>
            {busy ? <span className="spinner sm" /> : <ITruth size={13} />} {d.attachN(found.length)}
          </button>
        </div>
      </div>
    </div>
  );
}
