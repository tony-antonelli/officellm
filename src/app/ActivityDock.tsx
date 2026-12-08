import { useEffect, useRef, useState } from 'react';
import { onFetch, onSync, onTransfer } from '../shared/api/events';
import { fmtSize } from '../shared/format';
import { useT } from '../shared/i18n';
import type { Transfer } from '../shared/types';
import { ICheck, IChevron, IClose } from '../shared/ui/Icons';

type Job = {
  id: string;
  name: string;
  transfer: Transfer | null;
  joining: boolean;
  waiting: boolean;
  preparing: boolean;
  state: 'run' | 'done' | 'err';
  note: string;
};

const slash = (p: string) => p.replace(/\\/g, '/').replace(/\/+$/, '');
const base = (p: string) => slash(p).split('/').pop() || p;
const LINGER = 2500;

export default function ActivityDock() {
  const t = useT();
  const d = t.dock;
  const [jobs, setJobs] = useState<Record<string, Job>>({});
  const [open, setOpen] = useState(true);
  const timers = useRef(new Map<string, number>());

  useEffect(() => {
    const keep = (id: string) => { window.clearTimeout(timers.current.get(id)); timers.current.delete(id); };
    const drop = (id: string, after: number) => {
      keep(id);
      timers.current.set(id, window.setTimeout(() => {
        timers.current.delete(id);
        setJobs((all) => { const next = { ...all }; delete next[id]; return next; });
      }, after));
    };
    const patch = (id: string, f: (j: Job) => Job | null) => setJobs((all) => {
      const cur = all[id] ?? { id, name: base(id), transfer: null, joining: false, waiting: false, preparing: false, state: 'run', note: '' };
      const next = f(cur);
      const out = { ...all };
      if (next) out[id] = next; else delete out[id];
      return out;
    });

    const offT = onTransfer((tr) => {
      const id = slash(tr.project);
      if (tr.kind === 'idle') {
        patch(id, (j) => (j.joining || j.waiting ? { ...j, transfer: null } : (j.transfer ? { ...j, transfer: null, state: 'done' } : null)));
        return;
      }
      keep(id);
      patch(id, (j) => ({ ...j, transfer: tr, state: 'run' }));
    });

    const offS = onSync((s) => {
      const id = slash(s.project);
      if (s.phase === 'syncing') return;
      const waiting = s.joining && (s.incoming?.length ?? 0) > 0;
      if (s.phase === 'error' || s.phase === 'offline') {
        patch(id, (j) => (j.transfer || j.joining || s.joining ? { ...j, transfer: null, joining: s.joining, waiting, state: 'err', note: s.message } : null));
        drop(id, LINGER * 4);
        return;
      }
      if (s.joining) {
        keep(id);
        patch(id, (j) => ({ ...j, joining: true, waiting, state: 'run', note: '' }));
        return;
      }
      patch(id, (j) => (j.joining || j.transfer || j.state === 'done' ? { ...j, joining: false, waiting: false, transfer: null, state: 'done', note: '' } : null));
      drop(id, LINGER);
    });

    const offF = onFetch((p) => {
      const id = `fetch:${p.key}`;
      if (p.stage === 'done') { patch(id, () => null); return; }
      keep(id);
      patch(id, (j) => ({ ...j, name: p.name || j.name || '', preparing: true, state: 'run' }));
    });

    const all = timers.current;
    return () => { offT(); offS(); offF(); all.forEach((x) => window.clearTimeout(x)); all.clear(); };
  }, []);

  const list = Object.values(jobs).filter((j) => j.joining || j.waiting || j.preparing || j.state === 'err');
  if (!list.length) return null;
  const running = list.filter((j) => j.state === 'run').length;

  const label = (j: Job) => {
    if (j.state === 'err') return d.failed;
    if (j.state === 'done') return d.done;
    if (j.preparing) return d.preparing;
    if (j.transfer) return t.sync.transferKind[j.transfer.kind as 'copy' | 'upload' | 'download'];
    if (j.waiting) return d.waiting;
    if (j.joining) return d.joining;
    return d.checking;
  };

  return (
    <aside className={`activity-dock ${open ? '' : 'closed'}`} aria-live="polite">
      <button className="activity-head" onClick={() => setOpen((x) => !x)} aria-expanded={open} title={open ? d.collapse : d.expand}>
        {running > 0 ? <span className="spinner sm" /> : <ICheck size={13} />}
        <span className="activity-title">{d.title(list.length)}</span>
        <IChevron size={12} className={`activity-chev ${open ? 'on' : ''}`} />
      </button>
      {open && (
        <ul className="activity-list">
          {list.map((j) => {
            const tr = j.transfer;
            const pct = tr && tr.total ? Math.min(100, Math.round((tr.done / tr.total) * 100)) : null;
            const file = tr?.path ? tr.path.split('/').pop() : '';
            return (
              <li key={j.id} className={`activity-job ${j.state}`}>
                <div className="activity-row">
                  <span className="activity-name ellipsis" title={j.id.startsWith('fetch:') ? j.name : j.id}>{j.name || '…'}</span>
                  <span className="activity-what">{label(j)}</span>
                  {j.state !== 'run' && (
                    <button className="icon-btn sm" title={t.plugins.close} onClick={() => setJobs((all) => { const n = { ...all }; delete n[j.id]; return n; })}>
                      <IClose size={10} />
                    </button>
                  )}
                </div>
                {j.state === 'run' && (
                  <div className={`activity-bar ${pct === null ? 'busy' : ''}`}><i style={pct === null ? undefined : { width: `${pct}%` }} /></div>
                )}
                {tr && (
                  <div className="activity-meta">
                    <span>{t.sync.transferCount(tr.done, tr.total)}{tr.bytes > 0 ? ` · ${fmtSize(tr.bytes)}` : ''}</span>
                    {file && <span className="ellipsis" title={tr.path}>{file}</span>}
                  </div>
                )}
                {j.state === 'err' && j.note && <div className="activity-meta err">{j.note}</div>}
                {j.joining && j.state === 'run' && <div className="activity-meta">{d.viewOnlyShort}</div>}
              </li>
            );
          })}
        </ul>
      )}
    </aside>
  );
}
