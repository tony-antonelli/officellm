import { useEffect, useRef, useState } from 'react';
import { syncApi } from '../../shared/api/client';
import { useAccount } from '../../shared/account';
import { signalApp } from '../../shared/appActions';
import { localProject } from '../../shared/commentLink';
import { timeAgo } from '../../shared/format';
import { useT } from '../../shared/i18n';
import { tint } from '../../shared/people';
import type { Notice, Notices, NotifyPrefs } from '../../shared/types';

const POLL = 60_000;

export default function NotificationBell() {
  const dict = useT();
  const t = dict.notify;
  const { account } = useAccount();
  const [data, setData] = useState<Notices | null>(null);
  const [prefs, setPrefs] = useState<NotifyPrefs | null>(null);
  const [open, setOpen] = useState(false);
  const [hint, setHint] = useState('');
  const box = useRef<HTMLDivElement>(null);

  const load = () => syncApi.notifications().then(setData).catch(() => {});
  useEffect(() => {
    if (!account) { setData(null); return; }
    void load();
    const id = setInterval(load, POLL);
    const focus = () => void load();
    window.addEventListener('focus', focus);
    return () => { clearInterval(id); window.removeEventListener('focus', focus); };
  }, [account?.id]);
  useEffect(() => {
    if (!open) return;
    setHint('');
    void load();
    if (account) syncApi.notifyPrefs().then(setPrefs).catch(() => setPrefs(null));
    const down = (e: MouseEvent) => { if (!box.current?.contains(e.target as Node)) setOpen(false); };
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape') setOpen(false); };
    window.addEventListener('mousedown', down);
    window.addEventListener('keydown', key);
    return () => { window.removeEventListener('mousedown', down); window.removeEventListener('keydown', key); };
  }, [open]);

  if (!account) return null;
  const unread = data?.unread ?? 0;

  const markAll = async () => {
    await syncApi.notificationsRead().catch(() => {});
    setData((d) => (d ? { unread: 0, items: d.items.map((i) => ({ ...i, read: true })) } : d));
  };

  const go = async (n: Notice) => {
    if (!n.read) {
      void syncApi.notificationsRead([n.id]).catch(() => {});
      setData((d) => (d ? { unread: Math.max(0, d.unread - 1), items: d.items.map((i) => (i.id === n.id ? { ...i, read: true } : i)) } : d));
    }
    if (!n.projectId) return;
    const path = await localProject(n.projectId).catch(() => null);
    if (!path) { setHint(t.notLocal); return; }
    setOpen(false);
    signalApp({ type: 'link', project: n.projectId, comment: n.commentId ?? '' });
  };

  const title = (n: Notice) => {
    const who = n.actor?.name || '?';
    return n.kind === 'mention' ? t.mention(who) : n.kind === 'reply' ? t.reply(who) : n.kind === 'reaction' ? t.reaction(who) : t.comment(who);
  };

  return (
    <div className="nt" ref={box}>
      <button className={`nt-btn ${open ? 'on' : ''}`} title={t.title} aria-label={t.title} aria-haspopup="dialog" aria-expanded={open} onClick={() => setOpen((v) => !v)}>
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"><path d="M10.268 21a2 2 0 0 0 3.464 0" /><path d="M3.262 15.326A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.673C19.41 13.956 18 12.499 18 8A6 6 0 0 0 6 8c0 4.499-1.411 5.956-2.738 7.326" /></svg>
        {unread > 0 && <span className="nt-count">{unread > 99 ? '99+' : unread}</span>}
      </button>
      {open && (
        <div className="nt-pop" role="dialog" aria-label={t.title}>
          <div className="nt-head">
            <b>{t.title}</b>
            {unread > 0 && <button className="nt-link" onClick={() => void markAll()}>{t.markAll}</button>}
          </div>
          {hint && <div className="nt-hint">{hint}</div>}
          <div className="nt-list">
            {!data?.items.length
              ? <div className="nt-empty">{data ? t.empty : dict.common.loading}</div>
              : data.items.map((n) => (
                <button key={n.id} className={`nt-item ${n.read ? '' : 'unread'}`} onClick={() => void go(n)}>
                  <span className="nt-face" style={{ background: tint(n.actor?.id ?? n.id) }}>{(n.actor?.name[0] || '?').toUpperCase()}</span>
                  <span className="nt-main">
                    <span className="nt-title">{title(n)}</span>
                    <span className="nt-excerpt">{n.excerpt}</span>
                    <span className="nt-meta ellipsis">{n.projectName}{n.path ? ` · ${n.path.split('/').pop()}` : ''} · {timeAgo(n.createdAt)}</span>
                  </span>
                  {!n.read && <span className="nt-dot" />}
                </button>
              ))}
          </div>
          {prefs && (
            <label className="nt-pref">
              <input type="checkbox" checked={prefs.email} disabled={!prefs.mailer}
                onChange={(e) => { const v = e.target.checked; setPrefs({ ...prefs, email: v }); void syncApi.notifyPrefs(v).then(setPrefs).catch(() => {}); }} />
              <span>{t.email}{!prefs.mailer && <small className="muted"> · {t.mailerOff}</small>}</span>
            </label>
          )}
        </div>
      )}
    </div>
  );
}
