import { useEffect, useMemo, useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { projectsApi, syncApi } from '../../shared/api/client';
import { useAccount } from '../../shared/account';
import { timeAgo } from '../../shared/format';
import { useT, type Dict } from '../../shared/i18n';
import { llmName, usableLlms } from '../../shared/llm';
import type { CloudProject, Llm, Recent } from '../../shared/types';
import { AppFrame, RailButton, RailGroup, RailSpace, SettingsButton } from '../../shared/ui/Frame';
import { ICloud, IDoc, IDownload, IFolder, IHome, IPlus, ISearch, ITrash } from '../../shared/ui/Icons';
import LlmStatus from '../../shared/ui/LlmStatus';
import { useTabActive } from '../../shared/ui/TabContext';
import { DOC_KINDS } from './docKinds';
import NewProjectDialog from './NewProjectDialog';
import appMark from '../../assets/app-mark.svg';

function greeting(t: Dict) {
  const h = new Date().getHours();
  return h < 11 ? t.home.morning : h < 14 ? t.home.noon : h < 18 ? t.home.afternoon : t.home.evening;
}

function Thumb({ project, has }: { project: string; has: boolean }) {
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => {
    if (has) import('../pdf/thumbs').then((m) => m.thumbnail(project)).then(setUrl).catch(() => setUrl(null));
  }, [project, has]);
  return (
    <div className="thumb">
      {url ? <img src={url} alt="" /> : <div className="thumb-empty"><IDoc size={28} /></div>}
    </div>
  );
}

export default function Home({ llms, onOpen, intent, onIntentDone }: {
  llms: Llm[]; onOpen: (path: string) => void; intent?: 'new' | 'open' | null; onIntentDone?: () => void;
}) {
  const t = useT();
  const [recent, setRecent] = useState<Recent[]>([]);
  const [creating, setCreating] = useState<string | null>(null);
  const [q, setQ] = useState('');
  const [error, setError] = useState('');

  const visible = useTabActive();
  const { account } = useAccount();
  const [cloud, setCloud] = useState<CloudProject[] | null>(null);
  const [fetching, setFetching] = useState('');
  const [code, setCode] = useState('');
  const reload = () => projectsApi.listRecent().then(setRecent);
  useEffect(() => { if (visible) reload(); }, [visible]);
  useEffect(() => {
    if (!visible || !account) { setCloud(null); return; }
    syncApi.cloud().then((all) => setCloud(all.filter((p) => p.role !== 'owner'))).catch(() => setCloud(null));
  }, [visible, account?.id]);
  const download = async (key: string, f: (parent: string) => Promise<string>) => {
    const parent = await open({ directory: true, title: t.sync.pickFolder, defaultPath: await projectsApi.defaultParentDir() });
    if (!parent || Array.isArray(parent)) return;
    setFetching(key); setError('');
    try { onOpen(await f(parent)); } catch (e) { setError(String(e)); } finally { setFetching(''); }
  };

  const shown = useMemo(() => recent.filter((r) => !q || r.name.toLowerCase().includes(q.toLowerCase()) || r.path.toLowerCase().includes(q.toLowerCase())), [recent, q]);

  const openFolder = async () => {
    const dir = await open({ directory: true, title: t.home.openFolderTitle });
    if (!dir || Array.isArray(dir)) return;
    try { await projectsApi.open(dir); onOpen(dir); } catch (e) { setError(String(e)); }
  };
  const openRecent = async (r: Recent) => {
    if (!r.exists) { setError(t.home.gone(r.path)); return; }
    onOpen(r.path);
  };
  useEffect(() => {
    if (!intent) return;
    if (intent === 'new') setCreating(DOC_KINDS.find((k) => k.ready)?.id || 'docs');
    if (intent === 'open') openFolder();
    onIntentDone?.();
  }, [intent]);
  const available = usableLlms(llms);

  return (
    <AppFrame
      rail={(
        <>
          <RailGroup kind="top">
            <span className="rail-tile brand" data-tip="OfficeLLM"><img src={appMark} alt="OfficeLLM" /></span>
          </RailGroup>
          <RailGroup kind="actions">
            <RailButton tip={t.rail.newDocs} onClick={() => setCreating(DOC_KINDS.find((k) => k.ready)?.id || 'docs')}><IPlus /></RailButton>
            <RailButton tip={t.rail.openFolder} onClick={openFolder}><IFolder /></RailButton>
          </RailGroup>
          <RailGroup kind="spaces">
            <RailSpace label={t.rail.home} icon={<IHome />} active onClick={() => setQ('')} />
          </RailGroup>
          <RailGroup kind="end">
            <SettingsButton />
            <LlmStatus llms={llms} />
          </RailGroup>
        </>
      )}
    >
      <div className="home">
        <div className="home-inner">
          <h1 className="home-title">{greeting(t)}</h1>
          <p className="home-sub">{t.home.sub(available.map((l) => l.name))}</p>

          <section>
            <div className="section-head"><h2>{t.home.create}</h2></div>
            <div className="new-row">
              {DOC_KINDS.map((k) => (
                <button key={k.id} className={`new-card ${k.ready ? '' : 'soon'}`} disabled={!k.ready} onClick={() => setCreating(k.id)}>
                  <div className={`new-art ${k.art}`}>{k.icon}{k.ready && <span className="new-plus"><IPlus size={14} /></span>}</div>
                  <div className="new-name">{k.name}{!k.ready && <span className="soon-tag">{t.home.soon}</span>}</div>
                  <div className="new-desc">{t.home.kinds[k.id]}</div>
                </button>
              ))}
            </div>
          </section>

          {account && (
            <section>
              <div className="section-head">
                <h2>{t.sync.sharedTitle}</h2>
                <form className="search join" onSubmit={(e) => { e.preventDefault(); if (code.trim()) download('code', (p) => syncApi.accept(code.trim(), p)).then(() => setCode('')); }}>
                  <ICloud />
                  <input placeholder={t.sync.joinPlaceholder} value={code} onChange={(e) => setCode(e.target.value)} />
                  <button className="btn sm" disabled={!code.trim() || !!fetching}>{fetching === 'code' ? t.sync.downloading : t.sync.join}</button>
                </form>
              </div>
              {cloud && cloud.length === 0 && <div className="hint">{t.sync.sharedEmpty}</div>}
              {cloud && cloud.length > 0 && (
                <div className="cloud-list">
                  {cloud.map((c) => (
                    <div key={c.id} className="cloud-row">
                      <IDoc size={14} />
                      <span className="ellipsis cloud-name">{c.name}</span>
                      <span className="muted">{c.role === 'owner' ? t.sync.roles.owner : `${t.sync.roles[c.role]}${c.owner ? ` · ${t.sync.ownedBy(c.owner)}` : ''}`} · {timeAgo(c.updatedAt)}</span>
                      <button className="btn sm ghost" disabled={!!fetching} onClick={() => download(c.id, (p) => syncApi.clone(c.id, p))}>
                        <IDownload size={14} /> {fetching === c.id ? t.sync.downloading : t.sync.download}
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </section>
          )}

          <section>
            <div className="section-head">
              <h2>{t.home.recent}</h2>
              <div className="search"><ISearch /><input placeholder={t.home.searchProjects} value={q} onChange={(e) => setQ(e.target.value)} /></div>
            </div>
            {error && <div className="banner err" onClick={() => setError('')}>{error}</div>}
            {shown.length === 0 ? (
              <div className="empty-state">
                <IDoc size={28} />
                <div>{t.home.emptyBefore}<b>Docs</b>{t.home.emptyAfter}</div>
              </div>
            ) : (
              <div className="recent-grid">
                {shown.map((r) => (
                  <div key={r.path} className={`recent-card ${r.exists ? '' : 'missing'}`} onClick={() => openRecent(r)} title={r.path}>
                    <Thumb project={r.path} has={r.hasPdf} />
                    <div className="recent-meta">
                      <div className="recent-name"><IDoc size={14} /> <span className="ellipsis">{r.name}</span></div>
                      <div className="recent-sub">{r.exists ? `${llmName(r.llm, llms)} · ${timeAgo(r.opened)}` : t.home.missingFolder}</div>
                    </div>
                    <button className="card-x" title={t.home.removeRecent} onClick={(e) => { e.stopPropagation(); projectsApi.removeRecent(r.path).then(reload); }}><ITrash size={14} /></button>
                  </div>
                ))}
              </div>
            )}
          </section>
        </div>
      </div>

      {creating && (
        <NewProjectDialog
          kind={creating}
          llms={llms}
          onClose={() => setCreating(null)}
          onCreated={(p) => { setCreating(null); onOpen(p); }}
        />
      )}
    </AppFrame>
  );
}
