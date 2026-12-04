// Không gian một dự án: sidebar (hội thoại, nguồn tin cậy, tài nguyên), khung giữa, PDF bên phải.
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { revealItemInDir } from '@tauri-apps/plugin-opener';
import { api, llmName, timeAgo, type BuildState, type Conversation, type Llm, type Manifest, type Resource } from '../lib/api';
import { Thread, setProjectRoot } from '../lib/thread.js';
import ChatView, { assetUrl, isImagePath, type Attachment } from './ChatView';
import PdfPanel, { type PdfHandle } from './PdfPanel';
import { ResourcesView, TruthView, type Pending } from './Library';
import { IBack, IChat, IDots, IImage, IPin, IPlus, IReveal, ISearch, ISpark, ITrash, ITruth } from './Icons';

type View = { kind: 'chat'; conv: string | null } | { kind: 'truth' } | { kind: 'resources' };
type Store = { el: HTMLDivElement; thread: any; loaded: boolean };

const SUGGEST = ['Viết tiếp một chương từ nguồn tin cậy', 'Sửa văn phong, chính tả', 'Rà quy cách trình bày', 'Thêm hình, bảng, số liệu'];

export default function Workspace({ path, llms, onHome }: { path: string; llms: Llm[]; onHome: () => void }) {
  const [m, setM] = useState<Manifest | null>(null);
  const [error, setError] = useState('');
  const [build, setBuild] = useState<BuildState | null>(null);
  const [view, setView] = useState<View>({ kind: 'chat', conv: null });
  const [running, setRunning] = useState<Set<string>>(new Set());
  const [waiting, setWaiting] = useState<Set<string>>(new Set());
  const [unread, setUnread] = useState<Set<string>>(new Set());
  const [attachments, setAttachments] = useState<Attachment[]>([]);
  const [draftLlm, setDraftLlm] = useState('');
  const [pending, setPending] = useState<Pending | null>(null);
  const [q, setQ] = useState('');
  const [showArchived, setShowArchived] = useState(false);
  const [menu, setMenu] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [dropHint, setDropHint] = useState('');
  const [split, setSplit] = useState(() => Number(localStorage.getItem('officellm.split') || 44));

  const pdf = useRef<PdfHandle>(null);
  const stores = useRef(new Map<string, Store>());
  const scroller = useRef<HTMLDivElement | null>(null);
  const viewRef = useRef(view);
  viewRef.current = view;

  const activeConv = view.kind === 'chat' ? view.conv : null;

  // ---------------------------------------------------------------- mở dự án
  useEffect(() => {
    setProjectRoot(path);
    api.openProject(path).then((mm) => { setM(mm); setDraftLlm(mm.llm); }).catch((e) => setError(String(e)));
    api.watch(path).then(setBuild).catch((e) => setError(String(e)));
    api.chatRunning().then((ids) => setRunning(new Set(ids)));
    return () => { api.unwatch(path); };
  }, [path]);

  // ---------------------------------------------------------------- luồng tin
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

  const toAssets = (evs: any[]) => evs.map((e) => (e.kind === 'user'
    ? { ...e, images: (e.images || []).map(assetUrl), attachments: (e.attachments || []).map((a: any) => ({ ...a, url: a.url && (a.kind === 'file' ? null : assetUrl(a.url)) })) }
    : e));

  const mount = useCallback((el: HTMLDivElement) => {
    scroller.current = el;
    const conv = viewRef.current.kind === 'chat' ? viewRef.current.conv : null;
    if (!conv) {
      // hội thoại mới: thẻ hỏi mục đích
      const draft = storeFor('__draft__');
      if (!draft.loaded) { draft.thread.contextDraft(SUGGEST); draft.loaded = true; }
      el.replaceChildren(draft.el);
      return;
    }
    const s = storeFor(conv);
    el.replaceChildren(s.el);
    if (!s.loaded) {
      s.loaded = true;
      api.readHistory(path, conv).then((evs) => { s.thread.replay(toAssets(evs)); if (running.has(conv)) s.thread.setBusy(true); s.thread.scroll(true); });
    } else s.thread.scroll(true);
    setUnread((u) => { const n = new Set(u); n.delete(conv); return n; });
  }, [path, running, storeFor]);

  const noteEdit = (name: string, input: any) => {
    const files: string[] = input?.changes ? input.changes.map((c: any) => c.path) : [input?.file_path || input?.notebook_path || ''];
    if (!/^(Edit|MultiEdit|Write|NotebookEdit)$/.test(name)) return;
    if (files.some((f) => f && f.startsWith(path) && !f.includes('/.officellm/') && !f.endsWith('AGENTS.md'))) pdf.current?.pane()?.noteAiEdit();
  };

  useEffect(() => {
    const un = listen<{ conv: string; ev: any }>('chat', ({ payload: { conv, ev } }) => {
      const s = stores.current.get(conv);
      const t = s?.thread;
      const mutate = (set: typeof setRunning, add: boolean) => set((x) => { const n = new Set(x); if (add) n.add(conv); else n.delete(conv); return n; });
      switch (ev.k) {
        case 'start': mutate(setRunning, true); t?.setBusy(true); break;
        case 'session': break;
        case 'text_start': t?.textStart(); break;
        case 'text_delta': t?.textDelta(ev.text); break;
        case 'text_end': t?.endText(); break;
        case 'thinking_start': t?.thinkingStart(); break;
        case 'thinking_delta': t?.thinkingDelta(ev.text); break;
        case 'thinking_end': t?.thinkingEnd(); break;
        case 'thinking': t?.thinking(ev.text); break;
        case 'assistant': t?.assistant(ev.text); break;
        case 'tool': t?.tool(ev.id, ev.name, ev.input); noteEdit(ev.name, ev.input); break;
        case 'tool_result': t?.toolResult(ev.id, ev.text, ev.isError, ev.images || []); break;
        case 'permission':
          mutate(setWaiting, true);
          t?.permission({ id: ev.id, tool_name: ev.tool, input: ev.input, description: ev.description || '' },
            (behavior: 'allow' | 'deny', always: boolean) => api.chatPermission({ conv, id: ev.id, behavior, always }));
          break;
        case 'permission_resolved': mutate(setWaiting, false); t?.permissionResolved(ev.id, ev.behavior, ev.always); break;
        case 'meta': t?.endText(); t?.planFinish(); if (ev.text) t?.meta(ev.text); break;
        case 'error': t?.error(ev.text); break;
        case 'end':
          mutate(setRunning, false); mutate(setWaiting, false);
          t?.endText(); t?.setBusy(false);
          if (ev.stderr) t?.error(ev.stderr);
          if (!(viewRef.current.kind === 'chat' && viewRef.current.conv === conv)) setUnread((u) => new Set(u).add(conv));
          api.openProject(path).then(setM);
          break;
      }
    });
    const ub = listen<BuildState>('build', ({ payload }) => { if (payload.project === path) setBuild(payload); });
    return () => { un.then((f) => f()); ub.then((f) => f()); };
  }, [path]);

  // ---------------------------------------------------------------- gửi
  const onSend = async (prompt: string, display: any, files: { path: string; name: string; mime?: string }[]) => {
    if (!m) return;
    let conv = activeConv;
    if (!conv) {
      const draft = stores.current.get('__draft__');
      const firstLine = (display.text || '').split('\n')[0].slice(0, 120) || 'Trao đổi về bài viết';
      const purpose = draft?.thread.takeDraftPurpose(firstLine) || firstLine;
      try {
        const c = await api.createConversation(path, draftLlm || m.llm, purpose);
        conv = c.id;
        // thẻ nháp thành luồng của hội thoại mới
        if (draft) { stores.current.set(c.id, { ...draft, loaded: true }); stores.current.delete('__draft__'); }
        setM((mm) => (mm ? { ...mm, conversations: [c, ...mm.conversations] } : mm));
        setView({ kind: 'chat', conv: c.id });
      } catch (e) { setError(String(e)); return; }
    }
    const s = storeFor(conv);
    s.thread.user(display.text, (display.attachments || []).map((a: any) => ({ ...a, url: a.kind === 'file' ? null : assetUrl(a.url) })), (display.images || []).map(assetUrl));
    s.thread.setBusy(true);
    try { await api.chatSend({ path, conv, prompt, files, display }); }
    catch (e) { s.thread.error(String(e)); s.thread.setBusy(false); }
  };

  const onUseResource = (r: Resource) => {
    if (r.kind === 'link') {
      setAttachments((a) => [...a, { id: r.id, type: 'text', page: 0, label: '-', section: '', text: `Link tài nguyên "${r.title}": ${r.url}${r.description ? ` — ${r.description}` : ''}` } as any]);
    } else {
      const abs = `${path}/${r.path}`;
      setAttachments((a) => [...a, { id: r.id, type: 'file', path: abs, name: r.title || r.path, size: 0, isImage: isImagePath(abs), preview: isImagePath(abs) ? assetUrl(abs) : undefined }]);
    }
    setView({ kind: 'chat', conv: activeConv });
  };

  // ---------------------------------------------------------------- kéo thả tệp
  useEffect(() => {
    const un = getCurrentWebview().onDragDropEvent(async (e) => {
      const p = e.payload as any;
      if (p.type === 'leave') { setDropHint(''); return; }
      const pos = p.position ? { x: p.position.x / devicePixelRatio, y: p.position.y / devicePixelRatio } : null;
      const target = pos ? (document.elementFromPoint(pos.x, pos.y) as HTMLElement | null)?.closest('[data-drop]')?.getAttribute('data-drop') : null;
      if (p.type === 'over' || p.type === 'enter') {
        setDropHint(target === 'truth' ? 'Thả để gắn làm nguồn tin cậy' : target === 'resources' ? 'Thả để thêm vào tài nguyên' : target === 'chat' ? 'Thả để đính kèm vào tin nhắn' : '');
        return;
      }
      if (p.type !== 'drop') return;
      setDropHint('');
      const paths: string[] = p.paths || [];
      if (!paths.length) return;
      if (target === 'truth') setPending({ mode: 'truth', paths });
      else if (target === 'resources') setPending({ mode: 'res-files', paths });
      else if (target === 'chat') {
        const info = await api.fileInfo(paths);
        setAttachments((a) => [...a, ...info.filter((f) => !f.isDir).map((f) => ({
          id: Math.random().toString(36).slice(2), type: 'file' as const, path: f.path, name: f.path.split('/').pop() || f.path, size: f.size,
          isImage: isImagePath(f.path), preview: isImagePath(f.path) ? assetUrl(f.path) : undefined,
        }))]);
      }
    });
    return () => { un.then((f) => f()); };
  }, []);

  // tệp thả vào sidebar hay khung khác khi đang ở chat: chuyển sang màn tương ứng để hiện hộp thoại
  useEffect(() => { if (pending && view.kind === 'chat') setView({ kind: pending.mode === 'truth' ? 'truth' : 'resources' }); }, [pending]);

  // ---------------------------------------------------------------- chia khung
  const dragSplit = (e: React.MouseEvent) => {
    e.preventDefault();
    const box = (e.currentTarget.parentElement as HTMLElement).getBoundingClientRect();
    const move = (ev: MouseEvent) => { const v = Math.min(70, Math.max(28, ((ev.clientX - box.left) / box.width) * 100)); setSplit(v); localStorage.setItem('officellm.split', String(v)); };
    const up = () => { window.removeEventListener('mousemove', move); window.removeEventListener('mouseup', up); document.body.classList.remove('resizing'); };
    document.body.classList.add('resizing');
    window.addEventListener('mousemove', move);
    window.addEventListener('mouseup', up);
  };

  const convs = useMemo(() => (m?.conversations || [])
    .filter((c) => (showArchived ? c.archived : !c.archived))
    .filter((c) => !q || `${c.title} ${c.purpose} ${c.last}`.toLowerCase().includes(q.toLowerCase()))
    .sort((a, b) => Number(b.pinned) - Number(a.pinned) || b.updated - a.updated), [m, q, showArchived]);
  const conv = m?.conversations.find((c) => c.id === activeConv) || null;
  const archivedCount = (m?.conversations || []).filter((c) => c.archived).length;

  const convOp = (c: Conversation, patch: { title?: string; pinned?: boolean; archived?: boolean }) =>
    api.op(path, { op: 'updateConversation', id: c.id, ...patch }).then(setM);
  const delConv = (c: Conversation) => {
    if (running.has(c.id)) return;
    if (!confirm(`Xoá hội thoại "${c.title}"? Lịch sử trong OfficeLLM sẽ mất (phiên của ${llmName(c.llm)} vẫn còn trong CLI).`)) return;
    api.op(path, { op: 'deleteConversation', id: c.id }).then((mm) => { setM(mm); stores.current.delete(c.id); if (activeConv === c.id) setView({ kind: 'chat', conv: null }); });
  };
  const newConv = () => {
    stores.current.delete('__draft__');
    setAttachments([]);
    setView({ kind: 'chat', conv: null });
    if (viewRef.current.kind === 'chat' && viewRef.current.conv === null && scroller.current) mount(scroller.current);
  };

  if (error && !m) return <div className="fatal"><p>{error}</p><button className="btn" onClick={onHome}>Về trang chủ</button></div>;
  if (!m) return <div className="fatal muted">Đang mở dự án…</div>;

  return (
    <div className="shell">
      <aside className="sidebar">
        <div className="drag-strip" data-tauri-drag-region />
        <button className="back" onClick={onHome}><IBack /> Trang chủ</button>
        <div className="proj-title" title={path}>
          <div className="proj-name ellipsis">{m.name}</div>
          <button className="icon-btn" title="Mở thư mục dự án" onClick={() => revealItemInDir(`${path}/officellm.json`)}><IReveal /></button>
        </div>
        <nav className="nav">
          <button className={`nav-item ${view.kind === 'truth' ? 'active' : ''}`} onClick={() => setView({ kind: 'truth' })}>
            <ITruth /> Nguồn tin cậy <span className="count">{m.truth.length}</span>
          </button>
          <button className={`nav-item ${view.kind === 'resources' ? 'active' : ''}`} onClick={() => setView({ kind: 'resources' })}>
            <IImage /> Tài nguyên <span className="count">{m.resources.length}</span>
          </button>
        </nav>
        <div className="side-label row">
          <span>Hội thoại</span>
          <button className="icon-btn sm" title="Hội thoại mới" onClick={newConv}><IPlus /></button>
        </div>
        <div className="conv-search"><ISearch size={14} /><input placeholder="Tìm hội thoại…" value={q} onChange={(e) => setQ(e.target.value)} /></div>
        <div className="conv-list">
          <button className={`conv new ${view.kind === 'chat' && !activeConv ? 'active' : ''}`} onClick={newConv}>
            <ISpark size={14} /> <span>Hội thoại mới</span>
          </button>
          {convs.map((c) => (
            <div key={c.id} className={`conv ${activeConv === c.id ? 'active' : ''}`} onClick={() => { if (activeConv !== c.id) { setAttachments([]); setView({ kind: 'chat', conv: c.id }); } }}>
              <span className={`conv-dot ${waiting.has(c.id) ? 'wait' : running.has(c.id) ? 'run' : unread.has(c.id) ? 'unread' : ''}`} />
              <div className="conv-main">
                {renaming === c.id
                  ? <input className="edit-input" autoFocus defaultValue={c.title} onClick={(e) => e.stopPropagation()}
                      onBlur={(e) => { setRenaming(null); if (e.target.value.trim() && e.target.value !== c.title) convOp(c, { title: e.target.value.trim() }); }}
                      onKeyDown={(e) => { if (e.key === 'Enter') (e.target as HTMLInputElement).blur(); if (e.key === 'Escape') setRenaming(null); }} />
                  : <div className="conv-title ellipsis">{c.pinned && <IPin size={11} />} {c.title || 'Hội thoại'}</div>}
                <div className="conv-sub ellipsis">{waiting.has(c.id) ? 'Chờ bạn cho phép' : running.has(c.id) ? 'Đang làm…' : `${llmName(c.llm)} · ${timeAgo(c.updated)}`}</div>
              </div>
              <button className="icon-btn sm conv-more" onClick={(e) => { e.stopPropagation(); setMenu(menu === c.id ? null : c.id); }}><IDots /></button>
              {menu === c.id && (
                <div className="menu" onMouseLeave={() => setMenu(null)} onClick={(e) => e.stopPropagation()}>
                  <button onClick={() => { setMenu(null); setRenaming(c.id); }}>Đổi tên</button>
                  <button onClick={() => { setMenu(null); convOp(c, { pinned: !c.pinned }); }}>{c.pinned ? 'Bỏ ghim' : 'Ghim'}</button>
                  <button onClick={() => { setMenu(null); convOp(c, { archived: !c.archived }); }}>{c.archived ? 'Bỏ lưu trữ' : 'Lưu trữ'}</button>
                  <button className="danger" disabled={running.has(c.id)} onClick={() => { setMenu(null); delConv(c); }}><ITrash size={13} /> Xoá</button>
                </div>
              )}
            </div>
          ))}
          {archivedCount > 0 && (
            <button className="link-btn" onClick={() => setShowArchived((v) => !v)}>{showArchived ? '← Hội thoại đang dùng' : `Đã lưu trữ (${archivedCount})`}</button>
          )}
        </div>
      </aside>

      <div className="work">
        <section className="center" style={{ width: `${split}%` }}>
          <header className="center-bar" data-tauri-drag-region>
            {view.kind === 'chat'
              ? <><IChat /> <span className="ellipsis">{conv ? conv.title : 'Hội thoại mới'}</span>{conv && <span className="llm-tag">{llmName(conv.llm)}</span>}</>
              : view.kind === 'truth' ? <><ITruth /> Nguồn tin cậy</> : <><IImage /> Tài nguyên</>}
          </header>
          {error && <div className="banner err" onClick={() => setError('')}>{error}</div>}
          {view.kind === 'chat' && (
            <ChatView
              path={path} conv={conv} llms={llms} draftLlm={draftLlm || m.llm} setDraftLlm={setDraftLlm}
              mount={mount} running={!!activeConv && running.has(activeConv)} waiting={!!activeConv && waiting.has(activeConv)}
              attachments={attachments} setAttachments={setAttachments}
              onSend={onSend} onStop={() => activeConv && api.chatStop(activeConv)}
            />
          )}
          {view.kind === 'truth' && <TruthView path={path} m={m} setM={setM} pending={pending} setPending={setPending} />}
          {view.kind === 'resources' && <ResourcesView path={path} m={m} setM={setM} pending={pending} setPending={setPending} onUse={onUseResource} />}
        </section>
        <div className="splitter" onMouseDown={dragSplit} />
        <PdfPanel ref={pdf} path={path} name={m.name} build={build}
          onAttach={(a, update) => {
            setAttachments((x) => (update ? x.map((y) => (y.id === a.id ? { ...a } : y)) : [...x, { ...a }]));
            if (viewRef.current.kind !== 'chat') setView({ kind: 'chat', conv: activeConv });
          }} />
      </div>
      {dropHint && <div className="drop-hint">{dropHint}</div>}
    </div>
  );
}
