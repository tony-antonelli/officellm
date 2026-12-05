import { useEffect, useState } from 'react';
import { createPortal } from 'react-dom';
import { useT } from '../../shared/i18n';
import type { Manifest } from '../../shared/types';
import { IClose, IFile, IFolder, ITruth } from '../../shared/ui/Icons';

const key = (id: string) => `officellm.unshared.${id}`;

export default function UnsharedNotice({ m, onOpen }: { m: Manifest; onOpen: () => void }) {
  const t = useT().library;
  const items = m.truth.filter((x) => x.inactive);
  const stamp = items.map((x) => x.id).sort().join(',');
  const [seen, setSeen] = useState(() => localStorage.getItem(key(m.id)) ?? '');
  useEffect(() => { setSeen(localStorage.getItem(key(m.id)) ?? ''); }, [m.id]);
  const remembered = new Set(seen.split(',').filter(Boolean));
  if (!items.length || items.every((x) => remembered.has(x.id))) return null;
  const close = (open: boolean) => {
    localStorage.setItem(key(m.id), stamp);
    setSeen(stamp);
    if (open) onOpen();
  };
  return createPortal(
    <div className="modal-back" onMouseDown={(e) => { if (e.target === e.currentTarget) close(false); }}>
      <div className="modal unshared-modal" role="dialog" aria-modal="true" aria-label={t.unsharedTitle(items.length)} onKeyDown={(e) => { if (e.key === 'Escape') close(false); }}>
        <div className="modal-head">
          <div className="modal-title"><ITruth size={16} /> {t.unsharedTitle(items.length)}</div>
          <div className="modal-sub">{t.unsharedSub}</div>
          <button className="icon-btn modal-x" onClick={() => close(false)} title={t.unsharedLater}><IClose /></button>
        </div>
        <ul className="unshared-list">
          {items.map((x) => (
            <li key={x.id}>
              <span className="unshared-ic">{x.kind === 'file' ? <IFile size={14} /> : <IFolder size={14} />}</span>
              <span className="unshared-main">
                <span className="unshared-name">{x.label || t.unshared}</span>
                {x.description && <span className="unshared-desc">{x.description}</span>}
              </span>
            </li>
          ))}
        </ul>
        <div className="modal-foot">
          <button className="btn ghost" onClick={() => close(false)}>{t.unsharedLater}</button>
          <button className="btn primary" autoFocus onClick={() => close(true)}>{t.unsharedOpen}</button>
        </div>
      </div>
    </div>,
    document.body,
  );
}
