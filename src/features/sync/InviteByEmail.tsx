import { useEffect, useState } from 'react';
import { syncApi } from '../../shared/api/client';
import { useT } from '../../shared/i18n';
import type { Invitee, SyncRole } from '../../shared/types';
import { IMail } from '../../shared/ui/Icons';
import Select from '../../shared/ui/Select';

const EMAIL = /^[^\s@]{1,64}@[^\s@]{1,190}\.[^\s@]{2,}$/;

export default function InviteByEmail({ path, onInvited }: { path: string; onInvited: () => void }) {
  const t = useT();
  const [email, setEmail] = useState('');
  const [role, setRole] = useState<SyncRole>('editor');
  const [found, setFound] = useState<Invitee | null>(null);
  const [looking, setLooking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<{ text: string; err: boolean } | null>(null);
  const clean = email.trim().toLowerCase();
  const valid = EMAIL.test(clean);

  useEffect(() => {
    setFound(null);
    if (!valid) { setLooking(false); return; }
    setLooking(true);
    let live = true;
    const timer = setTimeout(() => {
      syncApi.invitee(path, clean)
        .then((r) => { if (live) setFound(r); })
        .catch((e) => { if (live) setNote({ text: String(e), err: true }); })
        .finally(() => { if (live) setLooking(false); });
    }, 350);
    return () => { live = false; clearTimeout(timer); };
  }, [clean, valid, path]);

  const member = !!found?.role;
  const send = async () => {
    if (!valid) { setNote({ text: t.sync.inviteBadEmail, err: true }); return; }
    setBusy(true); setNote(null);
    try {
      const r = await syncApi.inviteEmail(path, clean, role);
      setNote(r.mailed ? { text: t.sync.inviteSent(r.email), err: false } : { text: t.sync.inviteNotMailed(r.email), err: true });
      setEmail(''); setFound(null);
      onInvited();
    } catch (e) { setNote({ text: String(e), err: true }); } finally { setBusy(false); }
  };

  return (
    <div className="invite-mail">
      <form className="invite-row" onSubmit={(e) => { e.preventDefault(); if (!member && !busy) void send(); }}>
        <span className="invite-field">
          <IMail size={14} />
          <input
            type="email" value={email} placeholder={t.sync.inviteEmailPlaceholder} spellCheck={false} autoComplete="off"
            onChange={(e) => { setEmail(e.target.value); setNote(null); }}
          />
        </span>
        <Select<SyncRole> value={role} onChange={setRole}
          options={(['editor', 'commenter', 'viewer'] as const).map((r) => ({ value: r, label: t.sync.roles[r] }))} />
        <button className="btn primary sm" disabled={!valid || member || busy || looking}>{t.sync.inviteSend}</button>
      </form>
      {valid && (looking || found) && (
        <div className="share-person invite-found">
          {found?.user?.avatarUrl
            ? <img src={found.user.avatarUrl} alt="" referrerPolicy="no-referrer" />
            : <span className="sync-avatar">{found?.user ? (found.user.name[0] || '?').toUpperCase() : <IMail size={13} />}</span>}
          <span className="share-who">
            <span className="ellipsis">{looking ? t.sync.inviteLooking : found?.user?.name ?? clean}</span>
            <span className="ellipsis muted">
              {looking ? clean
                : member ? t.sync.inviteIsMember(t.sync.roles[found!.role as SyncRole | 'owner'])
                : !found?.user ? t.sync.inviteNoAccount
                : found.pending ? t.sync.invitePending : clean}
            </span>
          </span>
        </div>
      )}
      {note && <p className={`share-note ${note.err ? 'err' : 'ok'}`}>{note.text}</p>}
    </div>
  );
}
