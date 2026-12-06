import { useKept } from '../../shared/kept';
import { useCallback, useEffect, useMemo, useState, type ReactNode } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { skillsApi } from '../../shared/api/client';
import { fmtSize } from '../../shared/format';
import { useT } from '../../shared/i18n';
import { docLabel, fitsDocTypes, useDocTypes } from '../../shared/docTypes';
import { useSettings } from '../../shared/settings';
import type { InstalledSkill, MarketSkill, SkillScope } from '../../shared/types';
import { onAppSignal } from '../../shared/appActions';
import { EditorBadge, useEditors } from '../collab/Editors';
import HelpTip from '../../shared/ui/HelpTip';
import {
  IBox, ICheck, IFiles, IFolder, IGlobe, ILaptop, IPlus, IRefresh, ISearch, ISkill, IStore, ITag, ITrash, IVerified, IVersion,
} from '../../shared/ui/Icons';

type Tab = SkillScope | 'market';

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
      <ISkill size={size === 'lg' ? 20 : 16} />
    </span>
  );
}

function Meta({ icon, children, title }: { icon: ReactNode; children: ReactNode; title?: string }) {
  return <span className="skill-meta" title={title}>{icon}<span>{children}</span></span>;
}

function useInstalled(scope: SkillScope, project?: string) {
  const [items, setItems] = useKept<InstalledSkill[] | null>(`skills:installed:${scope}:${project ?? ''}`, null);
  const [error, setError] = useKept(`skills:installed-error:${scope}:${project ?? ''}`, '');
  const enabled = scope === 'global' || !!project;
  const reload = useCallback(async () => {
    if (!enabled) return;
    try {
      setItems(await skillsApi.list(scope, project));
      setError('');
    } catch (e) {
      setError(errText(e));
    }
  }, [scope, project, enabled, setItems, setError]);
  useEffect(() => { void reload(); }, [reload]);
  useEffect(() => onAppSignal((a) => { if (a.type === 'skills') void reload(); }), [reload]);
  return { items: enabled ? items : [], error, reload };
}

function Empty({ scope, onMarket }: { scope: SkillScope; onMarket: () => void }) {
  const s = useT().skills;
  return (
    <div className="skills-empty">
      <span className="skills-empty-art" aria-hidden="true">
        <span className="skill-tile peach lg back"><ISkill size={20} /></span>
        <span className="skill-tile blue lg front"><IStore size={20} /></span>
      </span>
      <div className="skills-empty-title">{scope === 'project' ? s.emptyProjectTitle : s.emptyGlobalTitle}</div>
      <p className="skills-empty-text">{scope === 'project' ? s.emptyProject : s.emptyGlobal}</p>
      <button className="btn primary sm" onClick={onMarket}><IStore size={13} /> {s.openMarket}</button>
    </div>
  );
}

function InstalledList({ items, scope, project, onChanged, onMarket }: {
  items: InstalledSkill[] | null; scope: SkillScope; project?: string; onChanged: () => void; onMarket: () => void;
}) {
  const editors = useEditors(scope === 'project' ? project : undefined, 'skill');
  const s = useT().skills;
  const [busy, setBusy] = useState('');
  const [error, setError] = useState('');

  const remove = async (name: string) => {
    if (!confirm(s.removeConfirm(name))) return;
    setBusy(name);
    setError('');
    try {
      await skillsApi.remove(name, scope, project);
      onChanged();
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusy('');
    }
  };

  if (!items) return <div className="skill-rows">{[0, 1].map((i) => <div key={i} className="skill-row skeleton" />)}</div>;
  if (!items.length) return <Empty scope={scope} onMarket={onMarket} />;
  return (
    <>
      {error && <div className="agent-error" role="alert">{error}</div>}
      <div className="skill-rows">
        {items.map((k) => (
          <div key={k.name} className="skill-row">
            <Tile id={k.name} />
            <div className="skill-row-main">
              <div className="skill-row-name">{k.name}</div>
              {k.description && <div className="skill-row-desc">{k.description}</div>}
              <div className="skill-metas">
                {k.source?.id.startsWith('local:')
                  ? <Meta icon={<ILaptop size={12} />}>{s.fromDisk}</Meta>
                  : k.source
                  ? <Meta icon={<IStore size={12} />} title={k.source.version}>{s.fromMarket(shortVersion(k.source.version))}</Meta>
                  : <Meta icon={<IBox size={12} />}>{s.bundled}</Meta>}
                <Meta icon={scope === 'project' ? <IFolder size={12} /> : <IGlobe size={12} />}>{scope === 'project' ? s.inProject : s.inGlobal}</Meta>
              </div>
            </div>
            {project && scope === 'project' && <EditorBadge path={project} kind="skill" target={k.name} title={k.name} known={editors} />}
            <button className="btn ghost sm skill-remove" disabled={busy === k.name} onClick={() => remove(k.name)}>
              <ITrash size={13} /> {s.remove}
            </button>
          </div>
        ))}
      </div>
    </>
  );
}

function AddFolder({ scope, project, onAdded }: { scope: SkillScope; project?: string; onAdded: () => void }) {
  const s = useT().skills;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [note, setNote] = useState('');
  useEffect(() => { if (!note) return; const h = setTimeout(() => setNote(''), 5000); return () => clearTimeout(h); }, [note]);
  const pick = async () => {
    const from = await open({ directory: true, title: s.addFolderTitle }).catch(() => null);
    if (typeof from !== 'string') return;
    setBusy(true); setError(''); setNote('');
    try {
      const added = await skillsApi.import(from, scope, project);
      setNote(s.added(added.map((k) => k.name).join(', ')));
      onAdded();
    } catch (e) {
      setError(errText(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <>
      <div className="skills-add">
        <button className="btn primary sm" disabled={busy} title={s.addFolderTitle} onClick={() => void pick()}>
          {busy ? <span className="spinner sm" /> : <IPlus size={13} />} {s.addFolder}
        </button>
        {note && <span className="muted skills-add-note">{note}</span>}
      </div>
      {error && <div className="agent-error" role="alert">{error}</div>}
    </>
  );
}

function MarketCard({ m, project, globals, locals, busy, onInstall, typeName }: {
  m: MarketSkill; project?: string; globals: InstalledSkill[] | null; locals: InstalledSkill[] | null;
  busy: string; onInstall: (m: MarketSkill, scope: SkillScope) => void; typeName: (id: string) => string;
}) {
  const s = useT().skills;

  const have = (list: InstalledSkill[] | null) => {
    const hit = list?.find((k) => k.name === m.id);
    return hit ? hit.source?.version ?? '' : null;
  };

  const action = (scope: SkillScope) => {
    const current = have(scope === 'global' ? globals : locals);
    const where = scope === 'project' ? s.inProject : s.inGlobal;
    const icon = scope === 'project' ? <IFolder size={13} /> : <IGlobe size={13} />;
    if (current === m.version) {
      return <span key={scope} className="skill-done"><ICheck size={12} /> {where}</span>;
    }
    const working = busy === `${scope}:${m.id}`;
    return (
      <button key={scope} className={`btn sm ${current === null ? 'soft' : ''}`} disabled={!!busy} onClick={() => onInstall(m, scope)}>
        {working ? <span className="spinner sm" /> : current === null ? icon : <IRefresh size={13} />}
        {working ? s.installing : current === null ? (scope === 'project' ? s.addProject : s.addGlobal) : `${s.update} · ${where}`}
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
      <div className="skill-for">
        <span className="skill-for-label">{s.forTypes}</span>
        {m.docTypes?.length
          ? m.docTypes.map((d) => <span key={d} className="skill-for-chip">{typeName(d)}</span>)
          : <span className="skill-for-chip any">{s.anyType}</span>}
      </div>
      {m.tags.length > 0 && (
        <div className="skill-tags">{m.tags.map((g) => <span key={g} className="skill-tag"><ITag size={11} />{g}</span>)}</div>
      )}
      <div className="skill-metas">
        <Meta icon={<IVersion size={12} />} title={m.version}>{shortVersion(m.version)}</Meta>
        <Meta icon={<IBox size={12} />}>{fmtSize(m.size)}</Meta>
        <Meta icon={<IFiles size={12} />}>{s.files(m.files)}</Meta>
        <Meta icon={<IGlobe size={12} />} title={s.languages}>{m.languages?.length ? m.languages.map((l) => l.toUpperCase()).join(' · ') : s.anyLanguage}</Meta>
      </div>
      <footer className="skill-card-foot">
        {project && action('project')}
        {action('global')}
      </footer>
    </article>
  );
}

function Market({ project, docTypes, globals, locals, onInstalled }: {
  project?: string; docTypes?: string[]; globals: InstalledSkill[] | null; locals: InstalledSkill[] | null; onInstalled: (scope: SkillScope) => void;
}) {
  const s = useT().skills;
  const { lang } = useSettings();
  const allTypes = useDocTypes();
  const typeName = (id: string) => docLabel(allTypes.find((d) => d.id === id), lang, id);
  const allowed = project ? docTypes ?? [] : allTypes.map((d) => d.id);
  const [filter, setFilter] = useKept(`skills:market:filter:${project ?? ''}`, '');
  const [query, setQuery] = useKept('skills:market:query', '');
  const [items, setItems] = useKept<MarketSkill[] | null>('skills:market:items', null);
  const [loaded, setLoaded] = useKept('skills:market:loaded', '');
  const [error, setError] = useKept('skills:market:error', '');
  const [busy, setBusy] = useKept('skills:market:busy', '');
  const [actionError, setActionError] = useKept('skills:market:action-error', '');

  const load = useCallback(async (q: string) => {
    setError('');
    try {
      setItems(await skillsApi.market(q));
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

  const install = async (m: MarketSkill, scope: SkillScope) => {
    setBusy(`${scope}:${m.id}`);
    setActionError('');
    try {
      await skillsApi.install(m.id, scope, project);
      onInstalled(scope);
    } catch (e) {
      setActionError(`${m.title}: ${errText(e)}`);
    } finally {
      setBusy('');
    }
  };

  const wanted = filter ? [filter] : project ? allowed : [];
  const visible = items?.filter((m) => fitsDocTypes(m.docTypes, wanted)) ?? null;
  const chips = project ? (allowed.length > 1 ? allowed : []) : allowed;

  return (
    <>
      {(chips.length > 0 || project) && (
        <div className="skills-filter" role="tablist" aria-label={s.forTypes}>
          <button role="tab" aria-selected={!filter} className={`skills-chip ${!filter ? 'on' : ''}`} onClick={() => setFilter('')}>
            {project ? s.fitsProject : s.filterAll}
          </button>
          {chips.map((d) => (
            <button key={d} role="tab" aria-selected={filter === d} className={`skills-chip ${filter === d ? 'on' : ''}`} onClick={() => setFilter(d)}>{typeName(d)}</button>
          ))}
        </div>
      )}
      <div className="skills-bar">
        <label className="prefs-search skills-search">
          <ISearch size={14} />
          <input value={query} onChange={(e) => setQuery(e.target.value)} placeholder={s.search} aria-label={s.search} />
        </label>
        {visible && !error && <span className="skills-found"><IStore size={13} /> {s.results(visible.length)}</span>}
      </div>
      {actionError && <div className="agent-error" role="alert">{actionError}</div>}
      {visible === null ? (
        <div className="skill-cards">{[0, 1, 2, 3].map((i) => <div key={i} className="skill-card skeleton" />)}</div>
      ) : error ? (
        <div className="skills-empty">
          <span className="skill-tile peach lg" aria-hidden="true"><IStore size={20} /></span>
          <div className="skills-empty-title">{s.marketError}</div>
          <p className="skills-empty-text">{error}</p>
          <button className="btn sm" onClick={() => load(query.trim())}><IRefresh size={13} /> {s.retry}</button>
        </div>
      ) : !visible.length ? (
        <div className="skills-empty">
          <span className="skill-tile blue lg" aria-hidden="true"><ISearch size={18} /></span>
          <div className="skills-empty-title">{s.marketEmpty}</div>
        </div>
      ) : (
        <div className="skill-cards">
          {visible.map((m) => (
            <MarketCard key={m.id} m={m} project={project} globals={globals} locals={locals} busy={busy} onInstall={install} typeName={typeName} />
          ))}
        </div>
      )}
    </>
  );
}

export default function SkillsManager({ project, docTypes, onOpenGlobal }: { project?: string; docTypes?: string[]; onOpenGlobal?: () => void }) {
  const dict = useT();
  const s = dict.skills;
  const [tab, setTab] = useKept<Tab>(`skills:tab:${project ?? ''}`, project ? 'project' : 'global');
  const globals = useInstalled('global');
  const locals = useInstalled('project', project);

  const tabs = useMemo<{ id: Tab; label: string; icon: ReactNode; count?: number }[]>(() => [
    ...(project ? [{ id: 'project' as Tab, label: s.tabProject, icon: <IFolder size={14} />, count: locals.items?.length }] : []),
    { id: 'global', label: project ? s.tabGlobal : s.tabInstalled, icon: <IGlobe size={14} />, count: globals.items?.length },
    { id: 'market', label: s.tabMarket, icon: <IStore size={14} /> },
  ], [project, s, locals.items, globals.items]);

  const reload = (scope: SkillScope) => void (scope === 'global' ? globals.reload() : locals.reload());
  const toMarket = () => setTab('market');
  const scope: SkillScope = tab === 'project' ? 'project' : 'global';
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
        {tab !== 'market' && <HelpTip label={dict.common.help}>{scope === 'project' ? s.projectHint : s.globalHint}</HelpTip>}
      </div>

      {tab !== 'market' && (
        <>
          <AddFolder scope={scope} project={project} onAdded={() => reload(scope)} />
          {scope === 'global' && project && onOpenGlobal && (
            <div className="skills-manage"><button className="btn ghost sm" onClick={onOpenGlobal}><IGlobe size={13} /> {s.manageGlobal}</button></div>
          )}
          {state.error && <div className="agent-error" role="alert">{state.error}</div>}
          <InstalledList items={state.items} scope={scope} project={project} onChanged={() => reload(scope)} onMarket={toMarket} />
        </>
      )}
      {tab === 'market' && <Market project={project} docTypes={docTypes} globals={globals.items} locals={locals.items} onInstalled={reload} />}
    </div>
  );
}
