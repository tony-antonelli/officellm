import { useEffect, useMemo, useRef, useState } from 'react';
import { useAccount } from '../../shared/account';
import { ask, save } from '@tauri-apps/plugin-dialog';
import { revealItemInDir } from '@tauri-apps/plugin-opener';
import { createPortal } from 'react-dom';
import { agentsApi, buildApi, filesApi, projectsApi, syncApi } from '../../shared/api/client';
import type { ProjectMenuAction } from '../../shared/api/events';
import { saveAsPackage } from '../packages/saveAs';
import { loadAgents, useAgents, WRITER } from '../../shared/agents';
import { useT } from '../../shared/i18n';
import { llmName } from '../../shared/llm';
import { useRetained } from '../../shared/retained';
import { useTabHold } from '../../shared/tabHold';
import { usePeople, useSync } from '../../shared/sync';
import ShareMenu from '../sync/SyncButton';
import { usePackage } from '../packages/usePackage';
import type { Comment, Conversation, FileRef, Llm, Peer, Resource, TurnOptions } from '../../shared/types';
import { AppFrame, type RailBadge } from '../../shared/ui/Frame';
import { IBook, IChat, IChevron, ICode, IExpand, IFloat, IHistory, IImage, IPlus, ISidebar, IPlug, ISkill, ITruth } from '../../shared/ui/Icons';
import { RBook, REdit } from '../../shared/ui/RailIcons';
import { useOpenSettings } from '../../shared/ui/SettingsContext';
import { useTabActive, useTabActiveRef } from '../../shared/ui/TabContext';
import SkillsManager from '../skills/SkillsManager';
import PluginsManager from '../plugins/PluginsManager';
import SourceView, { EMPTY_SOURCE, type SourceState } from '../editor/SourceView';
import ChatView from '../chat/ChatView';
import HistoryView from '../history/HistoryView';
import StudyView from '../study/StudyView';
import CollabPanel from '../collab/CollabPanel';
import { filesToAttachments, resourceAttachment, type Attachment, type Display } from '../chat/attachments';
import { useChatSessions } from '../chat/useChatSessions';
import { inProject, type CiteHit } from '../chat/Citations';
import type { Pending } from '../library/AddDialog';
import ResourcesView from '../library/ResourcesView';
import TruthView from '../library/TruthView';
import UnsharedNotice from '../library/UnsharedNotice';
import PdfPanel, { type PdfHandle } from '../pdf/PdfPanel';
import Guide, { guideSeen } from '../onboarding/Guide';
import SheetsPanel from '../sheets/SheetsPanel';
import SlidesPanel from '../slides/SlidesPanel';
import ReelsPanel from '../reels/ReelsPanel';
import ProjectPanel, { type ConvPatch, type Mode } from './ProjectPanel';
import { useFileDrop, type DropTarget } from './useFileDrop';
import { usePanel } from './usePanel';
import { useMobile } from '../../shared/platform';
import { useChatFloat } from './useChatFloat';
import { projectDocTypes, useDocTypes } from '../../shared/docTypes';
import { useProject } from './useProject';
import { takePrompt } from '../../shared/pendingPrompt';
import { takeFocus } from '../../shared/commentLink';
import { optionsFor } from '../../shared/turnOptions';
import { onAppSignal } from '../../shared/appActions';
import type { AuditFocus } from '../collab/AuditLog';
import { useSplit } from './useSplit';
import { type View } from './view';
import StatusBar from './StatusBar';
import WorkspaceRail from './WorkspaceRail';

export type TabMeta = { title: string; busy: 'run' | 'wait' | '' };

export default function Workspace({ path, llms, onHome, onMeta, onView, restore, onOpenProject }: {
  path: string; llms: Llm[]; onHome: () => void; onMeta?: (meta: TabMeta) => void; onOpenProject?: (path: string) => void;
  onView?: (view: View) => void; restore?: { view: View; token: number; wake?: boolean } | null;
}) {
  const t = useT();
  const openSettings = useOpenSettings();
  const project = useProject(path);
  const { manifest: m, setManifest, build, error, setError } = project;
  const pkg = usePackage(path, build);
  const [keptConv, setKeptConv] = useRetained<string | null>(`conv:${path}`, null);
  const [view, setViewRaw] = useState<View>(() => (restore?.wake ? restore.view : { kind: 'chat', conv: keptConv }));
  const [mode, setMode] = useRetained<Mode>(`mode:${path}`, 'chat');
  const [learnOn, setLearnOn] = useRetained(`learn:${path}`, false);
  const canLearn = m?.kind === 'docs' || m?.kind === 'slides' || m?.kind === 'sheets';
  const learn = learnOn && canLearn;
  const learnRef = useRef(learn);
  learnRef.current = learn;
  const [source, setSource] = useState<SourceState>(EMPTY_SOURCE);
  const setView = (v: View) => {
    if (v.kind === 'chat') setMode('chat');
    if (v.kind === 'source') setMode('source');
    if (v.kind === 'chat') setKeptConv(v.conv);
    setViewRaw(v);
  };
  const [attachments, setAttachments] = useRetained<Attachment[]>(`chat-attachments:${path}`, []);
  const [draftLlm, setDraftLlm] = useRetained(`draft-llm:${path}`, '');
  const [draftAgent, setDraftAgent] = useRetained(`draft-agent:${path}`, WRITER);
  const [convAgents, setConvAgents] = useState<Record<string, string>>({});
  const agents = useAgents();
  useTabHold(build?.status === 'building');
  const [pending, setPending] = useState<Pending | null>(null);
  const { split, startDrag } = useSplit();
  const panel = usePanel();
  const mobile = useMobile();
  const [pane, setPane] = useState<'main' | 'doc'>('main');
  const float = useChatFloat();
  const docTypes = useDocTypes();
  const floatRef = useRef(float.state);
  floatRef.current = float.state;
  const [searchToken, setSearchToken] = useState(0);
  const pdf = useRef<PdfHandle>(null);
  const viewRef = useRef(view);
  viewRef.current = view;
  const activeConv = view.kind === 'chat' ? view.conv : keptConv;
  const keptRef = useRef(keptConv);
  keptRef.current = keptConv;
  const chatConv = (v: View) => (v.kind === 'chat' ? v.conv : keptRef.current);
  const onViewRef = useRef(onView);
  onViewRef.current = onView;
  useEffect(() => { onViewRef.current?.(view); }, [view]);
  useEffect(() => { if (mobile) { panel.hide(); setPane('main'); } }, [mobile, view]);
  useEffect(() => {
    if (view.kind === 'source' && source.file && view.file !== source.file) setViewRaw({ ...view, file: source.file, line: undefined });
  }, [source.file]);
  useEffect(() => {
    if (!restore) return;
    const v = restore.view;
    if (!restore.wake && v.kind === 'chat' && v.conv !== chatConv(viewRef.current)) setAttachments([]);
    setView(v.kind === 'source' ? { ...v, nonce: Date.now() } : v);
  }, [restore?.token]);

  const chat = useChatSessions({
    path,
    active: () => (viewRef.current.kind === 'chat' || floatRef.current === 'open' ? chatConv(viewRef.current) : null),
    onSourceEdit: (text) => pdf.current?.pane()?.noteAiEdit(text),
    onTurnEnd: () => { project.reload(); syncApi.poke(path).catch(() => {}); },
  });
  const [sync, setSync] = useSync(path, () => project.reload());
  const [collab, setCollab] = useState(false);
  const [pdfFocus, setPdfFocus] = useState<{ id: string; nonce: number } | null>(null);
  const joiningRef = useRef(false);
  joiningRef.current = !!sync?.joining;
  const [commentNonce, setCommentNonce] = useState(0);
  const [auditFocus, setAuditFocus] = useState<AuditFocus | null>(null);
  const [statusSlot, setStatusSlot] = useState<HTMLElement | null>(null);
  const [commentRev, setCommentRev] = useState(0);
  const [picked, setPicked] = useState<{ line: number; quote: string } | null>(null);
  const shared = !!sync?.cloudId;
  const joining = !!sync?.joining;
  const tabOn = useTabActive();
  const [guide, setGuide] = useState(() => !guideSeen());
  useEffect(() => {
    const root = document.documentElement;
    if (!tabOn || !m?.kind) return;
    root.dataset.kind = m.kind;
    root.dataset.kindOwner = path;
    return () => { if (root.dataset.kindOwner === path) { delete root.dataset.kind; delete root.dataset.kindOwner; } };
  }, [tabOn, m?.kind, path]);
  const people = usePeople(path);
  const focusFile = view.kind === 'source' ? view.file ?? null : null;
  const focusLine = view.kind === 'source' ? source.line : 0;
  const [viewPage, setViewPage] = useState(0);
  const [slideGo, setSlideGo] = useState<{ page: number; nonce: number } | null>(null);
  useEffect(() => {
    if (!sync?.cloudId) return;
    const id = window.setTimeout(() => { syncApi.focus(path, focusFile, focusLine, viewPage).catch(() => {}); }, 400);
    return () => window.clearTimeout(id);
  }, [path, focusFile, focusLine, viewPage, sync?.cloudId]);
  const me = useAccount().account?.id;
  const viewers = useMemo(() => people.filter((p) => p.id !== me && !!p.page), [people, me]);
  const jumpTo = (p: Peer) => {
    if (!p.page) return;
    if (m?.kind === 'slides') setSlideGo({ page: p.page, nonce: Date.now() });
    else pdf.current?.goToPage(p.page);
  };
  const [slot, setSlot] = useState<HTMLElement | null>(null);
  useEffect(() => { setSlot(document.getElementById('frame-actions')); }, []);
  useEffect(() => { if (build?.finishedAt) syncApi.poke(path).catch(() => {}); }, [build?.finishedAt]);

  useEffect(() => { if (m && !draftLlm) setDraftLlm(m.llm); }, [m]);
  useEffect(() => { if (!agents.loaded) loadAgents(); }, [agents.loaded]);
  useEffect(() => {
    if (!activeConv || convAgents[activeConv]) return;
    agentsApi.session(path, activeConv)
      .then((s) => setConvAgents((x) => ({ ...x, [activeConv]: s?.agentId || WRITER })))
      .catch(() => {});
  }, [activeConv]);
  useEffect(() => {
    if (!agents.list.some((a) => a.id === draftAgent)) setDraftAgent(WRITER);
  }, [agents.list]);

  const openChat = (conv: string | null) => {
    if (conv !== chatConv(viewRef.current)) setAttachments([]);
    setView({ kind: 'chat', conv });
  };
  const backToChat = () => {
    const toChat = () => { if (viewRef.current.kind !== 'chat') setView({ kind: 'chat', conv: activeConv }); };
    if (floatRef.current === 'min') float.set('open', toChat);
    else toChat();
  };

  const onSend = async (prompt: string, display: Display, files: FileRef[], options?: TurnOptions) => {
    if (!m) return;
    let conv = activeConv;
    if (!conv) {
      const firstLine = display.text.split('\n')[0].slice(0, 120) || t.chat.defaultPurpose;
      try {
        const fixed = agents.list.find((a) => a.id === draftAgent)?.runtime;
        const c = await project.createConversation(fixed || draftLlm || m.llm, firstLine, learnRef.current);
        if (draftAgent !== WRITER) await agentsApi.assign(path, c.id, draftAgent);
        setConvAgents((x) => ({ ...x, [c.id]: draftAgent }));
        conv = c.id;
        chat.adoptDraft(c.id);
        setView({ kind: 'chat', conv: c.id });
      } catch (e) { setError(String(e)); return; }
    }
    chat.send(conv, prompt, display, files, options);
  };

  const sendRef = useRef(onSend);
  sendRef.current = onSend;
  const kickoff = async (brief: string) => {
    const llm = agents.list.find((a) => a.id === draftAgent)?.runtime || draftLlm || m?.llm || '';
    await sendRef.current(brief, { text: brief, attachments: [], images: [] }, [], await optionsFor(llm));
  };
  const runAgent = async (agentId: string, brief: string) => {
    if (!m) return;
    const llm = agents.list.find((a) => a.id === agentId)?.runtime || draftLlm || m.llm;
    if (learnRef.current) setLearnOn(false);
    try {
      const c = await project.createConversation(llm, brief.split('\n')[0].slice(0, 120));
      if (agentId !== WRITER) await agentsApi.assign(path, c.id, agentId);
      setConvAgents((x) => ({ ...x, [c.id]: agentId }));
      setView({ kind: 'chat', conv: c.id });
      chat.send(c.id, brief, { text: brief, attachments: [], images: [] }, [], await optionsFor(llm));
    } catch (e) { setError(String(e)); }
  };
  const agentRef = useRef(runAgent);
  agentRef.current = runAgent;
  const revealChat = () => {
    if (floatRef.current === 'off') { panel.show(); setView({ kind: 'chat', conv: activeConv }); }
    else float.set('open', () => setView({ kind: 'chat', conv: activeConv }));
  };
  useEffect(() => {
    if (!m) return;
    if (Date.now() - m.created < 120_000) revealChat();
  }, [!!m]);
  useEffect(() => {
    if (!m) return;
    const brief = takePrompt(path);
    if (brief) void kickoff(brief);
  }, [!!m]);
  const showInList = () => { setCommentNonce((n) => n + 1); setCollab(true); };
  const focusComment = async (cid: string) => {
    if (!m) return;
    const all = await syncApi.comments(path).catch(() => [] as Comment[]);
    const hit = all.find((c) => c.id === cid);
    const root = hit?.parentId ? all.find((c) => c.id === hit.parentId) : hit;
    if (!root) { showInList(); return; }
    setCommentRev((n) => n + 1);
    if (m.kind === 'slides' || root.resolved || !root.quote) { showInList(); return; }
    setPdfFocus((f) => ({ id: root.id, nonce: (f?.nonce ?? 0) + 1 }));
  };
  const focusRef = useRef(focusComment);
  focusRef.current = focusComment;
  useEffect(() => {
    if (!m) return;
    const cid = takeFocus(path);
    if (cid) void focusRef.current(cid);
  }, [!!m]);
  useEffect(() => onAppSignal((a) => {
    if (a.type === 'focusComment' && a.path === path && takeFocus(path)) void focusRef.current(a.comment);
    if (a.type === 'refresh' && a.path === path) project.reload();
    if (a.type === 'agent' && a.path === path) { revealChat(); void agentRef.current(a.agent, a.prompt); }
    if (a.type === 'audit' && a.path === path) {
      setAuditFocus((f) => ({ kind: a.kind, target: a.target, title: a.title, nonce: (f?.nonce ?? 0) + 1 }));
      setCollab(true);
    }
    if (a.type === 'open' && a.path === path && a.prompt) {
      revealChat();
      const brief = takePrompt(path);
      if (brief) void kickoff(brief);
    }
  }), [path]);

  const updateConversation = (c: Conversation, patch: ConvPatch) =>
    project.apply({ op: 'updateConversation', id: c.id, ...patch });
  const deleteConversation = (c: Conversation) => {
    if (chat.running.has(c.id)) return;
    if (!confirm(t.chat.deleteConfirm(c.title, llmName(c.llm, llms)))) return;
    project.apply({ op: 'deleteConversation', id: c.id }).then(() => {
      chat.forget(c.id);
      if (activeConv !== c.id) return;
      if (viewRef.current.kind === 'chat') openChat(null);
      else setKeptConv(null);
    });
  };
  const newConversation = () => { setAttachments([]); setView({ kind: 'chat', conv: null }); chat.resetDraft(); };
  const switchMode = (next: Mode) => {
    if (next === 'chat' && floatRef.current !== 'off') {
      float.set('open', () => setView({ kind: 'chat', conv: activeConv }));
      return;
    }
    if (next === mode) {
      const showing = next === 'chat' ? viewRef.current.kind === 'chat' : viewRef.current.kind === 'source';
      if (showing) panel.toggle();
      else { panel.show(); setView(next === 'chat' ? { kind: 'chat', conv: activeConv } : { kind: 'source' }); }
      return;
    }
    panel.show();
    setView(next === 'chat' ? { kind: 'chat', conv: activeConv } : { kind: 'source' });
  };
  const openSource = (file: string, line?: number) => setView({ kind: 'source', file, line, nonce: Date.now() });
  const searchConversations = () => { if (viewRef.current.kind !== 'chat') openChat(chatConv(viewRef.current)); panel.show(); setSearchToken((n) => n + 1); };
  const searchRef = useRef(searchConversations);
  searchRef.current = searchConversations;
  const live = useTabActiveRef();
  const menuRef = useRef<(action: ProjectMenuAction) => void>(() => {});
  useEffect(() => onAppSignal((a) => { if (a.type === 'menu' && live.current) menuRef.current(a.action); }), []);
  useEffect(() => {
    const k = (e: KeyboardEvent) => {
      if (!live.current || !e.metaKey || e.shiftKey || e.altKey || e.ctrlKey || e.key.toLowerCase() !== 'k') return;
      e.preventDefault();
      searchRef.current();
    };
    window.addEventListener('keydown', k);
    return () => window.removeEventListener('keydown', k);
  }, []);

  const attachResource = (r: Resource) => { setAttachments((a) => [...a, resourceAttachment(path, r)]); backToChat(); };
  const [notes, setNotes] = useState<Comment[]>([]);
  useEffect(() => {
    if (!shared) { setNotes([]); return; }
    syncApi.comments(path).then((all) => {
      const roots = new Set(all.filter((c) => !c.parentId && !c.resolved && c.quote).map((c) => c.id));
      setNotes(all.filter((c) => roots.has(c.id) || (c.parentId !== null && roots.has(c.parentId))));
    }).catch(() => setNotes([]));
  }, [path, shared, commentRev, sync?.lastSync]);
  const attachFromPdf = (a: Attachment, update?: boolean) => {
    setAttachments((x) => (update ? x.map((y) => (y.id === a.id ? { ...a } : y)) : [...x, { ...a }]));
    backToChat();
  };

  const setLearn = (on: boolean) => {
    if (on === learnRef.current || !m) return;
    setLearnOn(on);
    setAttachments([]);
    setCollab(false);
    chat.resetDraft();
    const last = m.conversations.filter((c) => !!c.learn === on && !c.archived).sort((a, b) => b.updated - a.updated)[0];
    setView({ kind: 'chat', conv: last?.id ?? null });
  };
  useEffect(() => {
    if (!learn && view.kind === 'study') { setView({ kind: 'chat', conv: activeConv }); return; }
    if (!learn || !m) return;
    if (view.kind !== 'chat' && view.kind !== 'source' && view.kind !== 'study') { setView({ kind: 'chat', conv: activeConv }); return; }
    const c = activeConv ? m.conversations.find((x) => x.id === activeConv) : null;
    if (c && !c.learn) { if (view.kind === 'study') setKeptConv(null); else openChat(null); }
  }, [learn, view.kind, activeConv]);
  const quoteWords = (q: string) => q.split('…')[0]
    .replace(/\\[a-zA-Z]+\*?(\[[^\]]*\])?/g, ' ').replace(/[{}$~\\%&_^#]/g, ' ')
    .split(/\s+/).filter(Boolean);
  const quoteTries = (q: string) => {
    const w = quoteWords(q);
    return [...new Set([w.slice(0, 10), w.slice(0, 6), w.slice(-6)].map((x) => x.join(' ')).filter((x) => x.length >= 8))];
  };
  const openCite = (h: CiteHit, external: boolean) => {
    const c = h.check;
    if (!c?.found || !m) return;
    const local = inProject(c);
    const outside = () => projectsApi.openCitation(path, { src: h.src, loc: h.loc, quote: h.quote }).catch((e) => setError(String(e)));
    if (m.kind === 'sheets') {
      if (local && c.rel) openSource(c.rel, c.line ?? undefined);
      else if (external) void outside();
      return;
    }
    if (m.kind === 'slides') {
      const n = Number(/\d+/.exec(h.loc)?.[0] ?? 0);
      if (local && n > 0) setSlideGo({ page: n, nonce: Date.now() });
      else if (external) void outside();
      return;
    }
    const shown = pdf.current?.cite(quoteTries(h.quote), local ? c.page : null);
    if (external && !local) void shown?.then((ok) => { if (!ok) void outside(); });
  };

  const dropHint = useFileDrop(async (target: DropTarget, paths: string[]) => {
    if (joiningRef.current) return setError(t.dock.viewOnly);
    if (target === 'truth') return setPending({ mode: 'truth', paths });
    if (target === 'resources') return setPending({ mode: 'res-files', paths });
    const stats = await filesApi.stat(paths);
    setAttachments((a) => [...a, ...filesToAttachments(stats)]);
  }, () => (learnRef.current ? t.learn.noDrop : ''));

  const own = m ? m.conversations.map((c) => c.id) : [];
  const ownUnread = own.filter((id) => chat.unread.has(id)).length;
  const ownBusy: TabMeta['busy'] = own.some((id) => chat.waiting.has(id)) ? 'wait' : own.some((id) => chat.running.has(id)) ? 'run' : '';
  const metaRef = useRef(onMeta);
  metaRef.current = onMeta;
  useEffect(() => { if (m) metaRef.current?.({ title: m.name, busy: ownBusy }); }, [m?.name, ownBusy]);

  useEffect(() => { if (pending && view.kind === 'chat') setView({ kind: pending.mode === 'truth' ? 'truth' : 'resources' }); }, [pending]);

  if (error && !m) return <div className="fatal"><p>{error}</p><button className="btn" onClick={onHome}>{t.workspace.backHome}</button></div>;
  if (!m) return <div className="fatal muted">{t.workspace.opening}</div>;
  const conv = m.conversations.find((c) => c.id === activeConv) || null;

  const chatBadge: RailBadge | undefined = ownUnread
    ? { kind: 'count', value: ownUnread }
    : ownBusy ? { kind: 'dot', tone: ownBusy } : undefined;
  const floating = float.state !== 'off';
  const chatDocked = view.kind === 'chat' && !floating;
  const showCenter = view.kind !== 'chat' || !floating;
  const showPanel = panel.open && (chatDocked || view.kind === 'source');
  const covering = collab && shared;
  const collabMain = covering && view.kind !== 'source' && view.kind !== 'chat';
  const fork = async () => {
    if (!(await ask(t.sync.forkConfirm(m.name), { title: t.sync.fork, kind: 'warning' }))) return;
    try { const copy = await syncApi.fork(path); onOpenProject?.(copy); } catch (e) { setError(String(e)); }
  };
  const exportDoc = async () => {
    const slides = m.kind === 'slides';
    const sheets = m.kind === 'sheets';
    if (pdf.current) { pdf.current.openExport(); return; }
    const ext = sheets ? 'xlsx' : slides ? 'html' : 'pdf';
    const dest = await save({ title: sheets ? t.sheets.exportTitle : slides ? t.slides.exportTitle : t.pdf.exportTitle, defaultPath: `${m.name}.${ext}`, filters: [{ name: ext.toUpperCase(), extensions: [ext] }] });
    if (!dest) return;
    try { await (sheets ? filesApi.exportSheetsXlsx(path, dest) : filesApi.exportPdf(path, dest)); await revealItemInDir(dest); } catch (e) { setError(String(e)); }
  };
  menuRef.current = (action) => {
    if (action === 'save_as') void saveAsPackage(path, m.name, t);
    if (action === 'export') void exportDoc();
    if (action === 'build') void buildApi.now(path).catch(() => {});
    if (action === 'reveal') void revealItemInDir(pkg?.source ?? `${path}/officellm.json`);
    if (action === 'fork' && onOpenProject) void fork();
    if (action === 'view_chat') { panel.show(); openChat(activeConv); }
    if (action === 'view_source') { panel.show(); setView({ kind: 'source' }); }
    if (action === 'view_truth') setView({ kind: 'truth' });
    if (action === 'view_resources') setView({ kind: 'resources' });
    if (action === 'view_history') setView({ kind: 'history' });
    if (action === 'view_skills') setView({ kind: 'skills' });
    if (action === 'view_plugins') setView({ kind: 'plugins' });
    if (action === 'toggle_panel') panel.toggle();
    if (action === 'search') searchConversations();
    if (action === 'present' && m.kind === 'slides') window.dispatchEvent(new KeyboardEvent('keydown', { key: 'F5' }));
  };
  const chatTitle = conv ? conv.title : learn ? t.learn.newConversation : t.panel.newConversation;
  const chatView = (
    <ChatView
      path={path} slides={m.kind === 'slides'} reels={m.kind === 'reels'} conv={conv} llms={llms} draftLlm={draftLlm || m.llm} setDraftLlm={setDraftLlm}
      agentId={conv ? convAgents[conv.id] || WRITER : draftAgent} setDraftAgent={setDraftAgent}
      mount={chat.mount}
      running={!!activeConv && chat.running.has(activeConv)}
      waiting={!!activeConv && chat.waiting.has(activeConv)}
      attachments={attachments} setAttachments={setAttachments}
      onSend={onSend} onStop={() => activeConv && chat.stop(activeConv)}
      readOnly={joining ? t.dock.viewOnlyShort : undefined}
      learn={learn} onCite={openCite}
    />
  );
  const collabPanel = covering && <CollabPanel path={path} build={build} syncedAt={sync?.lastSync ?? 0} file={focusFile} line={picked?.line ?? source.line} quote={picked?.quote ?? ''} tabNonce={commentNonce} audit={auditFocus} onComment={() => { setPicked(null); setCommentRev((n) => n + 1); }} onOpen={(f, l) => openSource(f, l)} onPreview={m?.kind === 'slides' ? undefined : (c) => setPdfFocus((f) => ({ id: c.id, nonce: (f?.nonce ?? 0) + 1 }))} onClose={() => setCollab(false)} />;
  const dock = () => float.set('off', () => { setView({ kind: 'chat', conv: activeConv }); panel.show(); });

  return (
    <AppFrame
      status={<StatusBar path={path} kind={m.kind} build={build} sync={sync} slot={setStatusSlot} llms={llms} joining={joining} />}
      rail={(
        <WorkspaceRail
          path={path} m={m} llms={llms} chatBadge={chatBadge}
          onHome={onHome} panelOpen={panel.open} current={collabMain ? 'collab' : view.kind} onMode={(next) => { if (collabMain) setCollab(false); switchMode(next); }}
          onLibrary={(kind) => { setCollab(false); setView({ kind }); }}
          learn={learn} onStudy={() => { setCollab(false); setView({ kind: 'study' }); }}
          collab={shared ? { open: collab, onToggle: () => setCollab((open) => { if (!open) setCommentNonce((n) => n + 1); return !open; }) } : undefined}
        />
      )}
    >
      {(showPanel || (covering && !collabMain)) && (
        <ProjectPanel
          path={path} m={m} view={view} mode={mode} source={source} onSource={openSource} onView={(v) => (v.kind === 'chat' ? openChat(v.conv) : setView(v))} llms={llms} active={activeConv} draftActive={view.kind === 'chat' && !activeConv}
          running={chat.running} waiting={chat.waiting} unread={chat.unread}
          width={panel.width} searchToken={searchToken}
          onOpen={openChat} onNew={newConversation}
          onUpdate={updateConversation} onDelete={deleteConversation}
          onCollapse={panel.toggle} onResizeStart={panel.startResize} pkg={pkg}
          onFork={onOpenProject && fork}
          learn={learn}
          cover={!collabMain && collabPanel}
        />
      )}
      {mobile && panel.open && <div className="m-scrim" onClick={panel.hide} />}
      <div className={`work ${mobile ? `m-${pane}` : ''}`}>
        {mobile && (
          <div className="m-switch" role="tablist">
            <button role="tab" aria-selected={pane === 'main'} className={pane === 'main' ? 'on' : ''} onClick={() => setPane('main')}>{view.kind === 'chat' ? t.rail.chat : view.kind === 'source' ? t.rail.source : t.rail.chat}</button>
            <button role="tab" aria-selected={pane === 'doc'} className={pane === 'doc' ? 'on' : ''} onClick={() => setPane('doc')}>{m.kind === 'slides' ? 'Slides' : m.kind === 'sheets' ? 'Sheets' : m.kind === 'reels' ? 'Video' : 'PDF'}</button>
          </div>
        )}
        {showCenter && <>
        <section className={`center ${chatDocked ? 'chat-vt' : ''}`} style={{ width: `${split}%` }}>
          {collabMain ? <div className="collab-main">{collabPanel}</div> : <>
          <header className="center-bar">
            {!panel.open && (view.kind === 'chat' || view.kind === 'source') && <button className="icon-btn sm" title={t.panel.expand} onClick={panel.toggle}><ISidebar /></button>}
            {view.kind === 'chat'
              ? <><IChat /> <span className="ellipsis">{chatTitle}</span>{conv && <span className="llm-tag">{llmName(conv.llm, llms)}</span>}<button className="icon-btn sm bar-end" title={t.chat.floatOn} onClick={() => float.set('open')}><IFloat /></button></>
              : view.kind === 'truth' ? <><ITruth /> {t.library.truth}</>
              : view.kind === 'history' ? <><IHistory /> {t.history.title}</>
              : view.kind === 'skills' ? <><ISkill /> {t.skills.title}</>
              : view.kind === 'plugins' ? <><IPlug /> {t.plugins.title}</>
              : view.kind === 'study' ? <><IBook /> {t.study.title}</>
              : view.kind === 'source' ? <><ICode /> {t.editor.title}</> : <><IImage /> {t.library.resources}</>}
          </header>
          {error && <div className="banner err" onClick={() => setError('')}>{error}</div>}
          {joining && <div className="viewonly-banner" role="status"><span className="spinner sm" /><span>{t.dock.viewOnly}</span></div>}
          {chatDocked && chatView}
          <fieldset className="viewonly" disabled={joining}>
          {view.kind === 'truth' && <TruthView path={path} m={m} setM={setManifest} pending={pending} setPending={setPending} />}
          {view.kind === 'history' && <HistoryView path={path} m={m} build={build} busy={ownBusy !== ''} cloud={!!sync?.cloudId} onError={setError} />}
          {view.kind === 'skills' && <div className="skills-view"><SkillsManager project={path} docTypes={projectDocTypes(m, docTypes)} onOpenGlobal={() => openSettings('skills')} /></div>}
          {view.kind === 'plugins' && <div className="skills-view"><PluginsManager project={path} onOpenGlobal={() => openSettings('plugins')} /></div>}
          {view.kind === 'study' && <StudyView path={path} llm={draftLlm || m.llm} item={view.item} onItem={(item) => setView({ kind: 'study', item })} onCite={openCite}
            onAsk={(q) => { setView({ kind: 'chat', conv: activeConv }); void kickoff(q); }} />}
          {view.kind === 'resources' && <ResourcesView path={path} m={m} setM={setManifest} pending={pending} setPending={setPending} onUse={attachResource} />}
          </fieldset>
          </>}
          {view.kind === 'source' && <SourceView path={path} m={m} build={build} target={view} showSwitcher={!panel.open} shared={shared} syncedAt={sync?.lastSync ?? 0} readOnly={joining || learn} comments={commentRev} onState={setSource}
            onPick={(p) => { setPicked(p); setCommentNonce((n) => n + 1); setCollab(true); }} />}
        </section>
        <div className="splitter" onMouseDown={startDrag} />
        </>}
        {m.kind === 'reels'
          ? <ReelsPanel path={path} m={m} build={build} onAttach={attachFromPdf} onPlugins={() => setView({ kind: 'plugins' })} statusSlot={statusSlot} />
          : m.kind === 'sheets'
          ? <SheetsPanel path={path} m={m} build={build} onAttach={attachFromPdf} onSource={openSource} readOnly={joining || learn} />
          : m.kind === 'slides'
          ? <SlidesPanel path={path} m={m} build={build} onAttach={attachFromPdf} onSource={openSource}
            canComment={shared && !joining} notes={notes} onChanged={() => setCommentRev((n) => n + 1)}
            onPageNumber={setViewPage} goTo={slideGo} viewers={viewers} viewPage={viewPage} onJump={jumpTo} />
          : <PdfPanel ref={pdf} path={path} name={m.name} build={build} onAttach={attachFromPdf}
            exam={m.kind === 'docs' && m.main === 'main.tex' && (m.template === 'de-thi' || m.docTypes?.includes('exam'))}
            onSource={(s) => openSource(s.file, s.line)} canComment={shared && !joining} statusSlot={statusSlot} fallbackFile={focusFile ?? m?.main ?? null} notes={notes} onChanged={() => setCommentRev((n) => n + 1)}
            focus={pdfFocus} onFocused={(found) => { if (!found) showInList(); }} onPageNumber={setViewPage} viewers={viewers} viewPage={viewPage} onJump={jumpTo} joining={joining} />}
        {float.state === 'open' && (
          <div className="chat-float chat-vt" role="dialog" aria-label={chatTitle}>
            <header className="chat-float-bar">
              <IChat /><span className="ellipsis">{chatTitle}</span>
              {conv && <span className="llm-tag">{llmName(conv.llm, llms)}</span>}
              <span className="bar-end">
                <button className="icon-btn sm" title={t.panel.newConversation} onClick={newConversation}><IPlus /></button>
                <button className="icon-btn sm" title={t.chat.floatDock} onClick={dock}><IExpand /></button>
                <button className="icon-btn sm" title={t.chat.floatHide} onClick={() => float.set('min')}><IChevron /></button>
              </span>
            </header>
            {chatView}
          </div>
        )}
        {float.state === 'min' && (
          <button className="chat-pill chat-vt" onClick={() => float.set('open')} title={t.chat.floatShow}>
            <IChat /><span className="ellipsis">{chatTitle}</span>
            {chatBadge?.kind === 'count' && <span className="chat-pill-badge">{chatBadge.value}</span>}
            {chatBadge?.kind === 'dot' && <span className={`chat-pill-dot ${chatBadge.tone}`} />}
          </button>
        )}
      </div>
      {dropHint && <div className="drop-hint">{dropHint}</div>}
      <UnsharedNotice m={m} onOpen={() => setView({ kind: 'truth' })} />
      {guide && tabOn && !guideSeen() && <Guide onClose={() => setGuide(false)} />}
      {tabOn && slot && createPortal(<>
        {canLearn && (
          <div className="learn-toggle" role="group">
            <button className={learn ? '' : 'on'} aria-pressed={!learn} title={t.learn.toggleOff} onClick={() => setLearn(false)}><REdit /> {t.learn.edit}</button>
            <button className={learn ? 'on' : ''} aria-pressed={learn} title={t.learn.toggle} onClick={() => setLearn(true)}><RBook /> {t.learn.learn}</button>
          </div>
        )}
        {m.kind !== 'reels' && <ShareMenu path={path} name={m.name} status={sync} setStatus={setSync} people={people} onOpenFile={(f) => openSource(f)} onFork={onOpenProject && fork} onJump={jumpTo} />}
      </>, slot)}
    </AppFrame>
  );
}
