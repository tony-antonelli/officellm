import { useEffect, useMemo } from 'react';
import { encode } from 'uqr';
import { t } from '../i18n';
import type { Phase } from '../remote';

const QUIET = 4;

function QrCode({ text }: { text: string }) {
  const { size, path } = useMemo(() => {
    const q = encode(text, { ecc: 'M', border: 0 });
    let d = '';
    q.data.forEach((row, y) => row.forEach((on, x) => { if (on) d += `M${x + QUIET} ${y + QUIET}h1v1h-1z`; }));
    return { size: q.size + QUIET * 2, path: d };
  }, [text]);
  return (
    <svg viewBox={`0 0 ${size} ${size}`} role="img" aria-label={t.remoteScan} shapeRendering="crispEdges" className="w-56 rounded-lg border border-line">
      <rect width={size} height={size} fill="#fff" /><path d={path} fill="#000" />
    </svg>
  );
}

const quiet = 'rounded-lg border border-line bg-white px-3 py-1.5 text-sm font-medium hover:bg-sunken';

export function RemoteDialog({ phase, url, onRenew, onStart, onClose }: {
  phase: Phase; url: string; onRenew: () => void; onStart: () => void; onClose: () => void;
}) {
  useEffect(() => {
    const esc = (e: KeyboardEvent) => { if (e.key === 'Escape') onClose(); };
    window.addEventListener('keydown', esc);
    return () => window.removeEventListener('keydown', esc);
  }, [onClose]);
  return (
    <div className="fixed inset-0 z-40 grid place-items-center bg-black/40 p-4" onMouseDown={(e) => { if (e.target === e.currentTarget) onClose(); }}>
      <div role="dialog" aria-modal="true" aria-label={t.remote} className="w-full max-w-sm rounded-2xl bg-white p-5 shadow-xl">
        <h2 className="text-base font-semibold">{t.remote}</h2>
        <div aria-live="polite" className="my-4 grid min-h-40 place-items-center content-center gap-3 text-center text-sm text-ink-2">
          {phase === 'on' ? (
            <>
              <p className="flex items-center gap-2 font-medium text-ink"><i className="h-2 w-2 rounded-full bg-green-500" />{t.remoteOn}</p>
              <button onClick={onRenew} className={quiet}>{t.remoteRenew}</button>
            </>
          ) : phase === 'error' ? (
            <><p>{t.remoteError}</p><button onClick={onRenew} className={quiet}>{t.remoteRetry}</button></>
          ) : !url ? <p>{t.remoteOpening}</p>
            : <><QrCode text={url} /><p>{phase === 'lost' ? t.remoteLost : t.remoteScan}</p></>}
        </div>
        <div className="flex justify-end gap-2">
          <button onClick={onClose} className={quiet}>{t.remoteClose}</button>
          <button autoFocus onClick={onStart} className="rounded-lg bg-accent px-4 py-1.5 text-sm font-semibold text-white hover:bg-accent-hover">▶ {t.present}</button>
        </div>
      </div>
    </div>
  );
}
