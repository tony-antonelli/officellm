import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { open } from '@tauri-apps/plugin-dialog';
import { filesApi } from '../../shared/api/client';
import { fmtSize, toBase64 } from '../../shared/format';
import { useT } from '../../shared/i18n';
import { agentName, findAgent, useAgents, WRITER } from '../../shared/agents';
import { llmName, usableLlms } from '../../shared/llm';
import { useRetained } from '../../shared/retained';
import { useTurnOptions } from '../../shared/turnOptions';
import type { Access, Conversation, FileRef, Llm, TurnOptions } from '../../shared/types';
import { IClip, IClose, IFile } from '../../shared/ui/Icons';
import { filesToAttachments, packMessage, slideWhere, whereText, type Attachment, type Display } from './attachments';

export type SendFn = (prompt: string, display: Display, files: FileRef[], options?: TurnOptions) => void;

export default function ChatView(props: {
  path: string;
  slides?: boolean;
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
}) {
  const { conv, attachments, setAttachments } = props;
  const t = useT();
  const scroller = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLTextAreaElement>(null);
  const [text, setText] = useRetained(`chat-text:${props.path}`, '');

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

  const send = () => {
    const t = text.trim();
    if (props.running || (!t && !attachments.length)) return;
    const { prompt, display, files } = packMessage(t, attachments);
    props.onSend(prompt, display, files, turn.opts);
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

  return (
    <div className="chat" data-drop="chat">
      <div className="messages" ref={scroller} />
      <div className="composer-wrap">
        <div className="composer">
          {attachments.length > 0 && (
            <div className="attachments">
              {attachments.map((a) => (
                <div key={a.id} className={`chip ${a.type === 'file' ? 'file' : ''}`}>
                  {a.type === 'file'
                    ? (a.preview ? <img src={a.preview} alt="" /> : <span className="file-ic"><IFile /></span>)
                    : a.type !== 'slide' && a.url ? <img src={a.url} alt="" /> : null}
                  <div className="chip-main">
                    {a.type === 'file'
                      ? <><div className="chip-name">{a.name}</div><div className="chip-where">{fmtSize(a.size)}</div></>
                      : a.type === 'slide'
                        ? <><div className="chip-where">{`${a.mode === 'region' ? t.chat.region : t.chat.element} · ` + slideWhere(a)}</div><div className="chip-text" title={a.text || a.selector}>{a.text || a.selector}</div></>
                        : <><div className="chip-where">{`${a.type === 'region' ? t.chat.region : t.chat.selection} · ` + whereText(a)}</div><div className="chip-text" title={a.text}>{a.text || t.chat.noText}</div></>}
                  </div>
                  <button title={t.common.remove} onClick={() => setAttachments((x) => x.filter((y) => y.id !== a.id))}><IClose size={12} /></button>
                </div>
              ))}
            </div>
          )}
          <textarea
            id="composer-input"
            ref={input}
            className="composer-input"
            rows={1}
            value={text}
            placeholder={t.chat.placeholder(llmName(llmId, props.llms))}
            onChange={(e) => setText(e.target.value)}
            onPaste={onPaste}
            onKeyDown={(e) => { if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); send(); } }}
          />
          <div className="composer-row">
            <button className="icon-btn attach-btn" title={t.chat.attachTip} onClick={pick}><IClip /></button>
            {locked
              ? (agent && agent.id !== WRITER && <span className="agent-chip" title={t.agents.locked}>{agentName(agent, t)}</span>)
              : agents.length > 1 && (
                <select className="agent-select" value={agent?.id ?? WRITER} onChange={(e) => props.setDraftAgent(e.target.value)} title={t.agents.pick}>
                  {agents.map((a) => <option key={a.id} value={a.id}>{agentName(a, t)}</option>)}
                </select>
              )}
            {locked || fixedLlm
              ? <span className="llm-tag" title={fixedLlm ? t.agents.fixedRuntime(llmName(fixedLlm, props.llms)) : t.chat.lockedLlm}>{llmName(llmId, props.llms)}</span>
              : (
                <select className="llm-select" value={llmId} onChange={(e) => props.setDraftLlm(e.target.value)} title={t.chat.pickLlm}>
                  {usableLlms(props.llms).map((l) => <option key={l.id} value={l.id}>{l.name}</option>)}
                </select>
              )}
            {turn.choices && turn.choices.models.length > 0 && (
              <select className="llm-select opt-select" value={turn.opts.model ?? ''} title={t.chat.model} onChange={(e) => turn.set({ model: e.target.value || null })}>
                <option value="">{t.chat.modelDefault}</option>
                {turn.choices.models.map((m) => <option key={m.id} value={m.id}>{m.name}</option>)}
              </select>
            )}
            {turn.efforts.length > 0 && (
              <select className="llm-select opt-select" value={turn.opts.effort ?? ''} title={t.chat.effort} onChange={(e) => turn.set({ effort: e.target.value || null })}>
                <option value="">{t.chat.effortDefault}</option>
                {turn.efforts.map((x) => <option key={x} value={x}>{t.chat.efforts[x] ?? x}</option>)}
              </select>
            )}
            {turn.choices && turn.choices.access.length > 0 && access && (
              <select
                className={`llm-select opt-select access ${access}`} value={access}
                title={`${t.chat.access}: ${t.chat.accessTips[access]}`}
                onChange={(e) => turn.set({ access: e.target.value as Access })}
              >
                {turn.choices.access.map((a) => <option key={a} value={a} title={t.chat.accessTips[a]}>{t.chat.accesses[a]}</option>)}
              </select>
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
        {props.slides
          ? <div className="hint"><kbd>V</kbd>{t.chat.hintSlides}<kbd>R</kbd>{t.chat.hintSlidesAfter}</div>
          : <div className="hint">{t.chat.hintBefore}<kbd>⌘L</kbd>{t.chat.hintMiddle}<kbd>R</kbd>{t.chat.hintAfter}</div>}
      </div>
    </div>
  );
}
