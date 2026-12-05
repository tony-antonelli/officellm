import { useEffect, useRef, useState } from 'react';
import { onFetch } from '../../shared/api/events';
import { useT } from '../../shared/i18n';
import type { FetchProgress, FetchStage } from '../../shared/types';
import { ICheck } from '../../shared/ui/Icons';

const STEPS: FetchStage[] = ['invite', 'project', 'prepare', 'done'];
const R = 9;
const C = 2 * Math.PI * R;

export const percentOf = (p: FetchProgress | null) => {
  if (!p) return null;
  if (p.stage === 'prepare' || p.stage === 'done') return 100;
  return null;
};

export function useFetchProgress(key: string) {
  const [progress, setProgress] = useState<FetchProgress | null>(null);
  const current = useRef(key);
  current.current = key;
  useEffect(() => onFetch((p) => { if (current.current && p.key === current.current) setProgress(p); }), []);
  return progress;
}

export function ProgressRing({ pct, size = 22 }: { pct: number | null; size?: number }) {
  const shown = pct ?? 0;
  return (
    <svg className={`ring ${pct === null ? 'waiting' : ''}`} width={size} height={size} viewBox="0 0 24 24" aria-hidden>
      <circle className="ring-track" cx="12" cy="12" r={R} />
      <circle
        className="ring-fill"
        cx="12"
        cy="12"
        r={R}
        strokeDasharray={C}
        strokeDashoffset={pct === null ? C * 0.75 : C * (1 - shown / 100)}
      />
    </svg>
  );
}

export function JoinScreen({ progress, error, onBack }: { progress: FetchProgress | null; error: string; onBack: () => void }) {
  const t = useT();
  const s = t.sync;
  const at = progress ? STEPS.indexOf(progress.stage) : 0;
  return (
    <div className="join-screen" role="dialog" aria-modal="true" aria-live="polite">
      <div className="join-card">
        <h1 className="join-title">{error ? s.joinFailed : s.joinTitle}</h1>
        <p className="join-sub">{error || s.joinSub}</p>
        <ol className="join-steps">
          {STEPS.map((step, i) => {
            const state = i < at ? 'done' : i === at ? (error ? 'failed' : 'active') : 'todo';
            return (
              <li key={step} className={`join-step ${state}`}>
                <span className="join-mark">
                  {state === 'done' && <ICheck size={13} />}
                  {state === 'active' && <span className="spin" />}
                  {state === 'failed' && <span className="join-x">!</span>}
                </span>
                <span className="join-body">
                  <span className="join-label">{s.steps[step]}</span>
                </span>
              </li>
            );
          })}
        </ol>
        {error && <button className="btn" onClick={onBack}>{s.joinBack}</button>}
      </div>
    </div>
  );
}
