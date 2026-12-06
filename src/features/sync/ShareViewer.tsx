import { openUrl } from '@tauri-apps/plugin-opener';
import { useEffect, useState } from 'react';
import { syncApi } from '../../shared/api/client';
import { localProject } from '../../shared/commentLink';
import { useT } from '../../shared/i18n';
import { IClose, IOutward } from '../../shared/ui/Icons';

type View = { name: string; pdf: string | null; html: string | null };

const WEB = 'https://officellm.vn/s/';

export default function ShareViewer({ token, onOpen, onClose }: { token: string; onOpen: (path: string) => void; onClose: () => void }) {
  const s = useT().sync;
  const [view, setView] = useState<View | null>(null);
  const [error, setError] = useState('');

  useEffect(() => {
    let live = true;
    let url = '';
    (async () => {
      const access = await syncApi.shareAccess(token).catch(() => null);
      if (access?.projectId && access.role) {
        const path = await localProject(access.projectId).catch(() => null);
        if (path && live) { onOpen(path); onClose(); return; }
      }
      const bytes = await syncApi.shareFile(token);
      if (!live) return;
      const head = new TextDecoder().decode(new Uint8Array(bytes).slice(0, 5));
      const name = access?.name ?? '';
      if (head === '%PDF-') {
        url = URL.createObjectURL(new Blob([bytes], { type: 'application/pdf' }));
        setView({ name, pdf: url, html: null });
      } else {
        setView({ name, pdf: null, html: new TextDecoder().decode(bytes) });
      }
    })().catch((e) => { if (live) setError(/not.?found|404/i.test(String(e)) ? s.shareNoBuild : String(e)); });
    return () => { live = false; if (url) URL.revokeObjectURL(url); };
  }, [token]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape') onClose(); };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [onClose]);

  return (
    <div className="share-viewer" role="dialog" aria-modal="true">
      <div className="share-viewer-head">
        <span className="title ellipsis">{view?.name || 'OfficeLLM'}</span>
        <span className="share-viewer-tag">{s.shareReadOnly}</span>
        <button className="btn sm" onClick={() => void openUrl(WEB + encodeURIComponent(token))}><IOutward size={12} /> {s.shareOpenWeb}</button>
        <button className="icon-btn sm" onClick={onClose} aria-label="Close"><IClose size={14} /></button>
      </div>
      <div className="share-viewer-body">
        {error ? <p className="muted">{error}</p>
          : !view ? <p className="muted">{s.shareLoading}</p>
          : view.pdf ? <iframe title={view.name} src={view.pdf} />
          : <iframe title={view.name} sandbox="allow-scripts" srcDoc={view.html ?? ''} />}
      </div>
    </div>
  );
}
