import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { ask, open } from '@tauri-apps/plugin-dialog';
import { pluginsApi } from '../../shared/api/client';
import { onPluginProgress } from '../../shared/api/events';
import { useKept, writeKept } from '../../shared/kept';
import { fmtSize } from '../../shared/format';
import { getT, useT } from '../../shared/i18n';
import { useSettings } from '../../shared/settings';
import type { InstalledPlugin, MarketPlugin, PluginScope } from '../../shared/types';
import { onAppSignal, signalApp } from '../../shared/appActions';
import { EditorBadge, useEditors } from '../collab/Editors';
import HelpTip from '../../shared/ui/HelpTip';
import {
  IBox, ICheck, IDots, IFolder, IGlobe, IPlug, IRefresh, ISearch, IShield, IStore, ITag, ITrash, IVerified, IVersion,
} from '../../shared/ui/Icons';

type Tab = PluginScope | 'market';

const TONES = ['blue', 'green', 'peach', 'sun'] as const;

const toneOf = (id: string) => {
  let h = 0;
  for (const c of id) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return TONES[h % TONES.length];
};

const errText = (e: unknown) => String((e as { message?: string })?.message ?? e);

const shortVersion = (v: string) => v.replace(/-([0-9a-f]{8})$/, (_, h: string) => `·${h.slice(0, 4)}`);

function Tile({ id, size = 'md' }: { id: string; size?: 'md' | 'lg' }) {
  return (
    <span className={`skill-tile ${toneOf(id)} ${size}`} aria-hidden="true">
      <IPlug size={size === 'lg' ? 20 : 16} />
    </span>
  );
}

function Meta({ icon, children, title }: { icon: ReactNode; children: ReactNode; title?: string }) {
  return <span className="skill-meta" title={title}>{icon}<span>{children}</span></span>;
}

export const changed = () => signalApp({ type: 'plugins' });

type Tick = { done: number; total: number };

let watching = false;
const watchProgress = () => {
  if (watching) return;
  watching = true;
  void onPluginProgress((p) => writeKept<Tick | null>(`plugins:tick:${p.scope}:${p.name}`, { done: p.done, total: p.total }, null));
};

function useProgress(name: string, scope: PluginScope, active: boolean) {
  watchProgress();
  const [tick, setTick] = useKept<Tick | null>(`plugins:tick:${scope}:${name}`, null);
  useEffect(() => { if (!active) setTick(null); }, [active, setTick]);
  return active ? tick : null;
}

function Progress({ tick }: { tick: Tick | null }) {
  const s = useT().plugins;
  const pct = tick && tick.total > 0 ? Math.min(100, Math.round((tick.done * 100) / tick.total)) : null;
  const finished = !!tick && tick.total > 0 && tick.done >= tick.total;
  const label = !tick
    ? s.preparing
    : finished
      ? s.unpacking
      : tick.total > 0
        ? `${fmtSize(tick.done)} / ${fmtSize(tick.total)} · ${pct}%`
        : fmtSize(tick.done);
  return (
    <div className="plugin-progress" role="progressbar" aria-valuemin={0} aria-valuemax={100} aria-valuenow={finished ? undefined : pct ?? undefined} aria-label={label}>
      <div className={`plugin-progress-track ${pct === null || finished ? 'indet' : ''}`}>
        <span style={pct === null || finished ? undefined : { width: `${pct}%` }} />
      </div>
      <span className="plugin-progress-label">{label}</span>
    </div>
  );
}

function useMenu() {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const close = (e: MouseEvent) => { if (!ref.current?.contains(e.target as Node)) setOpen(false); };
    const esc = (e: KeyboardEvent) => { if (e.key === 'Escape') setOpen(false); };
    document.addEventListener('mousedown', close);
    document.addEventListener('keydown', esc);
    return () => { document.removeEventListener('mousedown', close); document.removeEventListener('keydown', esc); };
  }, [open]);
  return { open, setOpen, ref };
}

function useInstalled(scope: PluginScope, project?: string) {
  const [items, setItems] = useKept<InstalledPlugin[] | null>(`plugins:installed:${scope}:${project ?? ''}`, null);
  const [error, setError] = useKept(`plugins:installed-error:${scope}:${project ?? ''}`, '');
  const enabled = scope === 'global' || !!project;
  const reload = useCallback(async () => {
    if (!enabled) return;
    try {
      setItems(await pluginsApi.list(scope, project));
      setError('');
    } catch (e) {
      setError(errText(e));
    }
  }, [scope, project, enabled, setItems, setError]);
  useEffect(() => { void reload(); }, [reload]);
  useEffect(() => onAppSignal((a) => { if (a.type === 'plugins') void reload(); }), [reload]);
  return { items: enabled ? items : [], error, reload };
}

export async function confirmTrust(p: InstalledPlugin, project?: string) {
  const s = getT().plugins;
  const yes = await ask(s.trustConfirm(p.title, p.path), { title: s.trustTitle, kind: 'warning', okLabel: s.trust });
  if (!yes) return false;
  await pluginsApi.trust(p.name, p.scope, project);
  changed();
  return true;
}

function Row({ p, project, editors, latest, onError }: { p: InstalledPlugin; project?: string; editors: ReturnType<typeof useEditors>; latest?: string; onError: (e: string) => void }) {
  const s = useT().plugins;
  const [busy, setBusy] = useKept(`plugins:row-busy:${p.scope}:${p.name}`, false);
  const [fetching, setFetching] = useKept(`plugins:row-fetching:${p.scope}:${p.name}`, false);
  const tick = useProgress(p.name, p.scope, fetching);
  const menu = useMenu();
  const act = async (f: () => Promise<unknown>, download = false) => {
    setBusy(true);
    setFetching(download);
    menu.setOpen(false);
    onError('');
    try {
      await f();
      changed();
    } catch (e) {
      onError(`${p.title}: ${errText(e)}`);
    } finally {
      setBusy(false);
      setFetching(false);
    }
  };
  const remove = () => {
    menu.setOpen(false);
    if (!confirm(s.removeConfirm(p.title))) return;
    void act(() => pluginsApi.remove(p.name, p.scope, project));
  };
  const broken = p.problems.length > 0;
  const stale = !!p.source && !!latest && latest !== p.source.version;
  return (
    <div className={`skill-row plugin-row ${!p.enabled || broken ? 'dim' : ''}`}>
      <Tile id={p.name} />
      <div className="skill-row-main">
        <div className="skill-row-name">
          {p.title} <span className="plugin-ver">{p.version}</span>
          {!p.trusted && <span className="tag warn"><IShield size={11} /> {s.untrusted}</span>}
          {!p.enabled && <span className="tag">{s.off}</span>}
          {stale && latest && <span className="tag" title={latest}><IRefresh size={11} /> {s.newVersion(shortVersion(latest))}</span>}
        </div>
        {p.description && <div className="skill-row-desc">{p.description}</div>}
        <div className="skill-metas">
          <Meta icon={<IPlug size={12} />}>{s.counts(p.counts)}</Meta>
          {p.source
            ? <Meta icon={<IStore size={12} />} title={p.source.version}>{s.fromMarket(shortVersion(p.source.version))}</Meta>
            : <Meta icon={<IBox size={12} />}>{s.local}</Meta>}
          <Meta icon={p.scope === 'project' ? <IFolder size={12} /> : <IGlobe size={12} />}>{p.scope === 'project' ? s.inProject : s.inGlobal}</Meta>
        </div>
        {broken && (
          <div className="plugin-issues err">
            <b>{s.problems}</b>
            <ul>{p.problems.map((x) => <li key={x}>{x}</li>)}</ul>
          </div>
        )}
        {fetching && <Progress tick={tick} />}
        {p.missing.length > 0 && !fetching && (
          <div className="plugin-issues">
            <b>{s.missing}</b>
            <ul>{p.missing.map((x) => <li key={x}>{x}</li>)}</ul>
          </div>
        )}
      </div>
      <div className="plugin-actions">
        {project && p.scope === 'project' && <EditorBadge path={project} kind="plugin" target={p.name} title={p.title} known={editors} />}
        {!p.trusted && (
          <button className="btn sm soft" disabled={busy} onClick={() => void act(() => confirmTrust(p, project))}><IShield size={13} /> {s.trust}</button>
        )}
        {p.missing.length > 0 && (p.source || (p.scope === 'project' && p.trusted)) && (
          <button className="btn sm" disabled={busy} onClick={() => void act(() => pluginsApi.repair(p.name, p.scope, project), true)}>{fetching ? <span className="spinner sm" /> : <IRefresh size={13} />} {s.repair}</button>
        )}
        {stale && (
          <button className="btn sm primary" disabled={busy} onClick={() => void act(() => pluginsApi.install(p.name, p.scope, project), true)}>{fetching ? <span className="spinner sm" /> : <IRefresh size={13} />} {fetching ? s.installing : s.update}</button>
        )}
        <div className="plugin-more" ref={menu.ref}>
          <button className="icon-btn sm" disabled={busy} title={s.more} aria-label={s.more} aria-haspopup="menu" aria-expanded={menu.open} onClick={() => menu.setOpen((v) => !v)}><IDots /></button>
          {menu.open && (
            <div className="menu" role="menu">
              <button role="menuitem" disabled={broken} onClick={() => void act(() => pluginsApi.setEnabled(p.name, p.scope, !p.enabled, project))}>
                <IPlug size={13} /> {p.enabled ? s.disable : s.enable}
              </button>
              <button role="menuitem" className="danger" onClick={remove}><ITrash size={13} /> {s.remove}</button>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}

function Installed({ items, scope, project, onMarket }: {
  items: InstalledPlugin[] | null; scope: PluginScope; project?: string; onMarket: () => void;
}) {
  const editors = useEditors(scope === 'project' ? project : undefined, 'plugin');
  const s = useT().plugins;
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const [market, setMarket] = useState<MarketPlugin[]>([]);
  useEffect(() => {
    if (!items?.some((p) => p.source)) return;
    let live = true;
    pluginsApi.market('').then((m) => { if (live) setMarket(m); }).catch(() => {});
    return () => { live = false; };
  }, [items]);
  const latest = (name: string) => market.find((m) => m.id === name)?.version;

  const local = async (zip: boolean) => {
    const picked = await open(zip
      ? { title: s.pickZip, multiple: false, filters: [{ name: 'Plugin', extensions: ['zip'] }] }
      : { title: s.pickFolder, directory: true, multiple: false });
    if (typeof picked !== 'string') return;
    setBusy(true);
    setError('');
    try {
      await pluginsApi.installLocal(picked, scope, project);
      changed();
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusy(false);
    }
  };

  const tools = (
    <div className="plugin-tools">
      <button className="btn sm" disabled={busy} onClick={() => void local(false)}><IFolder size={13} /> {s.installFolder}</button>
      <button className="btn ghost sm" disabled={busy} onClick={() => void local(true)}><IBox size={13} /> {s.installZip}</button>
    </div>
  );

  if (!items) return <div className="skill-rows">{[0, 1].map((i) => <div key={i} className="skill-row skeleton" />)}</div>;
  return (
    <>
      {error && <div className="agent-error" role="alert">{error}</div>}
      {!items.length ? (
        <div className="skills-empty">
          <span className="skills-empty-art" aria-hidden="true">
            <span className="skill-tile peach lg back"><IPlug size={20} /></span>
            <span className="skill-tile blue lg front"><IStore size={20} /></span>
          </span>
          <div className="skills-empty-title">{scope === 'project' ? s.emptyProjectTitle : s.emptyGlobalTitle}</div>
          <p className="skills-empty-text">{s.emptyText}</p>
          <button className="btn primary sm" onClick={onMarket}><IStore size={13} /> {s.openMarket}</button>
          {tools}
        </div>
      ) : (
        <>
          <div className="skill-rows">
            {items.map((p) => <Row key={p.name} p={p} project={project} editors={editors} latest={latest(p.name)} onError={setError} />)}
          </div>
          {tools}
        </>
      )}
    </>
  );
}

function MarketCard({ m, project, globals, locals, busy, onInstall }: {
  m: MarketPlugin; project?: string; globals: InstalledPlugin[] | null; locals: InstalledPlugin[] | null;
  busy: string; onInstall: (m: MarketPlugin, scope: PluginScope) => void;
}) {
  const s = useT().plugins;
  const mine = busy.endsWith(`:${m.id}`) ? (busy.slice(0, busy.indexOf(':')) as PluginScope) : null;
  const tick = useProgress(m.id, mine ?? 'global', !!mine);
  const have = (list: InstalledPlugin[] | null) => {
    const hit = list?.find((p) => p.name === m.id);
    return hit ? hit.source?.version ?? '' : null;
  };
  const action = (scope: PluginScope) => {
    const current = have(scope === 'global' ? globals : locals);
    const where = scope === 'project' ? s.inProject : s.inGlobal;
    const icon = scope === 'project' ? <IFolder size={13} /> : <IGlobe size={13} />;
    if (current === m.version) return <span key={scope} className="skill-done"><ICheck size={12} /> {where}</span>;
    const working = busy === `${scope}:${m.id}`;
    if (working) return <Progress key={scope} tick={tick} />;
    return (
      <button key={scope} className={`btn sm ${current === null ? 'soft' : ''}`} disabled={!!busy} onClick={() => onInstall(m, scope)}>
        {current === null ? icon : <IRefresh size={13} />}
        {current === null ? (scope === 'project' ? s.addProject : s.addGlobal) : `${s.update} · ${where}`}
      </button>
    );
  };
  return (
    <article className="skill-card">
      <header className="skill-card-head">
        <Tile id={m.id} size="lg" />
        <div className="skill-card-id">
          <h3 className="skill-card-title">{m.title}</h3>
          <div className="skill-card-by"><IVerified size={12} /> {s.by(m.author || 'OfficeLLM')}</div>
        </div>
      </header>
      <p className="skill-card-sum">{m.summary || m.description}</p>
      {m.tags.length > 0 && (
        <div className="skill-tags">{m.tags.map((g) => <span key={g} className="skill-tag"><ITag size={11} />{g}</span>)}</div>
      )}
      <div className="skill-metas">
        <Meta icon={<IVersion size={12} />} title={m.version}>{shortVersion(m.version)}</Meta>
        <Meta icon={<IBox size={12} />}>{fmtSize(m.size)}</Meta>
        <Meta icon={<IGlobe size={12} />}>{s.platforms(m.platforms)}</Meta>
      </div>
      <footer className="skill-card-foot">
        {project && action('project')}
        {action('global')}
      </footer>
    </article>
  );
}

function Market({ project, globals, locals }: { project?: string; globals: InstalledPlugin[] | null; locals: InstalledPlugin[] | null }) {
  const s = useT().plugins;
  const { lang } = useSettings();
  const [query, setQuery] = useKept('plugins:market:query', '');
  const [items, setItems] = useKept<MarketPlugin[] | null>('plugins:market:items', null);
  const [loaded, setLoaded] = useKept('plugins:market:loaded', '');
  const [error, setError] = useKept('plugins:market:error', '');
  const [busy, setBusy] = useKept('plugins:market:busy', '');
  const [actionError, setActionError] = useKept('plugins:market:action-error', '');

  const load = useCallback(async (q: string) => {
    setError('');
    try {
      setItems(await pluginsApi.market(q));
      setLoaded(`${lang}|${q}`);
    } catch (e) {
      setItems([]);
      setError(errText(e));
    }
  }, [lang, setItems, setLoaded, setError]);

  useEffect(() => {
    if (items !== null && !error && loaded === `${lang}|${query.trim()}`) return;
    const h = setTimeout(() => void load(query.trim()), query ? 250 : 0);
    return () => clearTimeout(h);
  }, [query, load, lang]);

  const install = async (m: MarketPlugin, scope: PluginScope) => {
    setBusy(`${scope}:${m.id}`);
    setActionError('');
    try {
      await pluginsApi.install(m.id, scope, project);
      changed();
    } catch (e) {
      setActionError(`${m.title}: ${errText(e)}`);
    } finally {
      setBusy('');
    }
  };

  return (
    <>
      <div className="skills-bar">
        <label className="prefs-search skills-search">
          <ISearch size={14} />
          <input value={query} onChange={(e) => setQuery(e.target.value)} placeholder={s.search} aria-label={s.search} />
        </label>
      </div>
      {actionError && <div className="agent-error" role="alert">{actionError}</div>}
      {items === null ? (
        <div className="skill-cards">{[0, 1].map((i) => <div key={i} className="skill-card skeleton" />)}</div>
      ) : error ? (
        <div className="skills-empty">
          <span className="skill-tile peach lg" aria-hidden="true"><IStore size={20} /></span>
          <div className="skills-empty-title">{s.marketError}</div>
          <p className="skills-empty-text">{error}</p>
          <button className="btn sm" onClick={() => load(query.trim())}><IRefresh size={13} /> {s.retry}</button>
        </div>
      ) : !items.length ? (
        <div className="skills-empty">
          <span className="skill-tile blue lg" aria-hidden="true"><ISearch size={18} /></span>
          <div className="skills-empty-title">{s.marketEmpty}</div>
        </div>
      ) : (
        <div className="skill-cards">
          {items.map((m) => <MarketCard key={m.id} m={m} project={project} globals={globals} locals={locals} busy={busy} onInstall={install} />)}
        </div>
      )}
    </>
  );
}

export default function PluginsManager({ project, onOpenGlobal }: { project?: string; onOpenGlobal?: () => void }) {
  const t = useT();
  const s = t.plugins;
  const [tab, setTab] = useKept<Tab>(`plugins:tab:${project ?? ''}`, project ? 'project' : 'global');
  const globals = useInstalled('global');
  const locals = useInstalled('project', project);

  const tabs = useMemo<{ id: Tab; label: string; icon: ReactNode; count?: number }[]>(() => [
    ...(project ? [{ id: 'project' as Tab, label: s.tabProject, icon: <IFolder size={14} />, count: locals.items?.length }] : []),
    { id: 'global', label: project ? s.tabGlobal : s.tabInstalled, icon: <IGlobe size={14} />, count: globals.items?.length },
    { id: 'market', label: s.tabMarket, icon: <IStore size={14} /> },
  ], [project, s, locals.items, globals.items]);

  const scope: PluginScope = tab === 'project' ? 'project' : 'global';
  const state = tab === 'project' ? locals : globals;

  return (
    <div className="skills">
      <div className="skills-top">
        <div className="skills-tabs" role="tablist">
          {tabs.map((x) => (
            <button key={x.id} role="tab" aria-selected={tab === x.id} className={`skills-tab ${tab === x.id ? 'on' : ''}`} onClick={() => setTab(x.id)}>
              {x.icon}<span>{x.label}</span>
              {!!x.count && <span className="skills-count">{x.count}</span>}
            </button>
          ))}
        </div>
        {tab !== 'market' && <HelpTip label={t.common.help}>{scope === 'project' ? s.projectHint : s.globalHint}</HelpTip>}
      </div>
      {tab !== 'market' && (
        <>
          {scope === 'global' && project && onOpenGlobal && (
            <div className="skills-manage"><button className="btn ghost sm" onClick={onOpenGlobal}><IGlobe size={13} /> {t.skills.manageGlobal}</button></div>
          )}
          {state.error && <div className="agent-error" role="alert">{state.error}</div>}
          <Installed items={state.items} scope={scope} project={project} onMarket={() => setTab('market')} />
        </>
      )}
      {tab === 'market' && <Market project={project} globals={globals.items} locals={locals.items} />}
    </div>
  );
}
