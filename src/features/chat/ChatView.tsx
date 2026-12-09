import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { filesApi, agentsApi, type AgentCommand } from '../../shared/api/client';
import { fmtSize, toBase64 } from '../../shared/format';
import { useT } from '../../shared/i18n';
import { agentName, findAgent, useAgents, WRITER } from '../../shared/agents';
import { llmName, usableLlms } from '../../shared/llm';
import { LlmIcon } from '../../shared/ui/LlmIcon';
import { useRetained } from '../../shared/retained';
import { saveOptions, useTurnOptions } from '../../shared/turnOptions';
import { providerOf, useApiProviders } from '../runtimes/ApiSetup';
import { ProviderIcon } from '../../shared/ui/ProviderIcon';
import type { Access, Conversation, FileRef, Llm, TurnOptions } from '../../shared/types';
import Pick from './Pick';
import SuggestionBar from './SuggestionBar';
import { CitePopover, useCitations, type CiteHit } from './Citations';
import { useLearnQuestions } from './useLearnQuestions';
import { withTutor } from './study';
import { hydrateStudy } from './studyWidgets';
import { IBolt, IBrain, IClose, IEdit, IFile, IList, IPlus, IShield, ISpark, IUser } from '../../shared/ui/Icons';
import { filesToAttachments, packMessage, reelWhere, sheetWhere, slideWhere, whereText, type Attachment, type Display } from './attachments';

const ACCESS_ICON: Record<Access, ReactNode> = {
  plan: <IList size={14} />, edit: <IEdit size={14} />, auto: <IShield size={14} />, full: <IBolt size={14} />,
};

export type SendFn = (prompt: string, display: Display, files: FileRef[], options?: TurnOptions) => void;

export default function ChatView(props: {
  path: string;
  slides?: boolean;
  reels?: boolean;
  conv: Conversation | null;
  draftLlm: string;
  setDraftLlm: (id: string) => void;
  agentId: string;
  setDraftAgent: (id: string) => void;
  llms: Llm[];
  mount: (scroller: HTMLDivElement) => void;
  running: boolean;
  waiting: boolean;
  attachments: Attachment[];
  setAttachments: (f: (a: Attachment[]) => Attachment[]) => void;
  onSend: SendFn;
  onStop: () => void;
  bare?: boolean;
  readOnly?: string;
  learn?: boolean;
  onCite?: (hit: CiteHit, external: boolean) => void;
}) {
  const { conv, attachments, setAttachments } = props;
  const t = useT();
  const scroller = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const [text, setText] = useRetained(`chat-text:${props.path}`, '');
  const learn = !!props.learn;
  const questions = useLearnQuestions(props.path, learn && !conv);
  const cites = useCitations(props.path, scroller, (h) => props.onCite?.(h, false));
  const [tutor, setTutor] = useRetained(`learn-tutor:${props.path}`, false);
  const quick = (prompt: string, label: string) => {
    if (props.readOnly || props.running) return;
    props.onSend(prompt, { text: label, attachments: [], images: [] }, [], turn.opts);
  };
  const quickRef = useRef(quick);
  quickRef.current = quick;
  useEffect(() => {
    const host = scroller.current;
    if (!host) return;
    const ask = (q: string) => quickRef.current(withTutor(q, learn && tutor), q);
    const run = () => hydrateStudy(host, (q) => ask(q));
    const watch = new MutationObserver(run);
    watch.observe(host, { childList: true, subtree: true });
    run();
    return () => watch.disconnect();
  }, [conv?.id ?? null, learn, tutor]);

  useLayoutEffect(() => { props.mount(scroller.current!); }, [conv?.id ?? null]);
  useEffect(() => { input.current?.focus(); }, [conv?.id]);
  useEffect(() => {
    const el = input.current!;
    el.style.height = 'auto';
    el.style.height = `${Math.min(el.scrollHeight, 240)}px`;
  }, [text]);

  const addPaths = async (paths: string[]) => {
    const stats = await filesApi.stat(paths);
    setAttachments((a) => [...a, ...filesToAttachments(stats)]);
  };
  const pick = async () => {
    const r = await open({ multiple: true, title: t.chat.attachTitle });
    if (r) addPaths(Array.isArray(r) ? r : [r]);
  };
  const onPaste = async (e: React.ClipboardEvent) => {
    const files = [...e.clipboardData.files];
    if (!files.length) return;
    e.preventDefault();
    for (const f of files) {
      const p = await filesApi.saveAttachment(props.path, f.name || 'anh-dan.png', await toBase64(f));
      await addPaths([p]);
    }
  };

  const send = async () => {
    const t = text.trim();
    if (props.readOnly || props.running || (!t && !attachments.length)) return;
    const slash = /^\/(\S+)(?:\s+([\s\S]*))?$/.exec(t);
    const cmd = slash && commands.find((c) => c.name === slash[1]);
    const expanded = cmd ? await agentsApi.expandCommand(llmId, cmd.name, slash?.[2] ?? '', props.path).catch(() => null) : null;
    const { prompt, files } = packMessage(expanded ?? t, attachments);
    const { display } = packMessage(t, attachments);
    props.onSend(learn ? withTutor(prompt, tutor) : prompt, display, files, turn.opts);
    setText('');
    setAttachments(() => []);
  };

  const { list: agents } = useAgents();
  const agent = findAgent(agents, props.agentId);
  const fixedLlm = agent?.runtime || '';
  const llmId = fixedLlm || (conv ? conv.llm : props.draftLlm);
  const locked = !!conv;
  const turn = useTurnOptions(llmId);
  const access = turn.opts.access ?? turn.choices?.defaultAccess ?? null;
  const apiUsable = usableLlms(props.llms).some((l) => l.id === 'apikey');
  const apiList = useApiProviders(apiUsable, props.llms);
  const apiProv = llmId === 'apikey' ? providerOf(turn.opts.model, apiList) : null;
  const provItems = apiList.map((p) => ({ value: `prov:${p.id}`, label: p.label, icon: <ProviderIcon preset={p.preset} size={14} />, on: apiProv?.id === p.id }));
  const pickProvider = (id: string) => {
    const p = apiList.find((x) => x.id === id);
    if (!p) return;
    const model = `${p.id}/${p.models[0]}`;
    if (llmId === 'apikey') turn.set({ model });
    else { saveOptions('apikey', { model }); props.setDraftLlm('apikey'); }
  };
  const modelItems = apiProv
    ? (turn.choices?.models ?? []).filter((m) => m.id.startsWith(`${apiProv.id}/`)).map((m) => ({ value: m.id, label: m.id.slice(apiProv.id.length + 1), section: apiProv.label, on: (turn.opts.model ?? `${apiProv.id}/${apiProv.models[0]}`) === m.id }))
    : [
      { value: '', label: t.chat.modelDefault, section: llmName(llmId, props.llms), tip: t.chat.modelDefaultTip },
      ...(turn.choices?.models ?? []).map((m) => ({ value: m.id, label: m.name, section: llmName(llmId, props.llms) })),
    ];
  const [commands, setCommands] = useState<AgentCommand[]>([]);
  useEffect(() => {
    let live = true;
    agentsApi.commands(llmId, props.path).then((c) => { if (live) setCommands(c); }).catch(() => { if (live) setCommands([]); });
    return () => { live = false; };
  }, [llmId, props.path]);
  const slashQuery = /^\/(\S*)$/.exec(text)?.[1];
  const matches = slashQuery === undefined ? [] : commands.filter((c) => c.name.toLowerCase().includes(slashQuery.toLowerCase())).slice(0, 8);
  const [hi, setHi] = useState(0);
  const [hidden, setHidden] = useState('');
  useEffect(() => { setHi(0); }, [slashQuery]);
  const menuOpen = matches.length > 0 && hidden !== text;
  const choose = (c: AgentCommand) => { setText(`/${c.name} `); input.current?.focus(); };

  return (
    <div className={`chat ${learn ? 'learning' : ''}`} data-drop={learn ? undefined : 'chat'}>
      <div className="messages" ref={scroller} />
      <CitePopover open={cites.open} onClose={cites.close} onOpen={(h) => props.onCite?.(h, true)} />
      <div className="composer-wrap">
        {!props.readOnly && !props.bare && !learn && <SuggestionBar path={props.path} />}
        {learn && !conv && !props.running && (
          <div className="learn-starters">
            {questions === null
              ? <span className="learn-starters-wait">{t.learn.thinking}</span>
              : questions.map((s) => (
                <button key={s} type="button" onClick={() => { setText(s); input.current?.focus(); }}>{s}</button>
              ))}
          </div>
        )}
        <div className="composer">
          {attachments.length > 0 && (
            <div className="attachments">
              {attachments.map((a) => (
                <div key={a.id} className={`chip ${a.type === 'file' ? 'file' : ''}`}>
                  {a.type === 'file'
                    ? (a.preview ? <img src={a.preview} alt="" /> : <span className="file-ic"><IFile /></span>)
                    : a.type !== 'slide' && a.type !== 'reel' && a.type !== 'sheet' && a.url ? <img src={a.url} alt="" /> : null}
                  <div className="chip-main">
                    {a.type === 'file'
                      ? <><div className="chip-name">{a.name}</div><div className="chip-where">{fmtSize(a.size)}</div></>
                      : a.type === 'sheet'
                        ? <><div className="chip-where">{`${t.chat.range} · ` + sheetWhere(a)}</div><div className="chip-text" title={a.text}>{a.text || t.chat.noText}</div></>
                      : a.type === 'reel'
                        ? <><div className="chip-where">{reelWhere(a)}</div><div className="chip-text" title={a.text}>{a.text || t.reels.frame}</div></>
                      : a.type === 'slide'
                        ? <><div className="chip-where">{`${a.mode === 'region' ? t.chat.region : t.chat.element} · ` + slideWhere(a)}</div><div className="chip-text" title={a.text || a.selector}>{a.text || a.selector}</div></>
                        : <><div className="chip-where">{`${a.type === 'region' ? t.chat.region : t.chat.selection} · ` + whereText(a)}</div><div className="chip-text" title={a.text}>{a.text || t.chat.noText}</div></>}
                  </div>
                  <button title={t.common.remove} onClick={() => setAttachments((x) => x.filter((y) => y.id !== a.id))}><IClose size={12} /></button>
                </div>
              ))}
            </div>
          )}
          {menuOpen && (
            <div className="slash-menu" role="listbox" aria-label={t.chat.commands}>
              {matches.map((c, i) => (
                <button key={c.name} type="button" role="option" aria-selected={i === hi} className={`slash-item ${i === hi ? 'on' : ''}`}
                  onMouseEnter={() => setHi(i)} onMouseDown={(e) => { e.preventDefault(); choose(c); }}>
                  <span className="slash-name">/{c.name}{c.hint && <span className="slash-hint"> {c.hint}</span>}</span>
                  <span className="slash-desc ellipsis">{c.description}</span>
                  {c.project && <span className="slash-tag">{t.chat.commandProject}</span>}
                </button>
              ))}
            </div>
          )}
          <textarea
            id="composer-input"
            ref={input}
            className="composer-input"
            rows={1}
            value={text}
            disabled={!!props.readOnly}
            placeholder={props.readOnly || (learn ? t.learn.placeholder : t.chat.placeholder(llmName(llmId, props.llms)))}
            onChange={(e) => setText(e.target.value)}
            onPaste={onPaste}
            onKeyDown={(e) => {
              if (menuOpen) {
                if (e.key === 'ArrowDown') { e.preventDefault(); setHi((h) => (h + 1) % matches.length); return; }
                if (e.key === 'ArrowUp') { e.preventDefault(); setHi((h) => (h - 1 + matches.length) % matches.length); return; }
                if ((e.key === 'Enter' || e.key === 'Tab') && !e.nativeEvent.isComposing) { e.preventDefault(); choose(matches[hi] ?? matches[0]); return; }
                if (e.key === 'Escape') { e.preventDefault(); setHidden(text); return; }
              }
              if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); void send(); }
            }}
          />
          <div className="composer-row">
            {!learn && <button className="pick-btn icon" title={t.chat.attachTip} disabled={!!props.readOnly} onClick={pick}><IPlus size={16} /></button>}
            {props.bare ? null : locked
              ? (agent && agent.id !== WRITER && <span className="pick-btn static" title={t.agents.locked}><IUser size={14} /><span className="ellipsis">{agentName(agent, t)}</span></span>)
              : agents.length > 1 && (
                <Pick
                  icon={<IUser size={14} />} label={agentName(agent ?? agents[0], t)} title={t.agents.pick}
                  value={agent?.id ?? WRITER} onPick={props.setDraftAgent}
                  items={agents.map((a) => ({ value: a.id, label: agentName(a, t) }))}
                />
              )}
            {learn && <span className="pick-btn static access-plan" title={t.learn.readOnlyTip}><IList size={14} /><span>{t.learn.readOnly}</span></span>}
            {learn && (
              <button
                type="button" className={`pick-btn tutor-btn ${tutor ? 'on' : ''}`} aria-pressed={tutor}
                title={tutor ? t.study.tutorOnTip : t.study.tutorTip} onClick={() => setTutor(!tutor)}
              >
                <IBrain size={14} /><span>{t.study.tutor}</span>
              </button>
            )}
            {!learn && !props.bare && turn.choices && access && turn.choices.access.length > 0 && (
              <Pick
                icon={ACCESS_ICON[access]} label={t.chat.accesses[access]} tone={`access-${access}`}
                title={`${t.chat.access}: ${t.chat.accessTips[access]}`} value={access}
                onPick={(v) => turn.set({ access: v as Access })}
                items={turn.choices.access.map((a) => ({ value: a, label: t.chat.accesses[a], tip: t.chat.accessTips[a], icon: ACCESS_ICON[a], warn: a === 'full' }))}
              />
            )}
            <Pick
              icon={apiProv ? <ProviderIcon preset={apiProv.preset} size={14} /> : <LlmIcon id={llmId} size={14} />} title={locked || fixedLlm ? (fixedLlm ? t.agents.fixedRuntime(llmName(fixedLlm, props.llms)) : t.chat.lockedLlm) : t.chat.pickLlm}
              label={apiProv ? (turn.opts.model ?? `${apiProv.id}/${apiProv.models[0]}`).slice(apiProv.id.length + 1) : turn.choices?.models.find((m) => m.id === turn.opts.model)?.name ?? llmName(llmId, props.llms)}
              value={turn.opts.model ?? ''}
              onPick={(v) => (v.startsWith('prov:') ? pickProvider(v.slice(5)) : v.startsWith('llm:') ? props.setDraftLlm(v.slice(4)) : turn.set({ model: v || null }))}
              items={[
                ...(locked || fixedLlm
                  ? (apiProv && apiList.length > 1 ? provItems.map((x) => ({ ...x, section: llmName(llmId, props.llms) })) : [])
                  : usableLlms(props.llms).map((l) => ({
                    value: `llm:${l.id}`, label: l.name, icon: <LlmIcon id={l.id} size={14} />, section: t.chat.runtime, on: l.id === llmId,
                    sub: l.id === 'apikey' && apiList.length ? provItems : undefined,
                  }))),
                ...modelItems,
              ]}
            />
            {turn.efforts.length > 0 && (
              <>
                <span className="pick-sep" />
                <Pick
                  label={turn.opts.effort ? t.chat.effortShort[turn.opts.effort] ?? turn.opts.effort : t.chat.effortDefault}
                  title={t.chat.effort} value={turn.opts.effort ?? ''}
                  onPick={(v) => turn.set({ effort: v || null })}
                  items={[{ value: '', label: t.chat.effortDefault, section: t.chat.effortTitle }, ...turn.efforts.map((e) => ({ value: e, label: t.chat.efforts[e] ?? e, section: t.chat.effortTitle }))]}
                />
              </>
            )}
            <span className="chat-status">{props.waiting ? t.chat.waiting : props.running ? t.chat.working(llmName(llmId, props.llms)) : ''}</span>
            {props.running
              ? <button className="round stop" title={t.chat.stop} onClick={props.onStop}><span /></button>
              : (
                <button className="round send" title={t.chat.send} onClick={send}>
                  <svg viewBox="0 0 20 20" width="16" height="16"><path d="M10 16V4M4.5 9.5 10 4l5.5 5.5" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" /></svg>
                </button>
              )}
          </div>
        </div>
        {learn
          ? <div className="hint">{t.learn.hint}</div>
          : props.reels
          ? <div className="hint">{t.chat.hintReels}</div>
          : props.slides
          ? <div className="hint"><kbd>V</kbd>{t.chat.hintSlides}<kbd>R</kbd>{t.chat.hintSlidesAfter}</div>
          : <div className="hint">{t.chat.hintBefore}<kbd>⌘L</kbd>{t.chat.hintMiddle}<kbd>R</kbd>{t.chat.hintAfter}</div>}
      </div>
    </div>
  );
}
