import { useCallback, useEffect, useRef, useState } from 'react';
import { chatApi, projectsApi } from '../../shared/api/client';
import { useSettings } from '../../shared/settings';
import { onChatEvent } from '../../shared/api/events';
import type { ChatEvent, FileRef, LogEntry, TurnOptions } from '../../shared/types';
import { displayAssets, type Display } from './attachments';
import { onAppSignal } from '../../shared/appActions';
import { drawEvent, editedText, editsProjectSource } from './threadEvents';
import { Thread, setProjectRoot } from './thread.js';

const DRAFT = '__draft__';

type Store = { el: HTMLDivElement; thread: any; loaded: boolean; top?: number | null };

const toggle = (s: Set<string>, id: string, on: boolean) => {
  const n = new Set(s);
  if (on) n.add(id); else n.delete(id);
  return n;
};

const replayable = (evs: LogEntry[]) => evs.map((e) => (e.kind === 'user' ? { ...e, ...displayAssets(e as Parameters<typeof displayAssets>[0]) } : e));

export function useChatSessions(opts: {
  path: string;
  active: () => string | null;
  onSourceEdit: (text: string) => void;
  onTurnEnd: () => void;
}) {
  const { path } = opts;
  const optsRef = useRef(opts);
  optsRef.current = opts;
  const stores = useRef(new Map<string, Store>());
  const scroller = useRef<HTMLDivElement | null>(null);
  const shown = useRef<string | null>(null);
  const [running, setRunning] = useState<Set<string>>(new Set());
  const [waiting, setWaiting] = useState<Set<string>>(new Set());
  const [unread, setUnread] = useState<Set<string>>(new Set());
  const runningRef = useRef(running);
  runningRef.current = running;

  useEffect(() => {
    setProjectRoot(path);
    chatApi.running().then((ids) => setRunning(new Set(ids)));
  }, [path]);

  const storeFor = useCallback((conv: string): Store => {
    let s = stores.current.get(conv);
    if (!s) {
      const el = document.createElement('div');
      el.className = 'thread';
      s = { el, thread: new Thread(el, scroller.current), loaded: false };
      stores.current.set(conv, s);
    }
    s.thread.scroller = scroller.current;
    return s;
  }, []);

  const mount = useCallback((el: HTMLDivElement) => {
    if (scroller.current !== el) {
      el.addEventListener('scroll', () => {
        const s = shown.current ? stores.current.get(shown.current) : null;
        if (!s || s.el.parentElement !== el || !s.el.childElementCount) return;
        s.top = el.scrollHeight - el.scrollTop - el.clientHeight < 40 ? null : el.scrollTop;
      }, { passive: true });
    }
    scroller.current = el;
    const conv = optsRef.current.active();
    if (!conv) {
      const draft = storeFor(DRAFT);
      draft.loaded = true;
      shown.current = DRAFT;
      el.replaceChildren(draft.el);
      return;
    }
    const s = storeFor(conv);
    shown.current = conv;
    el.replaceChildren(s.el);
    if (s.loaded && s.top != null) el.scrollTop = s.top;
    else if (!s.loaded) {
      s.loaded = true;
      projectsApi.history(path, conv).then((evs) => {
        setProjectRoot(path);
        s.thread.replay(replayable(evs));
        if (runningRef.current.has(conv)) s.thread.setBusy(true);
        s.thread.scroll(true);
      });
    } else s.thread.scroll(true);
    setUnread((u) => toggle(u, conv, false));
  }, [path, storeFor]);

  useEffect(() => onChatEvent((conv: string, ev: ChatEvent) => {
    const t = stores.current.get(conv)?.thread;
    const answer = (id: string, behavior: 'allow' | 'deny', always: boolean) => chatApi.answerPermission({ conv, id, behavior, always });
    if (t) { setProjectRoot(path); drawEvent(t, ev, answer); }
    switch (ev.k) {
      case 'start': setRunning((s) => toggle(s, conv, true)); break;
      case 'tool': if (editsProjectSource(path, ev.name, ev.input)) optsRef.current.onSourceEdit(editedText(ev.input)); break;
      case 'permission': setWaiting((s) => toggle(s, conv, true)); break;
      case 'permission_resolved': setWaiting((s) => toggle(s, conv, false)); break;
      case 'end':
        setRunning((s) => toggle(s, conv, false));
        setWaiting((s) => toggle(s, conv, false));
        if (optsRef.current.active() !== conv) setUnread((u) => toggle(u, conv, true));
        optsRef.current.onTurnEnd();
        break;
    }
  }), [path]);

  useEffect(() => onAppSignal((a) => {
    if (a.type !== 'prompt' || a.path !== path) return;
    const s = stores.current.get(a.conv);
    if (s?.loaded) s.thread.user(a.text, [], []);
  }), [path]);

  const adoptDraft = (conv: string) => {
    const draft = stores.current.get(DRAFT);
    if (draft) { stores.current.set(conv, { ...draft, loaded: true }); stores.current.delete(DRAFT); }
  };

  const resetDraft = () => {
    stores.current.delete(DRAFT);
    if (optsRef.current.active() === null && scroller.current) mount(scroller.current);
  };

  const { lang } = useSettings();
  const shownLang = useRef(lang);
  useEffect(() => {
    if (lang === shownLang.current) return;
    shownLang.current = lang;
    const old = stores.current.get(DRAFT);
    if (!old) return;
    const typed: string = old.thread.draft?.input.value || '';
    stores.current.delete(DRAFT);
    if (optsRef.current.active() !== null || !scroller.current) return;
    mount(scroller.current);
    const fresh = stores.current.get(DRAFT)?.thread.draft;
    if (fresh) fresh.input.value = typed;
  }, [lang, mount]);

  const send = async (conv: string, prompt: string, display: Display, files: FileRef[], options?: TurnOptions) => {
    const s = storeFor(conv);
    const d = displayAssets(display);
    s.thread.user(d.text, d.attachments, d.images);
    s.thread.setBusy(true);
    try { await chatApi.send({ path, conv, prompt, files, display, options }); }
    catch (e) { s.thread.error(String(e)); s.thread.setBusy(false); }
  };

  return {
    running, waiting, unread, mount, send, adoptDraft, resetDraft,
    stop: (conv: string) => chatApi.stop(conv),
    forget: (conv: string) => { stores.current.delete(conv); },
  };
}

export type ChatSessions = ReturnType<typeof useChatSessions>;
