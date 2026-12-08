import { useCallback, useEffect, useState } from 'react';
import {
  ApiError, createInviteLink, getShare, inviteByEmail, inviteLink, listInvites, listMembers, removeMember, revokeInvite, setMemberRole, setShare,
  type Invite, type Me, type Member, type ProjectInfo, type Role, type Share,
} from '../api';
import { t, when } from '../i18n';
import { Center } from './PreviewTab';
import { button, input, primary } from './TopBar';

const ROLES: Role[] = ['editor', 'commenter', 'viewer'];

function Copy({ text }: { text: string }) {
  const [done, setDone] = useState(false);
  return (
    <button className={button} onClick={async () => { await navigator.clipboard.writeText(text); setDone(true); setTimeout(() => setDone(false), 1500); }}>
      {done ? t.copied : t.copy}
    </button>
  );
}

export function PeopleTab({ project, me }: { project: ProjectInfo; me: Me }) {
  const owner = project.role === 'owner';
  const [members, setMembers] = useState<Member[] | null>(null);
  const [invites, setInvites] = useState<Invite[]>([]);
  const [share, setShareState] = useState<Share | null>(null);
  const [failed, setFailed] = useState(false);
  const [email, setEmail] = useState('');
  const [role, setRole] = useState<Role>('editor');
  const [note, setNote] = useState('');
  const [link, setLink] = useState('');

  const load = useCallback(() => {
    listMembers(project.id).then((r) => setMembers(r.members)).catch(() => setFailed(true));
    getShare(project.id).then(setShareState).catch(() => {});
    if (owner) listInvites(project.id).then(setInvites).catch(() => {});
  }, [project.id, owner]);
  useEffect(load, [load]);

  const act = async (fn: () => Promise<unknown>) => {
    setNote('');
    try {
      await fn();
      load();
    } catch (e) {
      setNote(e instanceof ApiError && e.code === 'already_member' ? e.code : t.failed);
    }
  };

  if (failed) return <Center>{t.error}</Center>;
  if (!members) return <Center>{t.loading}</Center>;
  const pending = invites.filter((i) => !i.expired && !i.acceptedAt && i.email);

  return (
    <div className="h-full overflow-auto">
      <div className="mx-auto grid max-w-3xl gap-8 px-6 py-6">
        <section className="grid gap-3">
          <h2 className="font-semibold">{t.members}</h2>
          <ul className="divide-y divide-line rounded-xl border border-line bg-white">
            {members.map((m) => (
              <li key={m.id} className="flex items-center gap-3 px-4 py-3">
                {m.avatarUrl ? <img src={m.avatarUrl} alt="" className="size-8 rounded-full" /> : <span className="grid size-8 place-items-center rounded-full bg-sunken text-sm">{m.name.slice(0, 1)}</span>}
                <div className="min-w-0 flex-1">
                  <div className="truncate text-sm">{m.name} {m.id === me.id && <span className="text-muted">{t.you}</span>}</div>
                  {m.email && <div className="truncate text-xs text-muted">{m.email}</div>}
                </div>
                {owner && m.role !== 'owner' ? (
                  <select value={m.role} onChange={(e) => act(() => setMemberRole(project.id, m.id, e.target.value as Role))} className={input}>
                    {ROLES.map((r) => <option key={r} value={r}>{t.roles[r]}</option>)}
                  </select>
                ) : (
                  <span className="text-xs text-muted">{t.roles[m.role]}</span>
                )}
                {owner && m.role !== 'owner' && (
                  <button className="text-xs text-muted hover:text-red-600" onClick={() => confirm(t.confirmRemove) && act(() => removeMember(project.id, m.id))}>{t.remove}</button>
                )}
                {!owner && m.id === me.id && (
                  <button className="text-xs text-muted hover:text-red-600" onClick={async () => { if (confirm(t.confirmLeave)) { await removeMember(project.id, me.id); window.location.assign('/app/'); } }}>{t.leave}</button>
                )}
              </li>
            ))}
          </ul>
        </section>

        {owner && (
          <section className="grid gap-3">
            <h2 className="font-semibold">{t.invite}</h2>
            <form
              className="flex flex-wrap gap-2"
              onSubmit={(e) => {
                e.preventDefault();
                const to = email.trim();
                if (!to) return;
                void act(async () => {
                  const r = await inviteByEmail(project.id, to, role);
                  setEmail('');
                  setNote(r.mailed ? t.invited(to) : t.inviteMailFailed);
                });
              }}
            >
              <input type="email" required value={email} onChange={(e) => setEmail(e.target.value)} placeholder={t.inviteEmail} className={`${input} min-w-56 flex-1`} />
              <select value={role} onChange={(e) => setRole(e.target.value as Role)} className={input}>
                {ROLES.map((r) => <option key={r} value={r}>{t.roles[r]}</option>)}
              </select>
              <button type="submit" className={primary}>{t.sendInvite}</button>
              <button type="button" className={button} onClick={() => act(async () => setLink(inviteLink((await createInviteLink(project.id, role)).token)))}>{t.createLink}</button>
            </form>
            {note && <p className="text-xs text-muted">{note}</p>}
            {link && (
              <div className="flex items-center gap-2">
                <input readOnly value={link} className={`${input} flex-1`} onFocus={(e) => e.target.select()} />
                <Copy text={link} />
              </div>
            )}
            {pending.length > 0 && (
              <div className="grid gap-2">
                <h3 className="text-sm text-muted">{t.pending}</h3>
                <ul className="divide-y divide-line rounded-xl border border-line bg-white">
                  {pending.map((i) => (
                    <li key={i.id} className="flex items-center gap-3 px-4 py-2 text-sm">
                      <span className="min-w-0 flex-1 truncate">{i.inviteeName ?? i.email}</span>
                      <span className="text-xs text-muted">{t.roles[i.role]} · {t.expires(when(i.expiresAt))}</span>
                      <button className="text-xs text-muted hover:text-red-600" onClick={() => act(() => revokeInvite(project.id, i.id))}>{t.revoke}</button>
                    </li>
                  ))}
                </ul>
              </div>
            )}
          </section>
        )}

        {share && (owner || share.enabled) && (
          <section className="grid gap-3">
            <div className="flex items-center gap-3">
              <div className="flex-1">
                <h2 className="font-semibold">{t.linkShare}</h2>
                <p className="text-xs text-muted">{t.linkShareBody}</p>
              </div>
              {owner && (
                <button className={share.enabled ? button : primary} onClick={() => act(async () => setShareState(await setShare(project.id, !share.enabled)))}>
                  {share.enabled ? t.linkOff : t.linkOn}
                </button>
              )}
            </div>
            {share.enabled && share.url && (
              <div className="flex items-center gap-2">
                <input readOnly value={share.url} className={`${input} flex-1`} onFocus={(e) => e.target.select()} />
                <Copy text={share.url} />
              </div>
            )}
          </section>
        )}
      </div>
    </div>
  );
}
