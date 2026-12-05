import { useEffect, useState } from 'react';
import { syncApi } from '../../shared/api/client';
import { onSync, onTransfer } from '../../shared/api/events';
import { fmtSize } from '../../shared/format';
import { useT } from '../../shared/i18n';
import type { Incoming, Transfer } from '../../shared/types';

const slash = (p: string) => p.replace(/\\/g, '/').replace(/\/+$/, '');

export const SHARED_DIRS = ['sources', 'tri-thuc'];
export const inShared = (p: string) => SHARED_DIRS.some((d) => p.startsWith(`${d}/`));

export function relTo(root: string, p: string) {
  const r = slash(root);
  const q = slash(p);
  return q.startsWith(`${r}/`) ? q.slice(r.length + 1) : null;
}

export function touches(t: Transfer | null, root: string, id: string, abs: string) {
  if (!t) return false;
  if (t.item) return t.item === id;
  const rel = relTo(root, abs);
  return !!rel && (t.path === rel || t.path.startsWith(`${rel}/`));
}

export function useTransfer(path: string) {
  const [now, setNow] = useState<Transfer | null>(null);
  useEffect(() => {
    setNow(null);
    return onTransfer((t) => {
      if (slash(t.project) !== slash(path)) return;
      setNow(t.kind === 'idle' ? null : t);
    });
  }, [path]);
  return now;
}

export function useIncoming(path: string) {
  const [state, setState] = useState<{ incoming: Incoming[]; tick: number }>({ incoming: [], tick: 0 });
  useEffect(() => {
    let live = true;
    setState({ incoming: [], tick: 0 });
    syncApi.status(path).then((s) => { if (live) setState((o) => ({ incoming: s.incoming ?? [], tick: o.tick + 1 })); }).catch(() => {});
    const off = onSync((s) => {
      if (slash(s.project) !== slash(path) || s.phase === 'syncing') return;
      setState((o) => ({ incoming: s.incoming ?? [], tick: o.tick + 1 }));
    });
    return () => { live = false; off(); };
  }, [path]);
  return state;
}

export function waitingFor(incoming: Incoming[], root: string, abs: string) {
  const rel = relTo(root, abs);
  if (!rel) return null;
  return incoming.find((i) => i.path === rel || i.path.startsWith(`${rel}/`) || rel.startsWith(`${i.path}/`)) ?? null;
}

export function TransferLine({ transfer, compact }: { transfer: Transfer; compact?: boolean }) {
  const t = useT().sync;
  const pct = transfer.total ? Math.min(100, Math.round((transfer.done / transfer.total) * 100)) : 0;
  const file = transfer.path.split('/').pop() || transfer.path;
  return (
    <div className={`transfer ${compact ? 'compact' : ''}`} role="status" aria-live="polite">
      <div className="transfer-text">
        <span className="transfer-kind">{t.transferKind[transfer.kind as 'copy' | 'upload' | 'download']}</span>
        <span className="transfer-count">{t.transferCount(transfer.done, transfer.total)}{transfer.bytes > 0 ? ` · ${fmtSize(transfer.bytes)}` : ''}</span>
      </div>
      <div className="share-bar"><i style={{ width: `${pct}%` }} /></div>
      {file && <div className="transfer-file ellipsis" title={transfer.path}>{compact ? file : transfer.path}</div>}
    </div>
  );
}
