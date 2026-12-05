import { useRef, useState } from 'react';
import { projectsApi, setupApi } from '../../shared/api/client';
import { useT } from '../../shared/i18n';
import { llmName, usableLlms } from '../../shared/llm';
import { useRetained } from '../../shared/retained';
import { getSettings } from '../../shared/settings';
import { optionsFor } from '../../shared/turnOptions';
import type { Conversation, FileRef, Llm, TurnOptions } from '../../shared/types';
import { IBack, IPlus } from '../../shared/ui/Icons';
import { LlmIcon } from '../../shared/ui/LlmIcon';
import ChatView from '../chat/ChatView';
import Pick from '../chat/Pick';
import type { Attachment, Display } from '../chat/attachments';
import { useChatSessions } from '../chat/useChatSessions';

const CONV_KEY = 'officellm.assistant.conv';

export type AssistantChat = { dir: string; conv: Conversation; first: string | null };

export function AssistantPage({ chat, llms, onBack, onNew }: {
  chat: AssistantChat; llms: Llm[]; onBack: () => void; onNew: () => void;
}) {
  const t = useT();
  const { dir, conv, first } = chat;
  const [attachments, setAttachments] = useState<Attachment[]>([]);
  const sessions = useChatSessions({ path: dir, active: () => conv.id, onSourceEdit: () => {}, onTurnEnd: () => {} });
  const sent = useRef(false);
  const mount = (el: HTMLDivElement) => {
    sessions.mount(el);
    if (first && !sent.current) {
      sent.current = true;
      void optionsFor(conv.llm).then((o) => sessions.send(conv.id, first, { text: first, attachments: [], images: [] }, [], o));
    }
  };
  const onSend = (prompt: string, display: Display, files: FileRef[], options?: TurnOptions) =>
    sessions.send(conv.id, prompt, display, files, options);
  return (
    <div className="assist-page">
      <header className="assist-bar">
        <button className="btn ghost sm" onClick={onBack}><IBack size={14} /> {t.tabs.home}</button>
        <span className="assist-title ellipsis">{conv.title || t.home.assistant}</span>
        <span className="assist-llm"><LlmIcon id={conv.llm} size={13} /> {llmName(conv.llm, llms)}</span>
        <button className="btn ghost sm" onClick={onNew}><IPlus size={13} /> {t.home.assistantNew}</button>
      </header>
      <ChatView
        path={dir} conv={conv} llms={llms} draftLlm={conv.llm} setDraftLlm={() => {}}
        agentId="writer" setDraftAgent={() => {}} mount={mount} bare
        running={sessions.running.has(conv.id)} waiting={sessions.waiting.has(conv.id)}
        attachments={attachments} setAttachments={setAttachments}
        onSend={onSend} onStop={() => sessions.stop(conv.id)}
      />
    </div>
  );
}

export default function AssistantBox({ llms, onStart }: { llms: Llm[]; onStart: (chat: AssistantChat) => void }) {
  const t = useT();
  const usable = usableLlms(llms);
  const preferred = getSettings().llm;
  const [picked, setPicked] = useState('');
  const llm = usable.find((l) => l.id === picked)?.id || usable.find((l) => l.id === preferred)?.id || usable[0]?.id || '';
  const [text, setText] = useRetained('assistant-text', '');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [resume] = useState(() => localStorage.getItem(CONV_KEY));

  const start = async (prompt: string) => {
    const said = prompt.trim();
    if (!llm || busy || !said) return;
    setBusy(true); setError('');
    try {
      const { path: dir } = await setupApi.assistant(llm);
      const conv = await projectsApi.createConversation(dir, llm, said.split('\n')[0].slice(0, 120));
      localStorage.setItem(CONV_KEY, conv.id);
      setText('');
      onStart({ dir, conv, first: said });
    } catch (e) { setError(String(e)); } finally { setBusy(false); }
  };

  const reopen = async () => {
    if (!resume || !llm) return;
    try {
      const { path: dir, manifest } = await setupApi.assistant(llm);
      const conv = manifest.conversations.find((c) => c.id === resume);
      if (conv) onStart({ dir, conv, first: null });
    } catch (e) { setError(String(e)); }
  };

  return (
    <section className="assist">
      <div className={`assist-box ${busy ? 'busy' : ''}`}>
        <textarea
          rows={2} value={text} placeholder={t.home.ask} disabled={!llm}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => { if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) { e.preventDefault(); void start(text); } }}
        />
        <div className="assist-row">
          {usable.length > 0 && (
            <Pick
              icon={<LlmIcon id={llm} size={14} />} label={llmName(llm, llms)} title={t.chat.pickLlm} value={llm}
              onPick={setPicked}
              items={usable.map((l) => ({ value: l.id, label: l.name, icon: <LlmIcon id={l.id} size={14} />, section: t.chat.runtime }))}
            />
          )}
          <span className="assist-hint ellipsis">{t.home.askHint}</span>
          {resume && <button className="btn ghost sm" onClick={reopen}>{t.home.assistantResume}</button>}
          <button className="round send" title={t.chat.send} disabled={!llm || busy || !text.trim()} onClick={() => void start(text)}>
            <svg viewBox="0 0 20 20" width="16" height="16"><path d="M10 16V4M4.5 9.5 10 4l5.5 5.5" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" /></svg>
          </button>
        </div>
      </div>
      <div className="assist-chips">
        {t.home.asks.map((a) => <button key={a} className="assist-chip" disabled={!llm || busy} onClick={() => void start(a)}>{a}</button>)}
      </div>
      {error && <p className="assist-err" onClick={() => setError('')}>{error}</p>}
    </section>
  );
}
