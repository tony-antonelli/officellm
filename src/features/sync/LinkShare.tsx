import { ask } from '@tauri-apps/plugin-dialog';
import { useEffect, useState } from 'react';
import { syncApi, type LinkShare as Share } from '../../shared/api/client';
import { useT } from '../../shared/i18n';
import { useKept } from '../../shared/kept';
import { ICheck, ICopy, ILink } from '../../shared/ui/Icons';

export default function LinkShare({ path, owner }: { path: string; owner: boolean }) {
  const t = useT();
  const s = t.sync;
  const [share, setShare] = useKept<Share | null>(`linkshare:${path}`, null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [copied, setCopied] = useState(false);

  useEffect(() => { syncApi.linkShare(path).then(setShare).catch(() => {}); }, [path]);

  const toggle = async (on: boolean) => {
    if (!on && !(await ask(s.linkOffConfirm, { kind: 'warning' }))) return;
    setBusy(true); setError('');
    try { setShare(await syncApi.setLinkShare(path, on)); } catch (e) { setError(String(e)); } finally { setBusy(false); }
  };
  const copy = () => {
    if (!share?.url) return;
    void navigator.clipboard.writeText(share.url);
    setCopied(true);
    setTimeout(() => setCopied(false), 1500);
  };

  if (!share || (!owner && !share.enabled)) return null;
  return (
    <div className="link-share">
      <div className="share-label">{s.linkTitle}</div>
      {owner && (
        <label className="link-share-toggle">
          <input type="checkbox" checked={share.enabled} disabled={busy} onChange={(e) => void toggle(e.target.checked)} />
          <span>
            <span>{s.linkOn}</span>
            <span className="muted">{s.linkHint}</span>
          </span>
        </label>
      )}
      {share.enabled && share.url && (
        <>
          <div className="link-share-row">
            <ILink size={13} />
            <input readOnly value={share.url} onFocus={(e) => e.currentTarget.select()} />
            <button className="btn sm" onClick={copy}>{copied ? <><ICheck size={12} /> {s.linkCopied}</> : <><ICopy size={12} /> {s.linkCopy}</>}</button>
          </div>
          {owner && <div className="muted link-share-note">{share.build ? s.linkBuilt(new Date(share.build.builtAt).toLocaleString()) : s.linkNoBuild}</div>}
        </>
      )}
      {error && <p className="share-note err" onClick={() => setError('')}>{error}</p>}
    </div>
  );
}
