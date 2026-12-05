import { RHome } from '../../shared/ui/RailIcons';
import { getVersion } from '@tauri-apps/api/app';
import { useEffect, useMemo, useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { projectsApi, syncApi } from '../../shared/api/client';
import { useAccount } from '../../shared/account';
import { timeAgo } from '../../shared/format';
import { useT, type Dict } from '../../shared/i18n';
import { openPackage, pickPackage } from '../packages/openPackage';
import { llmName, usableLlms } from '../../shared/llm';
import { LlmIcon } from '../../shared/ui/LlmIcon';
import type { CloudProject, Llm, Recent } from '../../shared/types';
import HelpMenu from '../../shared/ui/HelpMenu';
import { AppFrame, RailButton, RailGroup, RailSpace, SettingsButton } from '../../shared/ui/Frame';
import { ICloud, IDoc, IDownload, IFolder, IPlus, ISearch, ISlides, ITrash, IUser } from '../../shared/ui/Icons';
import { useOpenSettings } from '../../shared/ui/SettingsContext';
import LlmStatus from '../../shared/ui/LlmStatus';
import { useTabActive } from '../../shared/ui/TabContext';
import { DOC_KINDS } from './docKinds';
import NewProjectDialog from './NewProjectDialog';
import AssistantBox, { AssistantPage, type AssistantChat } from './AssistantBox';
import { onAppSignal } from '../../shared/appActions';
import { JoinScreen, ProgressRing, percentOf, useFetchProgress } from './Fetching';
import appMark from '../../assets/app-mark.svg';

function greeting(t: Dict) {
  const h = new Date().getHours();
  return h < 11 ? t.home.morning : h < 14 ? t.home.noon : h < 18 ? t.home.afternoon : t.home.evening;
}

const artOf = (kind: string) => (kind === 'slides' ? 'slides' : 'docs');

function Paper({ kind }: { kind: string }) {
  return artOf(kind) === 'slides' ? (
    <div className="paper slides"><div className="deck"><i className="t" /><i /><i className="s" /></div><div className="deck back" /></div>
  ) : (
    <div className="paper docs"><div className="sheet"><i className="t" /><i /><i /><i className="s" /><i /><i /><i className="s" /></div></div>
  );
}

function Thumb({ project, has, kind }: { project: string; has: boolean; kind: string }) {
  const [url, setUrl] = useState<string | null>(null);
  useEffect(() => {
    if (has) import('../pdf/thumbs').then((m) => m.thumbnail(project)).then(setUrl).catch(() => setUrl(null));
  }, [project, has]);
  return <div className={`thumb ${artOf(kind)}`}>{url ? <img src={url} alt="" /> : <Paper kind={kind} />}</div>;
}

const initials = (name: string) => name.trim()[0]?.toUpperCase() || '?';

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
  const openSettings = useOpenSettings();
  const [cloud, setCloud] = useState<CloudProject[] | null>(null);
  const [fetching, setFetching] = useState('');
  const busy = fetching.split('#')[0];
  const last = useFetchProgress(fetching);
  const progress = last && (!fetching || last.key === fetching) ? last : null;
  const [joinError, setJoinError] = useState('');
  const [code, setCode] = useState('');
  const [assist, setAssist] = useState<AssistantChat | null>(null);
  const reload = () => projectsApi.listRecent().then(setRecent);
  useEffect(() => { if (visible) reload(); }, [visible]);
  useEffect(() => onAppSignal((a) => { if (a.type === 'refresh' || a.type === 'closed') reload(); }), []);
  useEffect(() => {
    if (!visible || !account) { setCloud(null); return; }
    syncApi.cloud().then((all) => setCloud(all.filter((p) => p.role !== 'owner'))).catch(() => setCloud(null));
  }, [visible, account?.id]);
  const download = async (key: string, f: (parent: string, key: string) => Promise<string>) => {
    const parent = await open({ directory: true, title: t.sync.pickFolder, defaultPath: await projectsApi.defaultParentDir() });
    if (!parent || Array.isArray(parent)) return false;
    const run = `${key}#${Date.now()}`;
    setFetching(run); setError(''); setJoinError('');
    try { onOpen(await f(parent, run)); return true; } catch (e) {
      if (key === 'code') setJoinError(String(e)); else setError(String(e));
      return false;
    } finally { setFetching(''); }
  };

  const shown = useMemo(() => recent.filter((r) => !q || r.name.toLowerCase().includes(q.toLowerCase()) || r.path.toLowerCase().includes(q.toLowerCase())), [recent, q]);

  const [version, setVersion] = useState('');
  useEffect(() => { getVersion().then(setVersion).catch(() => setVersion('')); }, []);

  const openFolder = async () => {
    const dir = await open({ directory: true, title: t.home.openFolderTitle });
    if (!dir || Array.isArray(dir)) return;
    try { await projectsApi.open(dir); onOpen(dir); } catch (e) { setError(String(e)); }
  };
  const openRecent = async (r: Recent) => {
    if (!r.exists) { setError(t.home.gone(r.package || r.path)); return; }
    if (!r.package) { onOpen(r.path); return; }
    try { const p = await openPackage(r.package, t); if (p) onOpen(p); } catch (e) { setError(String(e)); }
  };
  const openFile = async () => {
    try { const p = await pickPackage(t); if (p) onOpen(p); } catch (e) { setError(String(e)); }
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
      wide
      rail={(
        <>
          <RailGroup kind="top">
            <span className="rail-brand"><span className="rail-tile brand"><img src={appMark} alt="" /></span><span className="rail-brand-text"><span className="rail-brand-name">OfficeLLM</span>{version && <span className="rail-brand-ver">v{version}</span>}</span></span>
          </RailGroup>
          <RailGroup kind="spaces">
            <RailSpace label={t.rail.home} icon={<RHome />} active onClick={() => setQ('')} />
          </RailGroup>
          <RailGroup kind="end">
            <HelpMenu labeled />
            <SettingsButton labeled />
            <LlmStatus llms={llms} labeled />
          </RailGroup>
        </>
      )}
    >
      {(busy === 'code' || joinError) && <JoinScreen progress={progress} error={joinError} onBack={() => setJoinError('')} />}
      {assist ? <AssistantPage chat={assist} llms={llms} onBack={() => setAssist(null)} onNew={() => { localStorage.removeItem('officellm.assistant.conv'); setAssist(null); }} /> : (
      <div className="home">
        <div className="home-inner">
          <header className="home-hero">
            <div>
              <h1 className="home-title">{greeting(t)}</h1>
              <p className="home-sub">{t.home.sub}</p>
            </div>
            <div className="home-hero-acts">
              <button className="hero-act file" onClick={openFile}><span className="hero-act-ic"><IDoc size={14} /></span>{t.packages.open}</button>
              <button className="hero-act folder" onClick={openFolder}><span className="hero-act-ic"><IFolder size={14} /></span>{t.rail.openFolder}</button>
            </div>
          </header>

          <section className="home-create">
            <div className="section-head"><h2>{t.home.create}</h2></div>
            <div className="new-row">
              {DOC_KINDS.map((k) => (
                <button key={k.id} className={`new-card ${k.ready ? '' : 'soon'}`} disabled={!k.ready} onClick={() => setCreating(k.id)}>
                  <span className={`new-art ${k.art}`}>{k.icon}</span>
                  <span className="new-text">
                    <span className="new-name">{k.name}{!k.ready && <span className="soon-tag">{t.home.soon}</span>}</span>
                    <span className="new-desc">{t.home.kinds[k.id]}</span>
                  </span>
                  {k.ready && <span className="new-plus"><IPlus size={15} /></span>}
                </button>
              ))}
            </div>
          </section>

          <AssistantBox llms={llms} onStart={setAssist} />

          {!account && (
            <section>
              <div className="section-head"><h2>{t.sync.sharedTitle}</h2></div>
              <div className="share-promo">
                <div className="promo-faces" aria-hidden>
                  <span style={{ background: '#2f7de1' }}>A</span>
                  <span style={{ background: '#2f9e8f' }}>B</span>
                  <span style={{ background: '#c2571a' }}>C</span>
                </div>
                <div className="promo-text">
                  <div className="promo-title">{t.sync.promoTitle}</div>
                  <div className="promo-sub">{t.sync.promoSub}</div>
                </div>
                <button className="btn primary sm" onClick={() => openSettings('account')}><IUser size={14} /> {t.sync.signIn}</button>
              </div>
            </section>
          )}

          {account && (
            <section>
              <div className="section-head">
                <h2>{t.sync.sharedTitle}</h2>
                <form className="search join" onSubmit={(e) => { e.preventDefault(); if (code.trim()) download('code', (p, k) => syncApi.accept(code.trim(), p, k)).then((ok) => { if (ok) setCode(''); }); }}>
                  <ICloud />
                  <input placeholder={t.sync.joinPlaceholder} value={code} onChange={(e) => setCode(e.target.value)} />
                  <button className="btn sm" disabled={!code.trim() || !!fetching}>{t.sync.join}</button>
                </form>
              </div>
              {cloud && cloud.length === 0 && <div className="home-empty-line"><ICloud size={15} /> {t.sync.sharedEmpty}</div>}
              {cloud && cloud.length > 0 && (
                <div className="cloud-grid">
                  {cloud.map((c) => (
                    <div key={c.id} className="cloud-card">
                      <span className="cloud-face" title={c.owner ?? ''}>{initials(c.owner ?? c.name)}</span>
                      <span className="cloud-text">
                        <span className="ellipsis cloud-name">
                          {c.unread && <span className="unread-dot" title={t.sync.newActivity} />}
                          {c.name}
                        </span>
                        <span className="ellipsis cloud-sub">{c.owner ? t.sync.ownedBy(c.owner) : t.sync.roles[c.role]} · {timeAgo(c.updatedAt)}</span>
                      </span>
                      <span className={`role-chip ${c.role}`}>{t.sync.roles[c.role]}</span>
                      <button
                        className={`icon-btn cloud-get ${busy === c.id ? 'busy' : ''}`}
                        title={busy === c.id && percentOf(progress) !== null ? t.sync.fetchPct(percentOf(progress)!) : t.sync.download}
                        disabled={!!fetching}
                        onClick={() => { void syncApi.seen(c.id).catch(() => {}); void download(c.id, (p, k) => syncApi.clone(c.id, p, k)); }}
                      >
                        {busy === c.id ? <ProgressRing pct={percentOf(progress)} /> : <IDownload size={15} />}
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
                  <div key={r.path} className={`recent-card ${r.exists ? '' : 'missing'}`} onClick={() => openRecent(r)} title={r.package || r.path}>
                    <Thumb project={r.path} has={r.hasPdf} kind={r.kind} />
                    {!r.exists && <span className="gone-chip">{t.home.missingFolder}</span>}
                    <div className="recent-meta">
                      <div className="recent-name"><span className={`kind-dot ${artOf(r.kind)}`}>{artOf(r.kind) === 'slides' ? <ISlides size={12} /> : <IDoc size={12} />}</span><span className="ellipsis">{r.name}</span></div>
                      <div className="recent-sub"><LlmIcon id={r.llm} size={11} /> {llmName(r.llm, llms)} · {timeAgo(r.opened)}</div>
                    </div>
                    <button className="card-x" title={t.home.removeRecent} onClick={(e) => { e.stopPropagation(); projectsApi.removeRecent(r.path).then(reload); }}><ITrash size={14} /></button>
                  </div>
                ))}
              </div>
            )}
          </section>
        </div>
      </div>
      )}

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
