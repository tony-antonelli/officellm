import { ask } from '@tauri-apps/plugin-dialog';
import { useEffect, useRef, useState } from 'react';
import { syncApi } from '../../shared/api/client';
import { useAccount } from '../../shared/account';
import { fmtSize, timeAgo } from '../../shared/format';
import { useT } from '../../shared/i18n';
import { tint } from '../../shared/people';
import type { Invite, InviteInfo, Members, Peer, SharePreview, SyncRole, SyncStatus, Transfer } from '../../shared/types';
import { ICheck, ICloud, ICopy, IDoc, IFolder, IRefresh, ITrash } from '../../shared/ui/Icons';
import { useOpenSettings } from '../../shared/ui/SettingsContext';
import { TransferLine, useTransfer } from './Transfer';

const TONE: Record<SyncStatus['phase'], string> = {
  off: '', signed_out: 'muted', idle: 'ok', syncing: 'run', offline: 'muted', conflict: 'wait', read_only: 'err', error: 'err',
};


function Faces({ people }: { people: Peer[] }) {
  const t = useT();
  const seen = new Set<string>();
  const unique = people.filter((p) => !seen.has(p.id) && seen.add(p.id));
  if (!unique.length) return null;
  const shown = unique.slice(0, 3);
  return (
    <div className="faces">
      {shown.map((p) => (
        <span key={p.id} className="face" style={{ borderColor: tint(p.id) }} title={t.sync.viewing(p.name, p.file, p.line)}>
          {p.avatarUrl ? <img src={p.avatarUrl} alt="" /> : <span style={{ background: tint(p.id) }}>{(p.name[0] || '?').toUpperCase()}</span>}
        </span>
      ))}
      {unique.length > shown.length && <span className="face more">{t.sync.more(unique.length - shown.length)}</span>}
    </div>
  );
}

export default function ShareMenu({ path, name, status, setStatus, onOpenFile, people, onFork }: {
  path: string; name: string; status: SyncStatus | null; setStatus: (s: SyncStatus) => void;
  onOpenFile: (file: string) => void; people: Peer[]; onFork?: () => void;
}) {
  const t = useT();
  const { account } = useAccount();
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const phase = status?.phase ?? 'off';
  const tone = TONE[phase];
  const transfer = useTransfer(path);

  useEffect(() => {
    if (!open) return;
    const down = (e: MouseEvent) => { if (!box.current?.contains(e.target as Node)) setOpen(false); };
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape') setOpen(false); };
    window.addEventListener('mousedown', down);
    window.addEventListener('keydown', key);
    return () => { window.removeEventListener('mousedown', down); window.removeEventListener('keydown', key); };
  }, [open]);

  return (
    <div className="share" ref={box}>
      <Faces people={people.filter((p) => p.id !== account?.id)} />
      <button
        className={`share-btn ${open ? 'on' : ''} ${phase === 'read_only' ? 'blocked' : ''}`}
        title={transfer ? `${t.sync.transferKind[transfer.kind as 'copy' | 'upload' | 'download']} · ${t.sync.transferCount(Math.min(transfer.done + 1, transfer.total), transfer.total)}` : t.sync.tip(t.sync.phase[phase])}
        aria-expanded={open} onClick={() => setOpen((v) => !v)}
      >
        <ICloud size={15} /> {t.sync.share}
        {transfer ? <span className="share-pct">{transfer.total ? Math.round((transfer.done / transfer.total) * 100) : 0}%</span> : tone && <span className={`sync-dot ${tone}`} />}
      </button>
      {open && (
        <SharePanel
          path={path} name={name} status={status} setStatus={setStatus} transfer={transfer}
          onClose={() => setOpen(false)} onOpenFile={onOpenFile} onFork={onFork}
        />
      )}
    </div>
  );
}

function ShareItems({ preview, picked, toggle, busy, title, hint }: {
  preview: SharePreview; picked: Set<string>; toggle: (id: string) => void; busy: boolean; title: string; hint: string;
}) {
  const t = useT();
  const total = shareTotal(preview, picked);
  const over = total > preview.limit;
  const overOutside = tooBig(preview, picked).length > 0;
  return (
    <>
      {preview.external.length > 0 && (
        <>
          <div className="share-label" title={hint}>{title}</div>
          <div className="share-list">
            {preview.external.map((e) => {
              return (
                <label key={e.id} className={`share-item ${e.exists ? '' : 'gone'}`} title={e.shared && !e.exists ? t.sync.originGone : e.path}>
                  <input type="checkbox" disabled={!e.exists || busy} checked={picked.has(e.id)} onChange={() => toggle(e.id)} />
                  {e.kind === 'file' ? <IDoc size={13} /> : <IFolder size={13} />}
                  <span className="ellipsis share-name">{e.name}</span>
                  {e.shared && <span className="share-tag">{t.sync.sharedTag}</span>}
                  <span className={`muted share-size ${picked.has(e.id) && e.bytes > preview.resourceLimit ? 'over' : ''}`}>{e.exists || e.shared ? fmtSize(e.bytes) : t.sync.missing}</span>
                </label>
              );
            })}
          </div>
        </>
      )}
      <div className={`share-total ${over ? 'over' : ''}`}>
        <div className="share-bar"><i style={{ width: `${Math.min(100, (total / preview.limit) * 100)}%` }} /></div>
        <span>{t.sync.total(fmtSize(total), fmtSize(preview.limit))}</span>
      </div>
      {over && <p className="share-note err">{t.sync.overLimit}</p>}
      {overOutside && <p className="share-note err">{t.sync.overOutside(fmtSize(preview.resourceLimit))}</p>}
    </>
  );
}

const outsideTotal = (p: SharePreview, picked: Set<string>) =>
  p.external.filter((e) => picked.has(e.id) && (e.shared || e.exists)).reduce((n, e) => n + e.bytes, 0);

const shareTotal = (p: SharePreview, picked: Set<string>) => p.bytes + outsideTotal(p, picked);

const tooBig = (p: SharePreview, picked: Set<string>) =>
  p.external.filter((e) => picked.has(e.id) && (e.shared || e.exists) && e.bytes > p.resourceLimit);

const overLimits = (p: SharePreview, picked: Set<string>) => shareTotal(p, picked) > p.limit || tooBig(p, picked).length > 0;

const sameSet = (a: Set<string>, b: Set<string>) => a.size === b.size && [...a].every((x) => b.has(x));

function SharePanel({ path, name, status, setStatus, onClose, onOpenFile, transfer, onFork }: {
  path: string; name: string; status: SyncStatus | null; setStatus: (s: SyncStatus) => void; transfer: Transfer | null;
  onClose: () => void; onOpenFile: (file: string) => void; onFork?: () => void;
}) {
  const t = useT();
  const { account } = useAccount();
  const openSettings = useOpenSettings();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [members, setMembers] = useState<Members | null>(null);
  const [inviteRole, setInviteRole] = useState<SyncRole>('editor');
  const [invite, setInvite] = useState<Invite | null>(null);
  const [codes, setCodes] = useState<InviteInfo[]>([]);
  const [copied, setCopied] = useState(false);
  const [preview, setPreview] = useState<SharePreview | null>(null);
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [initial, setInitial] = useState<Set<string>>(new Set());
  const linked = !!status?.cloudId;
  const owner = members?.role === 'owner';
  const phase = status?.phase ?? 'off';

  const run = async <T,>(f: () => Promise<T>) => {
    setBusy(true); setError('');
    try { return await f(); } catch (e) { setError(String(e)); return undefined; } finally { setBusy(false); }
  };
  useEffect(() => {
    if (!account) return;
    if (linked) syncApi.members(path).then(setMembers).catch((e) => setError(String(e)));
    if (linked) syncApi.invites(path).then(setCodes).catch(() => {});
    loadPreview();
  }, [linked, !!account]);

  const loadPreview = () => syncApi.preview(path).then((p) => {
    setPreview(p);
    const start = new Set(p.external.filter((e) => (linked ? e.shared : e.exists)).map((e) => e.id));
    setPicked(start);
    setInitial(start);
  }).catch((e) => setError(String(e)));

  const over = !!preview && overLimits(preview, picked);
  const canEdit = !!status?.role && (status.role === 'owner' || status.role === 'editor');
  const dirty = !sameSet(picked, initial);
  const updateShared = () => run(async () => { setStatus(await syncApi.updateShared(path, [...picked])); await loadPreview(); });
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
  const fork = () => { onClose(); onFork?.(); };
  const createInvite = () => run(async () => {
    const made = await syncApi.invite(path, inviteRole);
    setInvite(made);
    setCopied(false);
    setCodes(await syncApi.invites(path));
  });
  const revoke = async (id: string) => {
    if (!(await ask(t.sync.revokeConfirm, { kind: 'warning' }))) return;
    await run(async () => {
      setCodes(await syncApi.revokeInvite(path, id));
      if (invite?.id === id) setInvite(null);
    });
  };
  const copy = async () => {
    if (!invite) return;
    await navigator.clipboard.writeText(invite.token);
    setCopied(true);
  };
  const setRole = (user: string, role: SyncRole) => run(async () => setMembers(await syncApi.setRole(path, user, role)));
  const remove = async (user: string, who: string) => {
    if (!(await ask(t.sync.removeConfirm(who), { kind: 'warning' }))) return;
    await run(async () => setMembers(await syncApi.removeMember(path, user)));
  };

  return (
    <div className="share-pop" role="dialog" aria-label={t.sync.title}>
      <div className="share-head">
        <div className="share-title ellipsis">{t.sync.shareTitle(name)}</div>
        {linked && account && (
          <div className="share-status">
            <span className={`sync-dot inline ${TONE[phase]}`} />
            <span className="ellipsis">{t.sync.phase[phase]}{status && status.lastSync > 0 ? ` · ${timeAgo(status.lastSync)}` : ''}</span>
            <button className="icon-btn sm" title={t.sync.now} disabled={busy || phase === 'syncing'} onClick={now}><IRefresh size={13} /></button>
          </div>
        )}
      </div>
      {transfer && <TransferLine transfer={transfer} />}

      {!account ? (
        <div className="share-body">
          <p className="share-note">{t.sync.signInFirst}</p>
          <div className="share-foot">
            <button className="btn primary sm" onClick={() => { onClose(); openSettings('account'); }}>{t.sync.signIn}</button>
          </div>
        </div>
      ) : !linked ? (
        <div className="share-body">
          <p className="share-note">{t.sync.shareIntro}</p>
          {!preview ? <div className="muted share-note">…</div> : (
            <>
              <div className="share-own"><IFolder size={13} /> {t.sync.projectSize(preview.files, fmtSize(preview.bytes))}</div>
              <ShareItems preview={preview} picked={picked} toggle={toggle} busy={busy} title={t.sync.externalTitle} hint={t.sync.externalHint} />
              <div className="share-foot">
                <button className="btn primary sm" disabled={busy || over} onClick={share}>{busy ? t.sync.sharing : t.sync.share}</button>
              </div>
            </>
          )}
        </div>
      ) : (
        <div className="share-body">
          {phase === 'read_only' ? (
            <div className="share-blocked" role="alert">
              <p>{status?.message}</p>
              {onFork && <button className="btn sm danger-solid" title={t.sync.forkTip} onClick={fork}>{t.sync.fork}</button>}
            </div>
          ) : (
            <>
              {status?.message && <p className={`share-note ${phase === 'error' ? 'err' : ''}`}>{status.message}</p>}
              {status?.role === 'viewer' && (
                <div className="share-note">
                  {t.sync.readOnly}
                  {onFork && <div className="share-foot"><button className="btn sm" title={t.sync.forkTip} onClick={fork}>{t.sync.fork}</button></div>}
                </div>
              )}
            </>
          )}

          {status && status.conflicts.length > 0 && (
            <>
              <div className="share-label" title={t.sync.conflictsHint}>{t.sync.conflicts}</div>
              <div className="share-list">
                {status.conflicts.map((f) => (
                  <button key={f} className="share-item link" onClick={() => { onClose(); onOpenFile(f); }}><IDoc size={13} /><span className="ellipsis">{f}</span></button>
                ))}
              </div>
            </>
          )}

          {canEdit && preview && preview.external.length > 0 && (
            <div className="share-knowledge">
              <ShareItems preview={preview} picked={picked} toggle={toggle} busy={busy} title={t.sync.knowledgeTitle} hint={t.sync.knowledgeHint} />
              {dirty && (
                <div className="share-foot">
                  <button className="btn ghost sm" disabled={busy} onClick={() => setPicked(new Set(initial))}>{t.common.cancel}</button>
                  <button className="btn primary sm" disabled={busy || over} onClick={updateShared}>{busy ? t.sync.updating : t.sync.update}</button>
                </div>
              )}
            </div>
          )}

          {owner && (
            <div className="share-invite">
              <select value={inviteRole} onChange={(e) => { setInviteRole(e.target.value as SyncRole); setInvite(null); }}>
                <option value="editor">{t.sync.roles.editor}</option>
                <option value="commenter">{t.sync.roles.commenter}</option>
                <option value="viewer">{t.sync.roles.viewer}</option>
              </select>
              <button className="btn sm" disabled={busy} onClick={createInvite}>{t.sync.createInvite}</button>
            </div>
          )}
          {invite && (
            <div className="share-token" title={t.sync.inviteHint}>
              <code className="ellipsis">{invite.token}</code>
              <button className="icon-btn sm" title={copied ? t.sync.copied : t.sync.copy} onClick={copy}>{copied ? <ICheck size={13} /> : <ICopy size={13} />}</button>
            </div>
          )}

          {owner && codes.length > 0 && (
            <>
              <div className="share-label">{t.sync.invites}</div>
              <div className="share-list">
                {codes.map((c) => (
                  <div key={c.id} className={`share-item ${c.expired ? 'gone' : ''}`}>
                    <span className="share-tag">{t.sync.roles[c.role]}</span>
                    <span className="ellipsis share-name">{t.sync.inviteUses(c.uses)}</span>
                    <span className="muted share-size">{c.expired ? t.sync.inviteExpired : timeAgo(c.createdAt)}</span>
                    <button className="icon-btn sm danger" title={t.sync.revoke} disabled={busy} onClick={() => revoke(c.id)}><ITrash size={13} /></button>
                  </div>
                ))}
              </div>
            </>
          )}

          {members && (
            <>
              <div className="share-label">{t.sync.members}</div>
              <div className="share-people">
                {members.members.map((u) => (
                  <div key={u.id} className="share-person">
                    {u.avatarUrl ? <img src={u.avatarUrl} alt="" /> : <span className="sync-avatar">{(u.name[0] || '?').toUpperCase()}</span>}
                    <span className="share-who">
                      <span className="ellipsis">{u.name}{u.id === account.id && <span className="muted"> ({t.sync.you})</span>}</span>
                      {u.email && <span className="ellipsis muted">{u.email}</span>}
                    </span>
                    {owner && u.role !== 'owner' ? (
                      <select
                        value={u.role} disabled={busy}
                        onChange={(e) => (e.target.value === 'remove' ? remove(u.id, u.name) : setRole(u.id, e.target.value as SyncRole))}
                      >
                        <option value="editor">{t.sync.roles.editor}</option>
                        <option value="commenter">{t.sync.roles.commenter}</option>
                        <option value="viewer">{t.sync.roles.viewer}</option>
                        <option value="remove">{t.sync.remove}</option>
                      </select>
                    ) : <span className="muted share-role">{t.sync.roles[u.role]}</span>}
                  </div>
                ))}
              </div>
            </>
          )}

          <div className="share-foot">
            {members && !owner
              ? <button className="share-link danger" disabled={busy} onClick={leave}>{t.sync.leave}</button>
              : <button className="share-link" disabled={busy} onClick={unlink}>{t.sync.unlink}</button>}
          </div>
        </div>
      )}
      {error && <p className="share-note err" onClick={() => setError('')}>{error}</p>}
    </div>
  );
}
