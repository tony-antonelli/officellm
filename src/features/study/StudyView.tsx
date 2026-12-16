import { useEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { ask as confirm } from '@tauri-apps/plugin-dialog';
import { projectsApi } from '../../shared/api/client';
import { useT } from '../../shared/i18n';
import { useSettings } from '../../shared/settings';
import type { LearnSource, StudyItem } from '../../shared/types';
import { IArrowLeft, IArrowRight, ICheck, IClose, ICopy, IDoc, IHelp, IHistory, IList, IPlus, IRefresh, ISpark, ITag, ITrash, IVersion } from '../../shared/ui/Icons';
import { CitePopover, useCitations, type CiteHit } from '../chat/Citations';
import { customPrompt, STUDY_TOOLS, toolPrompt, type StudyTool } from '../chat/study';
import { hydrateStudy } from '../chat/studyWidgets';
import { useTabHold } from '../../shared/tabHold';
import { md } from '../chat/thread.js';

const PROMPTS_KEY = 'officellm.learnPrompts';
const CUSTOM = 'custom';
const POLL_MS = 2000;
const FRESH_MS = 1800;
const FIRE_MS = 600;
const GROUPS: [StudyTool[], 'materials' | 'practice' | 'explore'][] = [
  [['guide', 'brief', 'faq', 'timeline', 'glossary'], 'materials'],
  [['cards', 'quiz'], 'practice'],
  [['map'], 'explore'],
];
const ICONS: Record<string, (p: { size?: number }) => ReactNode> = {
  guide: IList, brief: IDoc, faq: IHelp, timeline: IHistory, glossary: ITag, cards: ICopy, quiz: ICheck, map: IVersion, [CUSTOM]: ISpark,
};

const loadPrompts = (fallback: string[]): string[] => {
  try {
    const v = JSON.parse(localStorage.getItem(PROMPTS_KEY) ?? 'null');
    return Array.isArray(v) && v.every((x) => typeof x === 'string') ? v : fallback;
  } catch {
    return fallback;
  }
};

const ToolIcon = ({ tool, size = 16 }: { tool: string; size?: number }) => {
  const Icon = ICONS[tool] ?? ISpark;
  return <Icon size={size} />;
};

export default function StudyView({ path, llm, item, onItem, onCite, onAsk }: {
  path: string;
  llm: string;
  item?: string;
  onItem: (id?: string) => void;
  onCite: (hit: CiteHit, external: boolean) => void;
  onAsk: (question: string) => void;
}) {
  const t = useT();
  const s = t.study;
  const [items, setItems] = useState<StudyItem[] | null>(null);
  const [error, setError] = useState('');
  const running = !!items?.some((i) => i.status === 'running');
  const [fresh, setFresh] = useState<Set<string>>(() => new Set());
  const before = useRef(new Map<string, string>());
  useEffect(() => {
    if (!items) return;
    const done = items.filter((i) => i.status === 'done' && before.current.get(i.id) === 'running').map((i) => i.id);
    before.current = new Map(items.map((i) => [i.id, i.status]));
    if (!done.length) return;
    setFresh((f) => new Set([...f, ...done]));
    const timer = window.setTimeout(() => setFresh((f) => new Set([...f].filter((id) => !done.includes(id)))), FRESH_MS);
    return () => window.clearTimeout(timer);
  }, [items]);

  const refresh = () => projectsApi.studyList(path).then(setItems).catch((e) => setError(String(e)));
  useEffect(() => { setItems(null); void refresh(); }, [path]);
  useEffect(() => {
    if (!running) return;
    const timer = window.setInterval(() => { void refresh(); }, POLL_MS);
    return () => window.clearInterval(timer);
  }, [running, path]);

  const create = async (req: { tool: string; title: string; source: string; prompt: string }) => {
    setError('');
    try {
      const made = await projectsApi.studyCreate(path, { ...req, llm });
      setItems((list) => [made, ...(list ?? [])]);
    } catch (e) {
      setError(String(e));
    }
  };
  const remove = async (i: StudyItem) => {
    if (!(await confirm(s.removeAsk(i.title), { kind: 'warning' }))) return;
    try {
      await projectsApi.studyDelete(path, i.id);
      setItems((list) => (list ?? []).filter((x) => x.id !== i.id));
      if (item === i.id) onItem(undefined);
    } catch (e) {
      setError(String(e));
    }
  };
  const remake = (i: StudyItem) => {
    void create({ tool: i.tool, title: i.title, source: i.source, prompt: i.prompt });
    void projectsApi.studyDelete(path, i.id).then(() => setItems((list) => (list ?? []).filter((x) => x.id !== i.id)));
  };

  const open = item ? items?.find((i) => i.id === item) : undefined;
  return (
    <div className="study-page">
      {error && <div className="banner err" onClick={() => setError('')}>{error}</div>}
      {open
        ? <StudyReader key={open.id} path={path} item={open} onBack={() => onItem(undefined)} onRemove={() => remove(open)} onRemake={() => { onItem(undefined); remake(open); }} onCite={onCite} onAsk={onAsk} />
        : <>
          {items?.length !== 0 && <section className="study-made">
            <h3>{s.made}</h3>
            {items === null
              ? <div className="study-muted"><span className="spinner sm" /></div>
              : (
                  <ul className="study-list">
                    {items.map((i, n) => (
                      <li key={i.id} className={`study-row ${i.status} ${fresh.has(i.id) ? 'fresh' : ''}`} style={{ '--d': `${Math.min(n, 8) * 40}ms` } as CSSProperties}>
                        <button type="button" className="study-row-main" disabled={i.status !== 'done'} onClick={() => onItem(i.id)}>
                          <span className="study-row-ic"><ToolIcon tool={i.tool} /></span>
                          <span className="study-row-text">
                            <b className="ellipsis">{i.title}</b>
                            <small className="ellipsis">
                              {i.status === 'running' ? s.preparing : i.status === 'failed' ? `${s.failed}${i.error ? ` · ${i.error}` : ''}` : new Date(i.created).toLocaleString()}
                            </small>
                          </span>
                          {i.status === 'running' && <span className="spinner sm" />}
                          {i.status === 'done' && <span className="study-row-go"><IArrowRight size={14} /></span>}
                        </button>
                        {i.status === 'running' && <span className="study-row-bar" aria-hidden="true" />}
                        {i.status === 'failed' && <button type="button" className="icon-btn sm" title={s.remake} onClick={() => remake(i)}><IRefresh /></button>}
                        <button type="button" className="icon-btn sm" title={s.remove} onClick={() => remove(i)}><ITrash /></button>
                      </li>
                    ))}
                  </ul>
              )}
          </section>}
          <StudyMaker path={path} onMake={create} />
        </>}
    </div>
  );
}

function StudyMaker({ path, onMake }: { path: string; onMake: (req: { tool: string; title: string; source: string; prompt: string }) => void }) {
  const t = useT();
  const s = t.study;
  const lang = useSettings().lang;
  const [sources, setSources] = useState<LearnSource[]>([]);
  const [source, setSource] = useState('');
  const [prompts, setPrompts] = useState<string[]>(() => loadPrompts(s.defaultPrompts));
  const [draft, setDraft] = useState('');
  useTabHold(!!draft.trim());
  const [fired, setFired] = useState('');

  useEffect(() => {
    let live = true;
    projectsApi.learnSources(path).then((l) => { if (live) setSources(l); }).catch(() => {});
    return () => { live = false; };
  }, [path]);

  const picked = sources.find((x) => x.path === source);
  const titled = (name: string) => (picked ? `${name} · ${picked.name}` : name);
  const save = (next: string[]) => {
    setPrompts(next);
    localStorage.setItem(PROMPTS_KEY, JSON.stringify(next));
  };
  const fire = (key: string) => {
    setFired(key);
    window.setTimeout(() => setFired((k) => (k === key ? '' : k)), FIRE_MS);
  };
  const runTool = (tool: StudyTool) => {
    fire(tool);
    onMake({ tool, title: titled(s.tools[tool]), source, prompt: toolPrompt(tool, lang, picked) });
  };
  const runCustom = (p: string) => onMake({ tool: CUSTOM, title: titled(p), source, prompt: customPrompt(p, lang, picked) });
  const add = () => {
    const p = draft.trim();
    if (!p) return;
    if (!prompts.includes(p)) save([...prompts, p]);
    setDraft('');
    runCustom(p);
  };

  return (
    <section className="study-make">
      <div className="study-make-head">
        <div>
          <h2>{s.makeTitle}</h2>
          <p>{s.makeSub}</p>
        </div>
        <label className="study-from">
          <span>{s.from}</span>
          <select value={source} onChange={(e) => setSource(e.target.value)}>
            <option value="">{s.whole}</option>
            {sources.map((x) => <option key={x.path} value={x.path}>{x.document ? `${x.name} · ${s.knowledge}` : x.name}</option>)}
          </select>
        </label>
      </div>
      {GROUPS.map(([tools, group], g) => (
        <div key={group} className="study-group">
          <h3>{s[group]}</h3>
          <div className="study-tiles">
            {tools.map((tool, n) => (
              <button key={tool} type="button" className={`study-tile ${group} ${fired === tool ? 'fired' : ''}`} style={{ '--d': `${(g * 3 + n) * 40}ms` } as CSSProperties} onClick={() => runTool(tool)}>
                <span className="study-tile-ic"><ToolIcon tool={tool} size={18} /></span>
                <b>{s.tools[tool]}</b>
                <small>{s.tips[tool]}</small>
              </button>
            ))}
          </div>
        </div>
      ))}
      <div className="study-group">
        <h3 title={s.customTip}>{s.custom}</h3>
        <div className="study-chips">
          {prompts.map((p) => (
            <span key={p} className="study-chip custom">
              <button type="button" title={s.customTip} onClick={() => runCustom(p)}><ISpark size={12} />{p}</button>
              <button type="button" className="study-chip-x" title={t.common.remove} onClick={() => save(prompts.filter((x) => x !== p))}><IClose size={10} /></button>
            </span>
          ))}
        </div>
        <div className="study-new">
          <input value={draft} placeholder={s.newPrompt} onChange={(e) => setDraft(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter' && !e.nativeEvent.isComposing) { e.preventDefault(); add(); } }} />
          <button type="button" className="btn sm" disabled={!draft.trim()} onClick={add}><IPlus size={12} />{s.savePrompt}</button>
        </div>
      </div>
    </section>
  );
}

function StudyReader({ path, item, onBack, onRemove, onRemake, onCite, onAsk }: {
  path: string;
  item: StudyItem;
  onBack: () => void;
  onRemove: () => void;
  onRemake: () => void;
  onCite: (hit: CiteHit, external: boolean) => void;
  onAsk: (question: string) => void;
}) {
  const t = useT();
  const s = t.study;
  const body = useRef<HTMLDivElement>(null);
  const cites = useCitations(path, body, (h) => onCite(h, false));
  const html = useMemo(() => md(item.text) as string, [item.text]);
  const ask = useRef(onAsk);
  ask.current = onAsk;
  const [broken, setBroken] = useState(false);

  useEffect(() => {
    const host = body.current;
    if (!host) return;
    hydrateStudy(host, (q) => ask.current(q));
    setBroken(!!host.querySelector('.study.pending'));
  }, [html]);

  return (
    <article className={`study-reader tool-${item.tool}`}>
      <header className="study-reader-head">
        <button type="button" className="btn sm ghost" onClick={onBack}><IArrowLeft size={14} />{s.back}</button>
        <span className="study-reader-title">
          <ToolIcon tool={item.tool} />
          <b className="ellipsis">{item.title}</b>
        </span>
        <span className="study-reader-meta">{new Date(item.created).toLocaleString()}</span>
        <button type="button" className="icon-btn sm" title={s.remake} onClick={onRemake}><IRefresh /></button>
        <button type="button" className="icon-btn sm" title={s.remove} onClick={onRemove}><ITrash /></button>
      </header>
      {broken && <div className="banner err">{s.unreadable}</div>}
      <div ref={body} className="study-doc md" dangerouslySetInnerHTML={{ __html: html }} />
      <CitePopover open={cites.open} onClose={cites.close} onOpen={(h) => onCite(h, true)} />
    </article>
  );
}
