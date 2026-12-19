import { useEffect, useMemo } from 'react';
import { createPortal } from 'react-dom';
import { encode } from 'uqr';
import { useT } from '../../shared/i18n';
import { IPlay } from '../../shared/ui/Icons';
import type { RemotePhase } from './remote';

const QUIET = 4;

export function QrCode({ text, label }: { text: string; label: string }) {
  const { size, path } = useMemo(() => {
    const q = encode(text, { ecc: 'M', border: 0 });
    let d = '';
    q.data.forEach((row, y) => row.forEach((on, x) => { if (on) d += `M${x + QUIET} ${y + QUIET}h1v1h-1z`; }));
    return { size: q.size + QUIET * 2, path: d };
  }, [text]);
  return (
    <svg className="remote-qr" viewBox={`0 0 ${size} ${size}`} role="img" aria-label={label} shapeRendering="crispEdges">
      <rect width={size} height={size} fill="#fff" /><path d={path} fill="#000" />
    </svg>
  );
}

export default function RemoteCard({ phase, url, onRenew, onStart, onClose }: {
  phase: RemotePhase; url: string; onRenew: () => void; onStart: () => void; onClose: () => void;
}) {
  const t = useT().slides;
  useEffect(() => {
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); onClose(); } };
    window.addEventListener('keydown', key, true);
    return () => window.removeEventListener('keydown', key, true);
  }, [onClose]);
  return createPortal(
    <div className="modal-back" onMouseDown={(e) => { if (e.target === e.currentTarget) onClose(); }}>
      <div className="modal remote-modal" role="dialog" aria-modal="true" aria-label={t.present}>
        <div className="modal-title">{t.present}</div>
        <div className="remote-body" aria-live="polite">
          {phase === 'on' ? (
            <>
              <p className="remote-ok"><i />{t.remoteOn}</p>
              <button className="btn sm" onClick={onRenew}>{t.remoteRenew}</button>
            </>
          ) : phase === 'signin' ? <p>{t.remoteSignIn}</p>
            : phase === 'error' ? <><p>{t.remoteError}</p><button className="btn sm" onClick={onRenew}>{t.remoteRetry}</button></>
            : !url ? <p className="remote-ok"><span className="spinner sm" />{t.remoteOpening}</p>
            : <><QrCode text={url} label={t.remoteScan} /><p>{phase === 'lost' ? t.remoteLost : t.remoteScan}</p></>}
        </div>
        <div className="modal-foot">
          <button className="btn ghost" onClick={onClose}>{t.remoteClose}</button>
          <button className="btn primary" autoFocus onClick={onStart}><IPlay size={13} /> {phase === 'on' ? t.remoteStart : t.remoteSkip}</button>
        </div>
      </div>
    </div>,
    document.body,
  );
}
