import { useEffect, useRef, useState } from 'react';
import { syncApi } from '../../shared/api/client';
import { useAccount } from '../../shared/account';
import { signalApp } from '../../shared/appActions';
import { localProject } from '../../shared/commentLink';
import { timeAgo } from '../../shared/format';
import { useT } from '../../shared/i18n';
import { tint } from '../../shared/people';
import type { Notice, Notices, NotifyPrefs } from '../../shared/types';
import './notifications.css';

const POLL = 12_000;
const TOAST_MS = 6_000;
const MAX_TOASTS = 3;
const SEEN_MAX = 500;

function Toast({ n, titleText, dismissLabel, onOpen, onDismiss }: {
  n: Notice; titleText: string; dismissLabel: string; onOpen: () => void; onDismiss: (id: string) => void;
}) {
  const dismissRef = useRef(onDismiss);
  dismissRef.current = onDismiss;
  useEffect(() => {
    const timer = window.setTimeout(() => dismissRef.current(n.id), TOAST_MS);
    return () => clearTimeout(timer);
  }, [n.id]);

  return (
    <div className="nt-toast" role="status">
      <button className="nt-toast-main" onClick={onOpen}>
        <span className="nt-face" style={{ background: tint(n.actor?.id ?? n.id) }}>{(n.actor?.name[0] || '?').toUpperCase()}</span>
        <span className="nt-main">
          <span className="nt-title">{titleText}</span>
          <span className="nt-excerpt">{n.excerpt}</span>
          <span className="nt-meta ellipsis">{n.projectName}{n.path ? ` · ${n.path.split('/').pop()}` : ''} · {timeAgo(n.createdAt)}</span>
        </span>
      </button>
      <button className="nt-toast-x" aria-label={dismissLabel} title={dismissLabel} onClick={() => onDismiss(n.id)}>×</button>
    </div>
  );
}

export default function NotificationBell() {
  const dict = useT();
  const t = dict.notify;
  const { account } = useAccount();
  const [data, setData] = useState<Notices | null>(null);
  const [prefs, setPrefs] = useState<NotifyPrefs | null>(null);
  const [open, setOpen] = useState(false);
  const [hint, setHint] = useState('');
  const [toasts, setToasts] = useState<Notice[]>([]);
  const box = useRef<HTMLDivElement>(null);
  const inFlight = useRef(false);
  const session = useRef(0);
  const primed = useRef(false);
  const seen = useRef(new Set<string>());

  const load = () => {
    if (inFlight.current) return;
    const sid = session.current;
    inFlight.current = true;
    syncApi.notifications().then((next) => {
      if (sid !== session.current) return;
      setData(next);
      const ids = seen.current;
      if (!primed.current) {
        primed.current = true;
        for (const n of next.items) ids.add(n.id);
        return;
      }
      const fresh = next.items.filter((n) => !n.read && !ids.has(n.id));
      for (const n of next.items) ids.add(n.id);
      if (ids.size > SEEN_MAX) {
        const keep = new Set(next.items.map((n) => n.id));
        for (const id of ids) {
          if (ids.size <= SEEN_MAX) break;
          if (!keep.has(id)) ids.delete(id);
        }
      }
      if (fresh.length) {
        setToasts((list) => {
          const known = new Set(list.map((x) => x.id));
          const add = fresh.filter((n) => !known.has(n.id));
          return add.length ? [...list, ...add].slice(-MAX_TOASTS) : list;
        });
      }
    }).catch(() => {}).finally(() => { if (sid === session.current) inFlight.current = false; });
  };
  useEffect(() => {
    session.current += 1;
    inFlight.current = false;
    primed.current = false;
    seen.current = new Set();
    setToasts([]);
    if (!account) { setData(null); return; }
    void load();
    const tick = () => { if (document.visibilityState === 'visible') void load(); };
    const id = setInterval(tick, POLL);
    const focus = () => void load();
    window.addEventListener('focus', focus);
    document.addEventListener('visibilitychange', tick);
    return () => {
      clearInterval(id);
      window.removeEventListener('focus', focus);
      document.removeEventListener('visibilitychange', tick);
      inFlight.current = false;
    };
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

  const removeToast = (id: string) => setToasts((list) => list.filter((x) => x.id !== id));

  return (
    <>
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
    <div className="nt-toasts">
      {toasts.map((n) => (
        <Toast key={n.id} n={n} titleText={title(n)} dismissLabel={t.dismiss}
          onOpen={() => { removeToast(n.id); void go(n); }} onDismiss={removeToast} />
      ))}
    </div>
    </>
  );
}
