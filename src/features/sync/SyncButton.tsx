import { ask } from '@tauri-apps/plugin-dialog';
import { useEffect, useState } from 'react';
import { syncApi } from '../../shared/api/client';
import { useAccount } from '../../shared/account';
import { fmtSize, timeAgo } from '../../shared/format';
import { useT } from '../../shared/i18n';
import type { Invite, Members, SharePreview, SyncRole, SyncStatus } from '../../shared/types';
import { ICloud, ICopy, IDoc, IFolder, IRefresh } from '../../shared/ui/Icons';
import { useOpenSettings } from '../../shared/ui/SettingsContext';

const TONE: Record<SyncStatus['phase'], string> = {
  off: '', signed_out: 'muted', idle: 'ok', syncing: 'run', offline: 'muted', conflict: 'wait', error: 'err',
};

export function SyncButton({ status, onOpen }: { status: SyncStatus | null; onOpen: () => void }) {
  const t = useT();
  const phase = status?.phase ?? 'off';
  const tone = TONE[phase];
  return (
    <button className="rail-btn" data-tip={t.sync.tip(t.sync.phase[phase])} aria-label={t.sync.title} onClick={onOpen}>
      <ICloud />
      {tone && <span className={`sync-dot ${tone}`} />}
    </button>
  );
}

export default function SyncDialog({ path, status, setStatus, onClose, onOpenFile }: {
  path: string; status: SyncStatus | null; setStatus: (s: SyncStatus) => void;
  onClose: () => void; onOpenFile: (file: string) => void;
}) {
  const t = useT();
  const { account } = useAccount();
  const openSettings = useOpenSettings();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [members, setMembers] = useState<Members | null>(null);
  const [inviteRole, setInviteRole] = useState<SyncRole>('editor');
  const [invite, setInvite] = useState<Invite | null>(null);
  const [copied, setCopied] = useState(false);
  const linked = !!status?.cloudId;
  const owner = members?.role === 'owner';

  const run = async <T,>(f: () => Promise<T>) => {
    setBusy(true); setError('');
    try { return await f(); } catch (e) { setError(String(e)); return undefined; } finally { setBusy(false); }
  };
  const loadMembers = () => syncApi.members(path).then(setMembers).catch((e) => setError(String(e)));
  useEffect(() => { if (linked && account) loadMembers(); }, [linked, !!account]);
  const [preview, setPreview] = useState<SharePreview | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  useEffect(() => {
    if (linked || !account) return;
    syncApi.preview(path).then((p) => {
      setPreview(p);
      setPicked(new Set(p.external.filter((e) => e.exists).map((e) => e.id)));
    }).catch((e) => setError(String(e)));
  }, [linked, !!account]);
  const total = preview ? preview.bytes + preview.external.filter((e) => picked.has(e.id)).reduce((n, e) => n + e.bytes, 0) : 0;
  const over = !!preview && total > preview.limit;
  const toggle = (id: string) => setPicked((s) => { const n = new Set(s); if (n.has(id)) n.delete(id); else n.add(id); return n; });

  const share = () => run(async () => { setStatus(await syncApi.share(path, [...picked])); });
  const now = () => run(async () => { setStatus(await syncApi.now(path)); });
  const unlink = async () => {
    if (!(await ask(t.sync.unlinkConfirm, { kind: 'warning' }))) return;
    await run(async () => { setStatus(await syncApi.unlink(path)); setMembers(null); });
  };
  const leave = async () => {
    if (!account || !(await ask(t.sync.leaveConfirm, { kind: 'warning' }))) return;
    await run(async () => {
      await syncApi.removeMember(path, account.id);
      setStatus(await syncApi.unlink(path));
      setMembers(null);
    });
  };
  const createInvite = () => run(async () => { setInvite(await syncApi.invite(path, inviteRole)); setCopied(false); });
  const copy = async () => {
    if (!invite) return;
    await navigator.clipboard.writeText(invite.token);
    setCopied(true);
  };
  const setRole = (user: string, role: SyncRole) => run(async () => setMembers(await syncApi.setRole(path, user, role)));
  const remove = async (user: string, name: string) => {
    if (!(await ask(t.sync.removeConfirm(name), { kind: 'warning' }))) return;
    await run(async () => setMembers(await syncApi.removeMember(path, user)));
  };

  const phase = status?.phase ?? 'off';
  return (
    <div className="modal-back" onMouseDown={(e) => { if (e.target === e.currentTarget) onClose(); }}>
      <div className="modal sync-modal" onKeyDown={(e) => { if (e.key === 'Escape') onClose(); }}>
        <div className="modal-head">
          <div className="modal-title">{t.sync.title}</div>
          <div className="modal-sub">{t.sync.sub}</div>
        </div>

        {!account ? (
          <div className="sync-empty">
            <p>{t.sync.signInFirst}</p>
            <button className="btn primary" onClick={() => { onClose(); openSettings('account'); }}>{t.sync.signIn}</button>
          </div>
        ) : !linked ? (
          <div className="share-plan">
            <p className="share-intro">{t.sync.shareIntro}</p>
            {!preview ? <div className="muted">…</div> : (
              <>
                <div className="share-own"><IFolder size={14} /> {t.sync.projectSize(preview.files, fmtSize(preview.bytes))}</div>
                {preview.external.length > 0 && (
                  <div className="field">
                    <span>{t.sync.externalTitle}</span>
                    <div className="sync-list">
                      {preview.external.map((e) => (
                        <label key={e.id} className={`share-item ${e.exists ? '' : 'gone'}`} title={e.path}>
                          <input type="checkbox" disabled={!e.exists || busy} checked={picked.has(e.id)} onChange={() => toggle(e.id)} />
                          {e.kind === 'file' ? <IDoc size={14} /> : <IFolder size={14} />}
                          <span className="share-name">
                            <span className="ellipsis">{e.name}</span>
                            <span className="ellipsis muted share-path">{e.path}</span>
                          </span>
                          <span className="muted share-size">{e.exists ? t.sync.itemSize(e.files, fmtSize(e.bytes)) : t.sync.missing}</span>
                        </label>
                      ))}
                    </div>
                    <div className="hint">{t.sync.externalHint}</div>
                  </div>
                )}
                <div className={`share-total ${over ? 'over' : ''}`}>
                  <div className="share-bar"><i style={{ width: `${Math.min(100, (total / preview.limit) * 100)}%` }} /></div>
                  <span>{t.sync.total(fmtSize(total), fmtSize(preview.limit))}</span>
                </div>
                {over && <div className="banner err">{t.sync.overLimit}</div>}
                <button className="btn primary" disabled={busy || over} onClick={share}><ICloud /> {busy ? t.sync.sharing : t.sync.share}</button>
              </>
            )}
          </div>
        ) : (
          <>
            <div className="sync-state">
              <span className={`sync-dot inline ${TONE[phase]}`} />
              <span>{t.sync.phase[phase]}</span>
              {status && status.lastSync > 0 && <span className="muted">· {t.sync.lastSync(timeAgo(status.lastSync))}</span>}
              <button className="btn sm ghost" disabled={busy || phase === 'syncing'} onClick={now}><IRefresh size={14} /> {t.sync.now}</button>
            </div>
            {status?.message && <div className={`banner ${phase === 'error' ? 'err' : ''}`}>{status.message}</div>}
            {status?.role && status.role !== 'owner' && status.role !== 'editor' && <div className="hint">{t.sync.readOnly}</div>}

            {status && status.conflicts.length > 0 && (
              <div className="field">
                <span>{t.sync.conflicts}</span>
                <div className="sync-list">
                  {status.conflicts.map((f) => (
                    <button key={f} className="sync-file" onClick={() => { onClose(); onOpenFile(f); }}><code>{f}</code></button>
                  ))}
                </div>
                <div className="hint">{t.sync.conflictsHint}</div>
              </div>
            )}

            {members && (
              <div className="field">
                <span>{t.sync.members}</span>
                <div className="sync-list">
                  {members.members.map((u) => (
                    <div key={u.id} className="sync-member">
                      {u.avatarUrl ? <img src={u.avatarUrl} alt="" /> : <span className="sync-avatar">{(u.name[0] || '?').toUpperCase()}</span>}
                      <span className="ellipsis">{u.name}{u.id === account.id && <span className="muted"> ({t.sync.you})</span>}</span>
                      {owner && u.role !== 'owner' ? (
                        <>
                          <select value={u.role === 'commenter' ? 'viewer' : u.role} disabled={busy} onChange={(e) => setRole(u.id, e.target.value as SyncRole)}>
                            <option value="editor">{t.sync.roles.editor}</option>
                            <option value="viewer">{t.sync.roles.viewer}</option>
                          </select>
                          <button className="btn sm ghost" disabled={busy} onClick={() => remove(u.id, u.name)}>{t.sync.remove}</button>
                        </>
                      ) : <span className="muted sync-role">{t.sync.roles[u.role]}</span>}
                    </div>
                  ))}
                </div>
              </div>
            )}

            {owner && (
              <div className="field">
                <span>{t.sync.invite}</span>
                <div className="path-row">
                  <select value={inviteRole} onChange={(e) => { setInviteRole(e.target.value as SyncRole); setInvite(null); }}>
                    <option value="editor">{t.sync.roles.editor}</option>
                    <option value="viewer">{t.sync.roles.viewer}</option>
                  </select>
                  <button className="btn" disabled={busy} onClick={createInvite}>{t.sync.createInvite}</button>
                </div>
                {invite && (
                  <>
                    <div className="path-row">
                      <code className="ellipsis sync-token">{invite.token}</code>
                      <button className="btn ghost" onClick={copy}><ICopy /> {copied ? t.sync.copied : t.sync.copy}</button>
                    </div>
                    <div className="hint">{t.sync.inviteHint}</div>
                  </>
                )}
              </div>
            )}
          </>
        )}

        {error && <div className="banner err" onClick={() => setError('')}>{error}</div>}
        <div className="modal-foot">
          {linked && account && (members && !owner
            ? <button className="btn ghost danger-soft sync-left" disabled={busy} onClick={leave}>{t.sync.leave}</button>
            : <button className="btn ghost sync-left" disabled={busy} onClick={unlink}>{t.sync.unlink}</button>)}
          <button className="btn" onClick={onClose}>{t.common.close}</button>
        </div>
      </div>
    </div>
  );
}
