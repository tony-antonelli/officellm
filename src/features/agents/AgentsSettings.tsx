import { useEffect, useState } from 'react';
import { agentDescription, agentName, deleteAgent, isDefaultWriter, loadAgents, resetAgent, saveAgent, useAgents } from '../../shared/agents';
import { useT, type Dict } from '../../shared/i18n';
import { llmName, usableLlms } from '../../shared/llm';
import type { Agent, AgentDraft, Llm } from '../../shared/types';
import { ICheck, IClose, ICpu, IEdit, IInfo, IList, IPen, IPlus, IRestore, ISkill, ISpark, ITrash, IUser } from '../../shared/ui/Icons';
import { LlmIcon } from '../../shared/ui/LlmIcon';

const EMPTY: AgentDraft = { id: null, name: '', description: '', runtime: null, instructions: '', skills: [] };

const toDraft = (a: Agent, t: Dict): AgentDraft => ({
  id: a.id, name: agentName(a, t), description: agentDescription(a, t), runtime: a.runtime, instructions: a.instructions, skills: a.skills,
});

const errText = (e: unknown) => String((e as { message?: string })?.message ?? e);

function AgentForm({ initial, llms, onDone }: { initial: AgentDraft; llms: Llm[]; onDone: () => void }) {
  const t = useT();
  const a = t.agents;
  const [d, setD] = useState(initial);
  const [skills, setSkills] = useState(initial.skills.join(', '));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const runtimes = usableLlms(llms);
  const unknownRuntime = d.runtime && !runtimes.some((l) => l.id === d.runtime);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError('');
    try {
      await saveAgent({ ...d, skills: skills.split(',').map((s) => s.trim()).filter(Boolean) });
      onDone();
    } catch (err) {
      setError(errText(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <form className="agent-form" onSubmit={submit}>
      <div className="agent-form-title">{d.id ? <IEdit size={14} /> : <IPlus size={14} />} {d.id ? a.editTitle : a.newTitle}</div>
      <label className="field">
        <span><IUser size={13} /> {a.name}</span>
        <input autoFocus value={d.name} placeholder={a.namePlaceholder} onChange={(e) => setD({ ...d, name: e.target.value })} />
      </label>
      <label className="field">
        <span><IInfo size={13} /> {a.description}</span>
        <input value={d.description} placeholder={a.descriptionPlaceholder} onChange={(e) => setD({ ...d, description: e.target.value })} />
      </label>
      <label className="field">
        <span><ICpu size={13} /> {a.runtime}</span>
        <select className="agent-runtime" value={d.runtime ?? ''} onChange={(e) => setD({ ...d, runtime: e.target.value || null })}>
          <option value="">{a.anyRuntime}</option>
          {runtimes.map((l) => <option key={l.id} value={l.id}>{l.name}</option>)}
          {unknownRuntime && <option value={d.runtime!}>{llmName(d.runtime!, llms)}</option>}
        </select>
      </label>
      <label className="field">
        <span><IPen size={13} /> {a.instructions}</span>
        <textarea rows={5} value={d.instructions} placeholder={a.instructionsPlaceholder} onChange={(e) => setD({ ...d, instructions: e.target.value })} />
      </label>
      <label className="field">
        <span><ISkill size={13} /> {a.skills}</span>
        <input value={skills} placeholder={a.skillsPlaceholder} onChange={(e) => setSkills(e.target.value)} />
      </label>
      {error && <div className="agent-error" role="alert">{error}</div>}
      <div className="agent-form-foot">
        <button type="button" className="btn ghost" disabled={busy} onClick={onDone}><IClose size={12} /> {t.common.cancel}</button>
        <button type="submit" className="btn primary" disabled={busy || !d.name.trim()}>{busy ? <span className="spinner sm" /> : <ICheck size={13} />} {busy ? a.saving : a.save}</button>
      </div>
    </form>
  );
}

export default function AgentsSettings({ llms }: { llms: Llm[] }) {
  const t = useT();
  const a = t.agents;
  const { list } = useAgents();
  const [editing, setEditing] = useState<AgentDraft | null>(null);
  const [error, setError] = useState('');

  useEffect(() => { loadAgents(); }, []);

  const reset = async (agent: Agent) => {
    if (!confirm(a.resetConfirm(agentName(agent, t)))) return;
    setError('');
    try { await resetAgent(agent.id); } catch (e) { setError(errText(e)); }
  };

  const remove = async (agent: Agent) => {
    if (!confirm(a.removeConfirm(agent.name))) return;
    setError('');
    try { await deleteAgent(agent.id); } catch (e) { setError(errText(e)); }
  };

  return (
    <>
      <div className="agents-head">
        <p className="agents-hint">{a.hint}</p>
        {!editing && <button className="btn primary sm" onClick={() => setEditing(EMPTY)}><IPlus size={12} /> {a.add}</button>}
      </div>
      <div className="agent-list">
        {list.map((agent) => editing?.id === agent.id ? (
          <AgentForm key={agent.id} initial={editing} llms={llms} onDone={() => setEditing(null)} />
        ) : (
          <div key={agent.id} className="agent-row">
            <span className={`agent-badge ${agent.builtin ? 'builtin' : ''}`} aria-hidden="true">
              {agent.builtin ? <ISpark size={16} /> : agentName(agent, t).trim().charAt(0).toUpperCase()}
            </span>
            <div className="agent-main">
              <div className="agent-name">
                {agentName(agent, t)}
                {agent.builtin && <span className="agent-tag">{isDefaultWriter(agent) ? a.builtin : a.customized}</span>}
              </div>
              {agentDescription(agent, t) && <div className="agent-desc">{agentDescription(agent, t)}</div>}
              <div className="skill-metas">
                <span className="skill-meta">{agent.runtime ? <LlmIcon id={agent.runtime} size={12} /> : <ICpu size={12} />}<span>{agent.runtime ? llmName(agent.runtime, llms) : a.anyLlm}</span></span>
                <span className="skill-meta"><ISkill size={12} /><span>{a.skillCount(agent.skills.length)}</span></span>
                {agent.instructions.trim() && <span className="skill-meta"><IList size={12} /><span>{a.instructions}</span></span>}
              </div>
            </div>
            <div className="agent-actions">
              <button className="btn ghost sm" disabled={!!editing} onClick={() => setEditing(toDraft(agent, t))}><IEdit size={13} /> {a.edit}</button>
              {agent.builtin
                ? !isDefaultWriter(agent) && <button className="btn ghost sm" title={a.reset} disabled={!!editing} onClick={() => reset(agent)}><IRestore size={13} /> {a.resetShort}</button>
                : <button className="btn ghost sm danger-text" disabled={!!editing} onClick={() => remove(agent)}><ITrash size={13} /> {a.remove}</button>}
            </div>
          </div>
        ))}
        {editing && !editing.id && <AgentForm initial={editing} llms={llms} onDone={() => setEditing(null)} />}
      </div>
      {error && <div className="agent-error" role="alert">{error}</div>}
    </>
  );
}
