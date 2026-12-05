import { open as pickDir } from '@tauri-apps/plugin-dialog';
import { useEffect, useState } from 'react';
import { useAccount } from '../../shared/account';
import { projectsApi, syncApi } from '../../shared/api/client';
import { localProject } from '../../shared/commentLink';
import { useT } from '../../shared/i18n';
import type { InvitePreview } from '../../shared/types';
import { IUsers } from '../../shared/ui/Icons';
import { useOpenSettings } from '../../shared/ui/SettingsContext';
import { JoinScreen, useFetchProgress } from '../home/Fetching';

export default function InviteDialog({ token, onOpen, onClose }: { token: string; onOpen: (path: string) => void; onClose: () => void }) {
  const t = useT();
  const s = t.sync;
  const { account } = useAccount();
  const openSettings = useOpenSettings();
  const [preview, setPreview] = useState<InvitePreview | null>(null);
  const [error, setError] = useState('');
  const [local, setLocal] = useState<string | null>(null);
  const [run, setRun] = useState('');
  const [joinError, setJoinError] = useState('');
  const progress = useFetchProgress(run);

  useEffect(() => {
    setPreview(null); setError(''); setLocal(null);
    if (!account) return;
    let live = true;
    syncApi.invitePreview(token).then(async (p) => {
      if (!live) return;
      setPreview(p);
      if (p.member) { const path = await localProject(p.projectId).catch(() => null); if (live) setLocal(path); }
    }).catch((e) => { if (live) setError(String(e)); });
    return () => { live = false; };
  }, [token, account?.id]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape' && !run) onClose(); };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [run, onClose]);

  const accept = async () => {
    if (local) { onOpen(local); onClose(); return; }
    const parent = await pickDir({ directory: true, title: s.pickFolder, defaultPath: await projectsApi.defaultParentDir() });
    if (!parent || Array.isArray(parent)) return;
    const key = `invite#${Date.now()}`;
    setRun(key); setJoinError('');
    try { onOpen(await syncApi.accept(token, parent, key)); setRun(''); onClose(); } catch (e) { setJoinError(String(e)); }
  };

  if (run) return <JoinScreen progress={progress} error={joinError} onBack={() => { setRun(''); setJoinError(''); }} />;

  const gone = !!preview && preview.expired && !preview.member;
  const wrong = !!preview && !preview.match && !preview.member;
  const ready = !!preview && !gone && !wrong;
  return (
    <div className="modal-back" onMouseDown={(e) => { if (e.target === e.currentTarget) onClose(); }}>
      <div className="modal invite-modal" role="dialog" aria-modal="true" aria-label={s.inviteTitle}>
        <div className="invite-hero">
          {preview?.inviter.avatarUrl
            ? <img className="invite-face" src={preview.inviter.avatarUrl} alt="" referrerPolicy="no-referrer" />
            : <span className="invite-face sync-avatar">{preview ? (preview.inviter.name[0] || '?').toUpperCase() : <IUsers size={18} />}</span>}
          <div className="modal-title">{preview ? preview.projectName : s.inviteTitle}</div>
          <p className="modal-sub">
            {!account ? s.inviteSignIn
              : error ? s.inviteGone
              : !preview ? s.inviteChecking
              : gone ? s.inviteGone
              : wrong ? s.inviteWrongAccount(preview.email ?? '', account.email ?? account.name)
              : preview.member ? s.inviteMember
              : s.inviteBody(preview.inviter.name, preview.projectName, s.roles[preview.role])}
          </p>
        </div>
        <div className="modal-foot">
          <button className="btn ghost" onClick={onClose}>{s.inviteLater}</button>
          {!account || wrong
            ? <button className="btn primary" onClick={() => openSettings('account')}>{s.signIn}</button>
            : ready && <button className="btn primary" onClick={() => void accept()}>{preview.member && local ? s.inviteOpen : s.inviteAccept}</button>}
        </div>
      </div>
    </div>
  );
}
