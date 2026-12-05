import { useEffect, useRef, useState } from 'react';
import { openUrl } from '@tauri-apps/plugin-opener';
import { appUpdateApi, uiApi } from '../shared/api/client';
import { onAppUpdate, onAppUpdateProgress, onUiUpdate } from '../shared/api/events';
import { useT } from '../shared/i18n';
import type { AppDownload, AppRelease, UiNotice } from '../shared/types';
import { IClose, IDownload, IRefresh } from '../shared/ui/Icons';

const APPLIED = 'officellm.ui.applied';
const POLL = 60_000;
const UI_SNOOZE = 30 * 60_000;
const APP_SNOOZE = 4 * 60 * 60_000;
const FEED_EVERY = 3 * 60 * 60_000;

export default function UpdateToast() {
  const t = useT();
  const u = t.updates;
  const [notice, setNotice] = useState<UiNotice | null>(null);
  const [applied, setApplied] = useState(() => sessionStorage.getItem(APPLIED) === '1');
  const [busy, setBusy] = useState(false);
  const [release, setRelease] = useState<AppRelease | null>(null);
  const [installing, setInstalling] = useState<number | null | false>(false);
  const [appError, setAppError] = useState(false);
  const [uiQuiet, setUiQuiet] = useState(0);
  const [appQuiet, setAppQuiet] = useState(0);
  const [now, setNow] = useState(() => Date.now());
  const [download, setDownload] = useState<AppDownload | null>(null);
  const fed = useRef(0);

  useEffect(() => {
    const look = () => {
      setNow(Date.now());
      if (Date.now() - fed.current > FEED_EVERY) {
        fed.current = Date.now();
        appUpdateApi.download().then(setDownload).catch(() => { fed.current = 0; });
      }
      appUpdateApi.info().then((i) => { if (i.available) setRelease(i.available); }).catch(() => {});
      uiApi.info().then((i) => {
        const s = i.staged;
        if (!s || s.id === (i.bundle?.id ?? 'builtin')) { setNotice(null); return; }
        setNotice((n) => n ?? { version: s.version || null, message: '', force: false });
      }).catch(() => {});
    };
    look();
    const h = setInterval(look, POLL);
    return () => clearInterval(h);
  }, []);

  useEffect(() => {
    const offA = onAppUpdate((r) => { setRelease(r); setAppError(false); setAppQuiet(0); });
    const offP = onAppUpdateProgress((p) => setInstalling(p.total ? Math.min(100, Math.round((p.done / p.total) * 100)) : null));
    return () => { offA(); offP(); };
  }, []);

  useEffect(() => onUiUpdate((n) => {
    if (n.force) { sessionStorage.setItem(APPLIED, '1'); setNotice(null); setApplied(true); } else { setNotice(n); setUiQuiet(0); }
  }), []);
  useEffect(() => {
    if (!applied) return;
    sessionStorage.removeItem(APPLIED);
    const h = setTimeout(() => setApplied(false), 5000);
    return () => clearTimeout(h);
  }, [applied]);

  const reload = async () => {
    setBusy(true);
    sessionStorage.setItem(APPLIED, '1');
    const ok = await uiApi.apply().catch(() => false);
    if (!ok) { sessionStorage.removeItem(APPLIED); setBusy(false); setUiQuiet(Date.now() + UI_SNOOZE); }
  };

  const install = async () => {
    setInstalling(null); setAppError(false);
    try { await appUpdateApi.install(); } catch { setInstalling(false); setAppError(true); }
  };

  if (release && (installing !== false || now >= appQuiet)) {
    const running = installing !== false;
    return (
      <div className="ui-toast" role="status">
        <span className="ui-toast-ic">{running ? <span className="spinner sm" /> : <IRefresh size={15} />}</span>
        <span className="ui-toast-main">
          <strong>{u.appReady(release.version)}</strong>
          <em title={release.notes || undefined}>{appError ? u.appFailed : running ? u.appInstalling(installing as number | null) : release.notes || u.appNotes}</em>
        </span>
        <button className="btn primary sm" disabled={running} onClick={() => void install()}>{u.appInstall}</button>
        {!running && <button className="ui-toast-x" aria-label={u.later} title={u.later} onClick={() => { setAppQuiet(Date.now() + APP_SNOOZE); setNow(Date.now()); }}><IClose size={13} /></button>}
      </div>
    );
  }

  if (!release && download && now >= appQuiet) {
    return (
      <div className="ui-toast" role="status">
        <span className="ui-toast-ic"><IDownload size={15} /></span>
        <span className="ui-toast-main">
          <strong>{u.downloadReady(download.version)}</strong>
          <em title={download.notes || undefined}>{download.notes || u.downloadNotes}</em>
        </span>
        <button className="btn primary sm" onClick={() => void openUrl(download.url)}>{u.download}</button>
        <button className="ui-toast-x" aria-label={u.later} title={u.later} onClick={() => { setAppQuiet(Date.now() + APP_SNOOZE); setNow(Date.now()); }}><IClose size={13} /></button>
      </div>
    );
  }

  if (notice && now >= uiQuiet) {
    const title = notice.version ? u.readyVersion(notice.version) : u.readyBuiltin;
    return (
      <div className="ui-toast" role="status">
        <span className="ui-toast-ic"><IRefresh size={15} /></span>
        <span className="ui-toast-main">
          <strong>{title}</strong>
          {notice.message && <em>{notice.message}</em>}
        </span>
        <button className="btn primary sm" disabled={busy} onClick={() => void reload()}>{u.reload}</button>
        <button className="ui-toast-x" aria-label={u.later} title={u.later} onClick={() => { setUiQuiet(Date.now() + UI_SNOOZE); setNow(Date.now()); }}><IClose size={13} /></button>
      </div>
    );
  }
  if (applied) {
    return (
      <div className="ui-toast" role="status">
        <span className="ui-toast-ic ok"><IRefresh size={15} /></span>
        <span className="ui-toast-main"><strong>{u.applied}</strong></span>
        <button className="ui-toast-x" aria-label={t.common.close} onClick={() => setApplied(false)}><IClose size={13} /></button>
      </div>
    );
  }
  return null;
}
