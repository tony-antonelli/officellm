import { useEffect, useMemo, useState, type ReactNode } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import appMark from '../../assets/app-mark.png';
import { projectsApi } from '../../shared/api/client';
import { docHint, docIcon, docLabel, useDocTypes } from '../../shared/docTypes';
import { queuePrompt } from '../../shared/pendingPrompt';
import { LlmIcon } from '../../shared/ui/LlmIcon';
import { useT } from '../../shared/i18n';
import type { Llm, Recent, Template } from '../../shared/types';
import { IArrowRight, ICheck, IClose, IDoc, IFolder, IPlus, ISheet, ISlides } from '../../shared/ui/Icons';
import Select from '../../shared/ui/Select';
import TemplateCard from './TemplateCard';
import { getSettings, useSettings } from '../../shared/settings';

const STEPS = ['type', 'origin', 'template', 'details'] as const;
type Step = (typeof STEPS)[number];

const RadioMark = ({ on }: { on: boolean }) => <span className={`st-radio ${on ? 'on' : ''}`} aria-hidden="true" />;

function Option({ on, icon, title, sub, tags, onClick }: {
  on: boolean; icon: ReactNode; title: string; sub?: string; tags?: string[]; onClick: () => void;
}) {
  return (
    <button role="radio" aria-checked={on} className={`ob-option ${on ? 'on' : ''}`} onClick={onClick}>
      <span className="ob-option-ic">{icon}</span>
      <span className="ob-option-main">
        <span className="ob-option-title">{title}</span>
        {sub && <span className="ob-option-sub">{sub}</span>}
        {tags && tags.length > 0 && <span className="np-tags">{tags.map((g) => <span key={g} className="np-tag">{g}</span>)}</span>}
      </span>
      <RadioMark on={on} />
    </button>
  );
}

function Loading({ text }: { text: string }) {
  return (
    <div className="ob-option static">
      <span className="ob-option-ic"><span className="spinner sm" /></span>
      <span className="ob-option-main"><span className="ob-option-title">{text}</span></span>
    </div>
  );
}

export default function NewProjectDialog({ kind, llms, onClose, onCreated }: {
  kind: string; llms: Llm[]; onClose: () => void; onCreated: (path: string) => void;
}) {
  const t = useT();
  const f = t.newFlow;
  const { lang } = useSettings();
  const slides = kind === 'slides' || kind === 'reels';
  const sheets = kind === 'sheets';
  const prompted = slides || sheets;
  const allTypes = useDocTypes();
  const types = allTypes.filter((d) => d.kind === kind);
  const [step, setStep] = useState<Step>(kind === 'reels' ? 'template' : 'type');
  const [docType, setDocType] = useState('');
  const [templates, setTemplates] = useState<Template[] | null>(null);
  const [template, setTemplate] = useState('');
  const [showAll, setShowAll] = useState(false);
  const [name, setName] = useState('');
  const usable = llms.filter((l) => l.supported);
  const [llm, setLlm] = useState(() => {
    const ok = llms.filter((l) => l.available && l.supported);
    return (ok.find((l) => l.id === getSettings().llm) ?? ok[0])?.id || 'claude';
  });
  const [parent, setParent] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [brief, setBrief] = useState('');
  const [about, setAbout] = useState('');
  const [docs, setDocs] = useState<Recent[]>([]);
  const [from, setFrom] = useState('');
  const [origin, setOrigin] = useState<'new' | 'word'>('new');
  const [word, setWord] = useState('');
  const steps = STEPS.filter((s) => !(kind === 'reels' && s === 'type') && !(prompted && s === 'origin') && !(!prompted && origin === 'word' && s === 'template'));
  const base = (p: string) => p.split(/[\\/]/).pop() || p;

  const loadTemplates = () => {
    setTemplates(null);
    projectsApi.listTemplates().then((all) => setTemplates(all.filter((x) => !x.kind || x.kind === kind))).catch(() => setTemplates([]));
  };
  useEffect(() => {
    loadTemplates();
    projectsApi.defaultParentDir().then(setParent);
    if (slides) projectsApi.listRecent().then((r) => setDocs(r.filter((x) => x.exists && (x.kind || 'docs') === 'docs'))).catch(() => {});
  }, []);
  useEffect(() => { if (!docType && types[0]) setDocType(types[0].id); }, [types.length]);
  useEffect(() => {
    if (!llms.find((l) => l.id === llm && l.available)) {
      const ok = llms.filter((l) => l.available && l.supported);
      const a = ok.find((l) => l.id === getSettings().llm) ?? ok[0];
      if (a) setLlm(a.id);
    }
  }, [llms]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape' && !busy) onClose(); };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [busy]);

  const fitting = useMemo(() => (templates ?? []).filter((x) => !x.docTypes?.length || x.docTypes.includes(docType)), [templates, docType]);
  const none = templates !== null && templates.length > 0 && fitting.length === 0;
  const shown = showAll || none ? templates ?? [] : fitting;
  useEffect(() => {
    if (templates && !shown.some((x) => x.id === template)) setTemplate(shown[0]?.id || '');
  }, [templates, docType, showAll]);

  const typeName = (id: string) => docLabel(allTypes.find((d) => d.id === id), lang, id);
  const index = steps.indexOf(step);
  const label = (s: Step) => (s === 'type' ? f.stepType : s === 'origin' ? f.stepOrigin : s === 'template' ? f.stepTemplate : f.stepDetails);
  const pickWord = async () => {
    const p = await open({ title: f.originPick, multiple: false, filters: [{ name: f.wordFilter, extensions: ['docx'] }] });
    if (!p || Array.isArray(p)) return false;
    setWord(p);
    setOrigin('word');
    if (!name.trim()) setName(base(p).replace(/\.docx$/i, ''));
    return true;
  };
  const title = kind === 'reels' ? t.newProject.titleReels : sheets ? t.newProject.titleSheets : slides ? t.newProject.titleSlides : t.newProject.title;

  const pick = async () => {
    const d = await open({ directory: true, title: t.newProject.chooseTitle, defaultPath: parent });
    if (d && !Array.isArray(d)) setParent(d);
  };
  const ready = !!name.trim() && !!template && !busy && !!llms.find((l) => l.id === llm && l.available);
  const create = async () => {
    if (!ready) return;
    setBusy(true); setError('');
    try {
      const r = await projectsApi.create({ name, parent, llm, template, kind, docType, description: (prompted ? brief : about).trim() });
      if (from) await projectsApi.apply(r.path, { op: 'addTruth', paths: [from], description: '' }).catch(() => {});
      if (!prompted && origin === 'word' && word) {
        const done = await projectsApi.importWord(r.path, word);
        await projectsApi.apply(r.path, { op: 'addTruth', paths: [word], description: '' }).catch(() => {});
        queuePrompt(r.path, f.convertPrompt(base(word), done.file, done.checks));
      }
      if (prompted) queuePrompt(r.path, brief);
      onCreated(r.path);
    } catch (e) { setError(String(e)); setBusy(false); }
  };
  const chosen = llms.find((l) => l.id === llm);

  return (
    <div className="np-overlay" role="dialog" aria-modal="true" aria-label={title}>
      <div className={`ob np np-${kind === 'reels' ? 'reels' : slides ? 'slides' : 'docs'}`}>
        <div className="ob-drag" data-tauri-drag-region />
        <div className="ob-shell">
          <aside className="ob-rail">
            <div className="ob-rail-panel">
              <div className="ob-dots dark" />
              <header className="ob-rail-head">
                <span className="ob-wordmark"><img src={appMark} alt="" width={20} height={20} />{title}</span>
                <button className="ob-icon-btn" onClick={onClose} disabled={busy} aria-label={f.close} title={f.close}><IClose size={15} /></button>
              </header>
              <ol className="ob-stepper" aria-label={title}>
                {steps.map((s, i) => {
                  const done = i < index;
                  const current = i === index;
                  const picked = s === 'type' ? typeName(docType) : s === 'origin' ? (origin === 'word' && word ? base(word) : f.originNew) : s === 'template' ? templates?.find((x) => x.id === template)?.name : '';
                  return (
                    <li key={s} className={`${done ? 'done' : ''} ${current ? 'current' : ''}`} aria-current={current ? 'step' : undefined}>
                      <button disabled={!done || busy} onClick={() => setStep(s)}>
                        <span className="ob-step-dot">{done ? <ICheck size={10} /> : current ? <span /> : null}</span>
                        <span className="ob-step-label">{label(s)}{done && picked && <em className="np-picked">{picked}</em>}</span>
                      </button>
                    </li>
                  );
                })}
              </ol>
              <footer className="ob-rail-foot">{f.tips}</footer>
            </div>
          </aside>
          <main className="ob-main">
            <div className={`ob-column ${slides && step === 'template' ? 'wide' : ''}`}>
              <div className="ob-step" key={step}>
                {step === 'type' && (
                  <>
                    <div className="ob-heading"><h1>{sheets ? f.typeTitleSheets : f.typeTitle(slides)}</h1><p>{f.typeSub}</p></div>
                    <div className="ob-options" role="radiogroup" aria-label={f.stepType}>
                      {types.length === 0 && <Loading text={f.loading} />}
                      {types.map((d) => (
                        <Option key={d.id} on={docType === d.id} icon={docIcon(d, 17)} title={docLabel(d, lang)} sub={docHint(d, lang)} onClick={() => setDocType(d.id)} />
                      ))}
                    </div>
                    <div className="ob-foot">
                      <button className="btn primary lg" disabled={!docType} onClick={() => setStep(prompted ? 'template' : 'origin')}>{f.next} <IArrowRight size={14} /></button>
                    </div>
                  </>
                )}

                {step === 'origin' && (
                  <>
                    <div className="ob-heading"><h1>{f.originTitle}</h1><p>{f.originSub}</p></div>
                    <div className="ob-options" role="radiogroup" aria-label={f.stepOrigin}>
                      <Option on={origin === 'new'} icon={<IPlus size={17} />} title={f.originNew} sub={f.originNewSub} onClick={() => setOrigin('new')} />
                      <Option
                        on={origin === 'word'} icon={<IDoc size={17} />} title={f.originWord}
                        sub={word ? f.originPicked(base(word)) : f.originWordSub}
                        onClick={() => { if (word) setOrigin('word'); else void pickWord(); }}
                      />
                    </div>
                    {origin === 'word' && word && (
                      <button className="np-more" onClick={() => void pickWord()}>{f.originChange}</button>
                    )}
                    <div className="ob-foot">
                      <button className="btn primary lg" disabled={origin === 'word' && !word}
                        onClick={async () => { if (origin === 'word' && !word && !(await pickWord())) return; setStep(origin === 'word' ? 'details' : 'template'); }}>
                        {origin === 'word' && !word ? f.originPick : f.next} <IArrowRight size={14} />
                      </button>
                    </div>
                  </>
                )}

                {step === 'template' && (
                  <>
                    <div className="ob-heading"><h1>{f.templateTitle}</h1><p>{none ? f.noTemplates : f.templateSub}</p></div>
                    {slides && templates !== null ? (
                      <div className={`np-gallery ${kind === 'reels' ? 'reels' : ''}`} role="radiogroup" aria-label={f.stepTemplate}>
                        {shown.map((tp) => (
                          <TemplateCard key={tp.id} tp={tp} on={template === tp.id} title={f.previewTitle} onClick={() => setTemplate(tp.id)} />
                        ))}
                      </div>
                    ) : (
                    <div className="ob-options" role="radiogroup" aria-label={f.stepTemplate}>
                      {templates === null && <Loading text={f.loading} />}
                      {shown.map((tp) => (
                        <Option
                          key={tp.id} on={template === tp.id} icon={sheets ? <ISheet size={17} /> : slides ? <ISlides size={17} /> : <IDoc size={17} />}
                          title={tp.name} sub={tp.description} tags={(tp.docTypes ?? []).map(typeName)}
                          onClick={() => setTemplate(tp.id)}
                        />
                      ))}
                    </div>
                    )}
                    {templates !== null && templates.length === 0 && (
                      <div className="np-offline">
                        <span>{f.templatesOffline}</span>
                        <button className="btn soft" onClick={loadTemplates}>{f.templatesRetry}</button>
                      </div>
                    )}
                    {!none && templates && fitting.length < templates.length && (
                      <button className="np-more" onClick={() => setShowAll((v) => !v)}>{showAll ? f.showFitting : f.showAll}</button>
                    )}
                    <div className={`ob-foot ${slides && templates !== null ? 'float' : ''}`}>
                      <button className="btn primary lg" disabled={!template} onClick={() => setStep('details')}>{f.next} <IArrowRight size={14} /></button>
                    </div>
                  </>
                )}

                {step === 'details' && (
                  <>
                    <div className="ob-heading"><h1>{f.detailsTitle}</h1><p>{f.detailsSub}</p></div>
                    <div className="np-form">
                      <label className="np-field">
                        <span>{t.newProject.name}</span>
                        <input className="ob-input" autoFocus value={name} onChange={(e) => setName(e.target.value)}
                          placeholder={kind === 'reels' ? t.newProject.namePlaceholderReels : sheets ? t.newProject.namePlaceholderSheets : slides ? t.newProject.namePlaceholderSlides : t.newProject.namePlaceholder}
                          onKeyDown={(e) => { if (e.key === 'Enter' && !prompted) void create(); }} />
                      </label>
                      {prompted && (
                        <label className="np-field">
                          <span>{kind === 'reels' ? t.newProject.briefReels : sheets ? t.newProject.briefSheets : t.newProject.brief}</span>
                          <textarea className="ob-input np-brief" rows={3} value={brief} onChange={(e) => setBrief(e.target.value)} placeholder={kind === 'reels' ? t.newProject.briefPlaceholderReels : sheets ? t.newProject.briefPlaceholderSheets : t.newProject.briefPlaceholder} />
                          <em>{kind === 'reels' ? t.newProject.briefHintReels : sheets ? t.newProject.briefHintSheets : t.newProject.briefHint}</em>
                        </label>
                      )}
                      {!prompted && (
                        <label className="np-field">
                          <span>{t.newProject.about}</span>
                          <textarea className="ob-input np-brief" rows={3} value={about} onChange={(e) => setAbout(e.target.value)} placeholder={t.newProject.aboutPlaceholder} />
                          <em>{t.newProject.aboutHint}</em>
                        </label>
                      )}
                      {slides && docs.length > 0 && (
                        <label className="np-field">
                          <span>{t.newProject.from}</span>
                          <Select className="ob-input" value={from} onChange={setFrom}
                            options={[{ value: '', label: t.newProject.fromNone }, ...docs.map((p) => ({ value: p.path, label: p.name }))]} />
                          {from && <em>{t.newProject.fromHint}</em>}
                        </label>
                      )}
                      <div className="np-field">
                        <span>{t.newProject.llm}</span>
                        <div className="np-llms" role="radiogroup" aria-label={t.newProject.llm}>
                          {usable.map((l) => (
                            <button key={l.id} role="radio" aria-checked={llm === l.id} disabled={!l.available} className={`np-llm ${llm === l.id ? 'on' : ''}`} onClick={() => setLlm(l.id)} title={l.available ? l.path : l.hint}>
                              <LlmIcon id={l.id} size={15} /> {l.name}
                            </button>
                          ))}
                        </div>
                        <em>{chosen && !chosen.available ? chosen.notice || chosen.hint : t.newProject.llmHint}</em>
                      </div>
                      <div className="np-field">
                        <span>{t.newProject.saveAt}</span>
                        <div className="np-path">
                          <code className="ellipsis">{parent}</code>
                          <button className="btn ghost sm" onClick={pick}><IFolder size={14} /> {t.newProject.choose}</button>
                        </div>
                      </div>
                    </div>
                    {error && <div className="banner err np-err">{error}</div>}
                    <div className="ob-foot">
                      <button className="btn primary lg" disabled={!ready} onClick={() => void create()}>
                        {busy ? t.newProject.creating : t.newProject.create}
                      </button>
                    </div>
                  </>
                )}
              </div>
            </div>
          </main>
        </div>
      </div>
    </div>
  );
}
