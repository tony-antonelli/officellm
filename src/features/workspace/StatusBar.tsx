import { useEffect, useState } from 'react';
import { buildApi } from '../../shared/api/client';
import { fmtSize, timeAgo } from '../../shared/format';
import { useT } from '../../shared/i18n';
import type { BuildState, SyncStatus } from '../../shared/types';
import { ICheck, ICloud, IClose, IDoc, IInfo, IRefresh, ISlides } from '../../shared/ui/Icons';
import { useTransfer } from '../sync/Transfer';

const TICK = 30_000;

const seconds = (ms: number) => (ms < 1000 ? `${ms} ms` : `${(ms / 1000).toFixed(1)} s`);

export default function StatusBar({ path, kind, build, sync, slot }: {
  path: string; kind: string; build: BuildState | null; sync: SyncStatus | null; slot?: (el: HTMLElement | null) => void;
}) {
  const t = useT();
  const s = t.statusbar;
  const transfer = useTransfer(path);
  const [, setNow] = useState(0);
  useEffect(() => {
    const h = window.setInterval(() => setNow((n) => n + 1), TICK);
    return () => window.clearInterval(h);
  }, []);

  const status = build?.status ?? 'idle';
  const errors = build?.errors.length ?? 0;
  const built = build?.finishedAt ? build.finishedAt : 0;
  const pct = transfer?.total ? Math.min(100, Math.round((transfer.done / transfer.total) * 100)) : null;
  const phase = sync?.phase ?? 'off';
  const synced = phase !== 'off' && phase !== 'signed_out';
  const syncTone = phase === 'error' || phase === 'conflict' ? 'err' : phase === 'offline' || phase === 'read_only' ? 'warn' : '';

  return (
    <footer className="statusbar" aria-label={s.label}>
      <span className="sb-item" title={s.kindTip}>
        {kind === 'slides' ? <ISlides size={12} /> : <IDoc size={12} />}
        {kind === 'reels' ? 'Reels' : kind === 'slides' ? 'Slides' : 'Docs'}
      </span>

      <button
        type="button"
        className={`sb-item sb-btn ${status === 'error' ? 'err' : ''}`}
        title={status === 'error' && build?.errors.length ? build.errors.slice(0, 5).join('\n') : s.buildNow}
        disabled={status === 'building'}
        onClick={() => void buildApi.now(path).catch(() => {})}
      >
        {status === 'building' ? <span className="spinner xs" /> : status === 'error' ? <IClose size={11} /> : status === 'ok' ? <ICheck size={12} /> : <IRefresh size={11} />}
        {status === 'building' ? s.building : status === 'error' ? s.failed(errors) : status === 'ok' ? s.built : s.notBuilt}
        {status === 'ok' && built > 0 ? <span className="sb-dim" title={`${new Date(built).toLocaleString(t.locale)}${build?.durationMs ? ` · ${seconds(build.durationMs)}` : ''}`}>{timeAgo(built)}</span> : null}
      </button>

      <span className="sb-fill" />
      <span className="sb-slot" ref={slot} />

      {synced && !transfer && (
        <span className={`sb-item ${syncTone}`} title={sync?.message || t.sync.phase[phase]}>
          {phase === 'syncing' && !transfer ? <span className="spinner xs" /> : syncTone ? <IInfo size={12} /> : <ICloud size={12} />}
          {t.sync.phase[phase]}
          {sync?.lastSync ? <span className="sb-dim" title={new Date(sync.lastSync).toLocaleString(t.locale)}>· {timeAgo(sync.lastSync)}</span> : null}
        </span>
      )}

      {transfer && (
        <span className="sb-item sb-transfer" title={transfer.path}>
          <span>{t.sync.transferKind[transfer.kind as 'copy' | 'upload' | 'download']}</span>
          <span className={`sb-bar ${pct === null ? 'busy' : ''}`}><i style={pct === null ? undefined : { width: `${pct}%` }} /></span>
          <span className="sb-dim">
            {transfer.total ? t.sync.transferCount(transfer.done, transfer.total) : ''}
            {transfer.bytes > 0 ? ` · ${fmtSize(transfer.bytes)}` : ''}
          </span>
        </span>
      )}
    </footer>
  );
}
