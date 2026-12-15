import { openUrl } from '@tauri-apps/plugin-opener';
import { useEffect, useRef, useState } from 'react';
import { useAccount } from '../../shared/account';
import { projectsApi, syncApi, type ShareAccess } from '../../shared/api/client';
import { localProject } from '../../shared/commentLink';
import { useT } from '../../shared/i18n';
import { IClose, IOutward } from '../../shared/ui/Icons';
import { useOpenSettings } from '../../shared/ui/SettingsContext';
import { JoinScreen, useFetchProgress } from '../home/Fetching';

type View = { name: string; pdf: string | null; html: string | null };

const WEB = 'https://officellm.vn/s/';
const IS_WINDOWS = /windows/i.test(navigator.userAgent);

const pulls = new Map<string, Promise<string>>();

function pull(id: string) {
  const running = pulls.get(id);
  if (running) return running;
  const next = projectsApi.defaultParentDir()
    .then((parent) => syncApi.clone(id, parent, `share#${id}`))
    .finally(() => pulls.delete(id));
  pulls.set(id, next);
  return next;
}

export default function ShareViewer({ token, onOpen, onClose }: { token: string; onOpen: (path: string) => void; onClose: () => void }) {
  const s = useT().sync;
  const { account } = useAccount();
  const openSettings = useOpenSettings();
  const [view, setView] = useState<View | null>(null);
  const [error, setError] = useState('');
  const [access, setAccess] = useState<ShareAccess | null>(null);
  const [checkFailed, setCheckFailed] = useState(false);
  const [pulling, setPulling] = useState('');
  const [pullError, setPullError] = useState('');
  const progress = useFetchProgress(pulling && `share#${pulling}`);
  const alive = useRef(false);
  const turn = useRef(0);
  useEffect(() => { alive.current = true; return () => { alive.current = false; }; }, []);

  const get = async (id: string) => {
    turn.current += 1;
    const mine = turn.current;
    const current = () => alive.current && turn.current === mine;
    setPulling(id); setPullError('');
    try {
      const path = await pull(id);
      if (current()) { onOpen(path); onClose(); }
    } catch (e) { if (current()) setPullError(String(e)); }
  };

  useEffect(() => {
    let live = true;
    let url = '';
    setView(null); setError(''); setAccess(null); setCheckFailed(false); setPulling(''); setPullError('');
    (async () => {
      let found: ShareAccess | null = null;
      if (account) {
        try { found = await syncApi.shareAccess(token); } catch { if (live) setCheckFailed(true); }
      }
      if (!live) return;
      setAccess(found);
      if (found?.projectId && found.role) {
        const path = await localProject(found.projectId).catch(() => null);
        if (!live) return;
        if (path) { onOpen(path); onClose(); return; }
        if (found.role === 'owner' || found.role === 'editor') void get(found.projectId);
      }
      const bytes = await syncApi.shareFile(token);
      if (!live) return;
      const head = new TextDecoder().decode(new Uint8Array(bytes).slice(0, 5));
      const name = found?.name ?? '';
      if (head === '%PDF-') {
        url = URL.createObjectURL(new Blob([bytes], { type: 'application/pdf' }));
        setView({ name, pdf: url, html: null });
      } else {
        setView({ name, pdf: null, html: new TextDecoder().decode(bytes) });
      }
    })().catch((e) => { if (live) setError(/not.?found|404/i.test(String(e)) ? s.shareNoBuild : String(e)); });
    return () => { live = false; if (url) URL.revokeObjectURL(url); };
  }, [token, account?.id]);

  useEffect(() => {
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape' && !pulling) onClose(); };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [onClose, pulling]);

  if (pulling) return <JoinScreen progress={progress} error={pullError} onBack={() => setPulling('')} />;

  const note = !account ? s.shareSignInHint : checkFailed ? s.shareCheckFailed : access && access.role !== 'owner' && access.role !== 'editor' ? s.shareNoEdit : '';
  const member = access?.role ? access.projectId : null;
  return (
    <div className={`share-viewer ${IS_WINDOWS ? 'win' : ''}`} role="dialog" aria-modal="true">
      <div className="share-viewer-head" data-tauri-drag-region>
        <span className="title ellipsis" data-tauri-drag-region>{view?.name || access?.name || 'OfficeLLM'}</span>
        <span className="share-viewer-tag">{s.shareReadOnly}</span>
        {note && <span className="share-viewer-note" title={note} data-tauri-drag-region>{note}</span>}
        {!account && <button className="btn primary sm" onClick={() => openSettings('account')}>{s.shareSignIn}</button>}
        {member && <button className="btn primary sm" onClick={() => void get(member)}>{s.shareGet}</button>}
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
