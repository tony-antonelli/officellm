import { useState } from 'react';
import { createPortal } from 'react-dom';
import { useT } from '../../shared/i18n';
import { IClose, IPlay } from '../../shared/ui/Icons';

const KEY = 'officellm.reels.voiceNotice';

export default function VoiceNotice({ onInstall }: { onInstall: () => void }) {
  const r = useT().reels;
  const [hidden, setHidden] = useState(() => localStorage.getItem(KEY) === '1');
  if (hidden) return null;
  const close = (install: boolean) => {
    localStorage.setItem(KEY, '1');
    setHidden(true);
    if (install) onInstall();
  };
  return createPortal(
    <div className="modal-back" onMouseDown={(e) => { if (e.target === e.currentTarget) close(false); }}>
      <div className="modal" role="dialog" aria-modal="true" aria-label={r.noticeTitle} onKeyDown={(e) => { if (e.key === 'Escape') close(false); }}>
        <div className="modal-head">
          <div className="modal-title"><IPlay size={16} /> {r.noticeTitle}</div>
          <div className="modal-sub">{r.noticeSub}</div>
          <button className="icon-btn modal-x" onClick={() => close(false)} title={r.noticeLater}><IClose /></button>
        </div>
        <ul className="reels-notice">
          <li><b>{r.noticeOnline}</b> {r.noticeOnlineText}</li>
          <li><b>{r.noticeOffline}</b> {r.noticeOfflineText}</li>
        </ul>
        <div className="modal-foot">
          <button className="btn ghost" onClick={() => close(false)}>{r.noticeLater}</button>
          <button className="btn primary" autoFocus onClick={() => close(true)}>{r.noticeInstall}</button>
        </div>
      </div>
    </div>,
    document.body,
  );
}
