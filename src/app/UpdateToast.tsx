import { useEffect, useState } from 'react';
import { appUpdateApi, uiApi } from '../shared/api/client';
import { onAppUpdate, onAppUpdateProgress, onUiUpdate } from '../shared/api/events';
import { useT } from '../shared/i18n';
import type { AppRelease, UiNotice } from '../shared/types';
import { IClose, IRefresh } from '../shared/ui/Icons';

const APPLIED = 'officellm.ui.applied';

export default function UpdateToast() {
  const t = useT();
  const u = t.updates;
  const [notice, setNotice] = useState<UiNotice | null>(null);
  const [applied, setApplied] = useState(() => sessionStorage.getItem(APPLIED) === '1');
  const [busy, setBusy] = useState(false);
  const [release, setRelease] = useState<AppRelease | null>(null);
  const [installing, setInstalling] = useState<number | null | false>(false);
  const [appError, setAppError] = useState(false);

  useEffect(() => {
    appUpdateApi.info().then((i) => { if (i.available) setRelease(i.available); }).catch(() => {});
    const offA = onAppUpdate((r) => { setRelease(r); setAppError(false); });
    const offP = onAppUpdateProgress((p) => setInstalling(p.total ? Math.min(100, Math.round((p.done / p.total) * 100)) : null));
    return () => { offA(); offP(); };
  }, []);

  useEffect(() => onUiUpdate((n) => {
    if (n.force) { sessionStorage.setItem(APPLIED, '1'); setNotice(null); setApplied(true); } else setNotice(n);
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
    if (!ok) { sessionStorage.removeItem(APPLIED); setBusy(false); setNotice(null); }
  };

  const install = async () => {
    setInstalling(null); setAppError(false);
    try { await appUpdateApi.install(); } catch { setInstalling(false); setAppError(true); }
  };

  if (release) {
    const running = installing !== false;
    return (
      <div className="ui-toast" role="status">
        <span className="ui-toast-ic">{running ? <span className="spinner sm" /> : <IRefresh size={15} />}</span>
        <span className="ui-toast-main">
          <strong>{u.appReady(release.version)}</strong>
          <em title={release.notes || undefined}>{appError ? u.appFailed : running ? u.appInstalling(installing as number | null) : release.notes || u.appNotes}</em>
        </span>
        <button className="btn primary sm" disabled={running} onClick={() => void install()}>{u.appInstall}</button>
        {!running && <button className="ui-toast-x" aria-label={u.later} title={u.later} onClick={() => setRelease(null)}><IClose size={13} /></button>}
      </div>
    );
  }

  if (notice) {
    const title = notice.version ? u.readyVersion(notice.version) : u.readyBuiltin;
    return (
      <div className="ui-toast" role="status">
        <span className="ui-toast-ic"><IRefresh size={15} /></span>
        <span className="ui-toast-main">
          <strong>{title}</strong>
          {notice.message && <em>{notice.message}</em>}
        </span>
        <button className="btn primary sm" disabled={busy} onClick={() => void reload()}>{u.reload}</button>
        <button className="ui-toast-x" aria-label={u.later} title={u.later} onClick={() => setNotice(null)}><IClose size={13} /></button>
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
