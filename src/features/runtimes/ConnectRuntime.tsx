import { useEffect, useState } from 'react';
import { chatApi } from '../../shared/api/client';
import { onRuntimeProgress } from '../../shared/api/events';
import { useT } from '../../shared/i18n';
import type { RuntimeProgress, RuntimeStatus } from '../../shared/types';
import { ICheck } from '../../shared/ui/Icons';

export const CONNECTABLE = new Set(['claude', 'codex', 'copilot']);

type Phase = { kind: 'idle' } | { kind: 'install'; p: RuntimeProgress | null } | { kind: 'login' };

export function useSignedIn(llms: { id: string; available: boolean }[]): Record<string, boolean> {
  const [signed, setSigned] = useState<Record<string, boolean>>({});
  const ids = llms.filter((l) => l.available && CONNECTABLE.has(l.id)).map((l) => l.id);
  useEffect(() => {
    let alive = true;
    for (const id of ids) {
      chatApi.runtimeStatus(id).then((s) => { if (alive) setSigned((x) => ({ ...x, [id]: !!s.loggedIn })); }).catch(() => {});
    }
    return () => { alive = false; };
  }, [llms]);
  return signed;
}

export default function ConnectRuntime({ id, installed, primary, showDone, onDone, onError }: {
  id: string; installed: boolean; primary?: boolean; showDone?: boolean; onDone: () => void; onError?: (e: string) => void;
}) {
  const o = useT().onboarding;
  const [status, setStatus] = useState<RuntimeStatus | null>(null);
  const [phase, setPhase] = useState<Phase>({ kind: 'idle' });
  const [error, setError] = useState('');

  useEffect(() => {
    let alive = true;
    if (installed) chatApi.runtimeStatus(id).then((s) => { if (alive) setStatus(s); }).catch(() => {});
    else setStatus(null);
    return () => { alive = false; };
  }, [id, installed]);
  useEffect(() => onRuntimeProgress((p) => { if (p.id === id) setPhase((ph) => (ph.kind === 'install' ? { kind: 'install', p } : ph)); }), []);

  const fail = (e: unknown) => { const m = String(e); setError(m); onError?.(m); setPhase({ kind: 'idle' }); };

  const connect = async () => {
    setError('');
    try {
      let s = status;
      if (!s?.path) s = await chatApi.runtimeStatus(id).catch(() => null);
      if (!s?.path) {
        setPhase({ kind: 'install', p: null });
        s = await chatApi.runtimeInstall(id);
        setStatus(s);
      }
      if (!s?.loggedIn) {
        setPhase({ kind: 'login' });
        s = await chatApi.runtimeLogin(id);
        setStatus(s);
      }
      setPhase({ kind: 'idle' });
      onDone();
    } catch (e) { fail(e); }
  };

  if (installed && status?.loggedIn && phase.kind === 'idle') {
    return showDone ? <span className="st-pill ok"><ICheck size={11} /> {o.connected}</span> : null;
  }
  if (installed && !status) return null;

  const label = phase.kind === 'install'
    ? !phase.p || phase.p.stage === 'resolve' ? o.connectResolve
      : phase.p.stage === 'download' ? o.connectDownload(phase.p.total ? Math.floor((phase.p.done / phase.p.total) * 100) : 0)
        : o.connectExtract
    : phase.kind === 'login' ? o.connectWaiting
      : installed ? o.loginTo(id) : o.connectTo(id);
  const pct = phase.kind === 'install' && phase.p?.stage === 'download' && phase.p.total ? (phase.p.done / phase.p.total) * 100 : null;

  return (
    <span className="rt-connect">
      <button className={`btn sm ${primary ? 'primary' : ''}`} disabled={phase.kind !== 'idle'} onClick={() => void connect()} title={o.connectHint}>
        {phase.kind !== 'idle' && <span className="spinner sm" />} {label}
      </button>
      {pct !== null && <span className="rt-bar"><span style={{ width: `${pct}%` }} /></span>}
      {error && phase.kind === 'idle' && <span className="rt-err" title={error}>{error}</span>}
    </span>
  );
}
