import { useEffect, useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { projectsApi } from '../../shared/api/client';
import { queuePrompt } from '../../shared/pendingPrompt';
import { LlmIcon } from '../../shared/ui/LlmIcon';
import { useT } from '../../shared/i18n';
import type { Llm, Recent, Template } from '../../shared/types';
import { IFolder } from '../../shared/ui/Icons';
import { getSettings } from '../../shared/settings';

export default function NewProjectDialog({ kind, llms, onClose, onCreated }: {
  kind: string; llms: Llm[]; onClose: () => void; onCreated: (path: string) => void;
}) {
  const t = useT();
  const [name, setName] = useState('');
  const [templates, setTemplates] = useState<Template[]>([]);
  const [template, setTemplate] = useState('');
  const usable = llms.filter((l) => l.supported);
  const [llm, setLlm] = useState(() => {
    const ok = llms.filter((l) => l.available && l.supported);
    return (ok.find((l) => l.id === getSettings().llm) ?? ok[0])?.id || 'claude';
  });
  const [parent, setParent] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const slides = kind === 'slides';
  const [brief, setBrief] = useState('');
  const [docs, setDocs] = useState<Recent[]>([]);
  const [from, setFrom] = useState('');

  useEffect(() => {
    projectsApi.listTemplates().then((all) => {
      const t = all.filter((x) => !x.kind || x.kind === kind); setTemplates(t); setTemplate((t.find((x) => x.id === 'bao-cao-chung') || t[0])?.id || ''); });
    projectsApi.defaultParentDir().then(setParent);
    if (slides) projectsApi.listRecent().then((r) => setDocs(r.filter((x) => x.exists && (x.kind || 'docs') === 'docs'))).catch(() => {});
  }, []);
  useEffect(() => { if (!llms.find((l) => l.id === llm && l.available)) { const ok = llms.filter((l) => l.available && l.supported); const a = ok.find((l) => l.id === getSettings().llm) ?? ok[0]; if (a) setLlm(a.id); } }, [llms]);

  const pick = async () => {
    const d = await open({ directory: true, title: t.newProject.chooseTitle, defaultPath: parent });
    if (d && !Array.isArray(d)) setParent(d);
  };
  const create = async () => {
    setBusy(true); setError('');
    try {
      const r = await projectsApi.create({ name, parent, llm, template, kind });
      if (from) await projectsApi.apply(r.path, { op: 'addTruth', paths: [from], description: '' }).catch(() => {});
      if (slides) queuePrompt(r.path, brief);
      onCreated(r.path);
    } catch (e) { setError(String(e)); setBusy(false); }
  };
  const chosen = llms.find((l) => l.id === llm);

  return (
    <div className="modal-back" onMouseDown={(e) => { if (e.target === e.currentTarget) onClose(); }}>
      <div className="modal" onKeyDown={(e) => { if (e.key === 'Escape') onClose(); }}>
        <div className="modal-head">
          <div className="modal-title">{slides ? t.newProject.titleSlides : t.newProject.title}</div>
          <div className="modal-sub">{slides ? t.newProject.subSlides : t.newProject.sub}</div>
        </div>
        <label className="field">
          <span>{t.newProject.name}</span>
          <input autoFocus value={name} onChange={(e) => setName(e.target.value)} placeholder={slides ? t.newProject.namePlaceholderSlides : t.newProject.namePlaceholder}
            onKeyDown={(e) => { if (e.key === 'Enter' && name.trim() && !busy) create(); }} />
        </label>

        {slides && (
          <label className="field">
            <span>{t.newProject.brief}</span>
            <textarea className="brief-input" rows={3} value={brief} onChange={(e) => setBrief(e.target.value)} placeholder={t.newProject.briefPlaceholder} />
            <div className="hint">{t.newProject.briefHint}</div>
          </label>
        )}

        {slides && docs.length > 0 && (
          <label className="field">
            <span>{t.newProject.from}</span>
            <select value={from} onChange={(e) => setFrom(e.target.value)}>
              <option value="">{t.newProject.fromNone}</option>
              {docs.map((p) => <option key={p.path} value={p.path}>{p.name}</option>)}
            </select>
            {from && <div className="hint">{t.newProject.fromHint}</div>}
          </label>
        )}

        <div className="field">
          <span>{t.newProject.template}</span>
          <div className="choice-grid">
            {templates.map((tp) => (
              <button key={tp.id} className={`choice ${template === tp.id ? 'on' : ''}`} onClick={() => setTemplate(tp.id)}>
                <div className="choice-name">{tp.name}</div>
                <div className="choice-desc">{tp.description}</div>
              </button>
            ))}
          </div>
        </div>

        <div className="field">
          <span>{t.newProject.llm}</span>
          <div className="choice-row">
            {usable.map((l) => (
              <button key={l.id} disabled={!l.available} className={`choice small ${llm === l.id ? 'on' : ''}`} onClick={() => setLlm(l.id)} title={l.available ? l.path : l.hint}>
                <div className="choice-name"><LlmIcon id={l.id} size={14} /> {l.name}</div>
                <div className="choice-desc">{l.available ? (l.version || t.newProject.installed) : t.newProject.notInstalled}</div>
              </button>
            ))}
          </div>
          {chosen && !chosen.available && <div className="hint">{chosen.hint}</div>}
          <div className="hint">{t.newProject.llmHint}</div>
        </div>

        <div className="field">
          <span>{t.newProject.saveAt}</span>
          <div className="path-row">
            <code className="ellipsis">{parent}</code>
            <button className="btn ghost" onClick={pick}><IFolder /> {t.newProject.choose}</button>
          </div>
        </div>

        {error && <div className="banner err">{error}</div>}
        <div className="modal-foot">
          <button className="btn ghost" onClick={onClose}>{t.common.cancel}</button>
          <button className="btn primary" disabled={!name.trim() || !template || busy || !llms.find((l) => l.id === llm && l.available)} onClick={create}>
            {busy ? t.newProject.creating : t.newProject.create}
          </button>
        </div>
      </div>
    </div>
  );
}
