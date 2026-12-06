import { useKept } from '../../shared/kept';
import { useEffect, useRef, useState } from 'react';
import { ask } from '@tauri-apps/plugin-dialog';
import { syncApi } from '../../shared/api/client';
import { useAccount } from '../../shared/account';
import { timeAgo } from '../../shared/format';
import { useT } from '../../shared/i18n';
import { tint, useFaces } from '../../shared/people';
import type { Comment, SyncRole } from '../../shared/types';
import { ICheck, IDots, IEdit, IOutward, IReply, IRestore, ITrash } from '../../shared/ui/Icons';
import { Body, MentionBox, Reactions, handToAgents, plainBody, useMentionOptions } from './Thread';

const PAGE = /^(?:Page|Trang) (\S+) · /;

export const splitPage = (quote: string) => {
  const m = quote.match(PAGE);
  return m ? { page: m[1], quote: quote.slice(m[0].length) } : { page: '', quote };
};

type Faces = Record<string, { name: string; avatarUrl: string | null }>;

export function CommentRow({ c, path, reply, mine, canDelete, faces, busy, onOpen, onPreview, onChange, onDelete, onReact, onReply }: {
  c: Comment; path: string; reply?: boolean; mine: boolean; canDelete: boolean; busy: boolean; faces: Faces;
  onOpen: () => void; onPreview?: () => void; onChange: (patch: { body?: string; resolved?: boolean }) => void; onDelete: () => void;
  onReact: (emoji: string) => void; onReply?: () => void;
}) {
  const dict = useT();
  const t = dict.sync;
  const [editing, setEditing] = useState(false);
  const [menu, setMenu] = useState(false);
  const menuRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!menu) return;
    const close = (e: MouseEvent) => { if (!menuRef.current?.contains(e.target as Node)) setMenu(false); };
    const esc = (e: KeyboardEvent) => { if (e.key === 'Escape') setMenu(false); };
    document.addEventListener('mousedown', close);
    document.addEventListener('keydown', esc);
    return () => { document.removeEventListener('mousedown', close); document.removeEventListener('keydown', esc); };
  }, [menu]);
  const face = faces[c.author.id];
  const color = tint(c.author.id);
  const { page, quote } = splitPage(c.quote);
  return (
    <div className={`cm-row ${c.resolved ? 'done' : ''} ${reply ? 'reply' : ''}`}>
      <div className="cm-head">
        {face?.avatarUrl
          ? <img className="tl-face" src={face.avatarUrl} alt="" />
          : <span className="tl-face" style={{ background: color }}>{(c.author.name[0] || '?').toUpperCase()}</span>}
        <b className="ellipsis">{c.author.name}</b>
        <span className="tl-time" title={new Date(c.createdAt).toLocaleString(dict.locale)}>{timeAgo(c.createdAt)}</span>
        {c.resolved && !reply && <span className="hist-badge now">{t.commentResolved}</span>}
        {(mine || canDelete) && !editing && (
          <div className="cm-more" ref={menuRef}>
            <button className="icon-btn sm" disabled={busy} title={dict.panel.options} aria-label={dict.panel.options} aria-haspopup="menu" aria-expanded={menu} onClick={() => setMenu((v) => !v)}><IDots /></button>
            {menu && (
              <div className="menu" role="menu">
                {mine && <button role="menuitem" onClick={() => { setMenu(false); setEditing(true); }}><IEdit size={13} /> {t.commentEdit}</button>}
                {canDelete && <button role="menuitem" className="danger" onClick={() => { setMenu(false); onDelete(); }}><ITrash size={13} /> {t.commentDelete}</button>}
              </div>
            )}
          </div>
        )}
      </div>
      {editing ? (
        <MentionBox
          path={path} placeholder={t.commentPlaceholder} autoFocus busy={busy} submitLabel={t.commentSave}
          initial={plainBody(c.body)} initialPicks={c.mentions}
          onCancel={() => setEditing(false)}
          onSubmit={async (body) => { setEditing(false); if (body !== c.body) onChange({ body }); return true; }}
        />
      ) : (
        <>
          <div className="cm-body"><Body text={c.body} /></div>
          {!reply && (
            <button className="cm-context" onClick={onOpen} title={t.commentAt(c.path, c.line)}>
              <span className="cm-where"><span className="ellipsis">{c.path.split(/[\\/]/).pop()}</span><span className="cm-line">· {page ? dict.pdf.pageRef(page) : t.commentOnLine(c.line)}</span></span>
              {quote && <span className="cm-quote">{quote}</span>}
            </button>
          )}
          <div className="cm-acts">
            <Reactions c={c} busy={busy} onReact={onReact} />
            {onPreview && <button className="cm-icon" onClick={onPreview} title={t.commentPreview} aria-label={t.commentPreview}><IOutward size={14} /></button>}
            {onReply && <button className="cm-icon" disabled={busy} onClick={onReply} title={t.commentReply} aria-label={t.commentReply}><IReply size={14} /></button>}
            {!reply && (
              <button className="cm-icon ok" disabled={busy} onClick={() => onChange({ resolved: !c.resolved })} title={c.resolved ? t.commentReopen : t.commentResolve} aria-label={c.resolved ? t.commentReopen : t.commentResolve}>
                {c.resolved ? <IRestore size={14} /> : <ICheck size={14} />}
              </button>
            )}
          </div>
        </>
      )}
    </div>
  );
}

export function CommentThread({ root, replies, path, faces, busy, role, run, onOpen, onPreview, onRemove }: {
  root: Comment; replies: Comment[]; path: string; faces: Faces; busy: boolean; role: SyncRole | null;
  run: (f: () => Promise<unknown>) => Promise<boolean>; onOpen: (file: string, line: number) => void; onRemove: (c: Comment) => void;
  onPreview?: (c: Comment) => void;
}) {
  const t = useT().sync;
  const { account } = useAccount();
  const { canAgents } = useMentionOptions(path);
  const [replying, setReplying] = useState(false);
  const [note, setNote] = useState('');
  useEffect(() => { if (!note) return; const id = setTimeout(() => setNote(''), 6000); return () => clearTimeout(id); }, [note]);

  const prompt = (body: string) => t.agentPrompt(root.path, root.line, splitPage(root.quote).quote, body, account?.name ?? '');
  const announce = (names: string[], c: Comment) => {
    if (names.length) setNote(t.agentAsked(names.join(', ')));
    else if (c.mentions.some((m) => m.kind === 'agent') && !canAgents) setNote(t.agentNeedEditor);
  };
  const row = (c: Comment, reply: boolean) => (
    <CommentRow
      key={c.id} c={c} path={path} reply={reply} faces={faces} busy={busy}
      mine={!!account && c.author.id === account.id}
      canDelete={!!account && (c.author.id === account.id || role === 'owner')}
      onOpen={() => onOpen(c.path, c.line)}
      onPreview={!reply && onPreview && !c.resolved && c.quote ? () => onPreview(c) : undefined}
      onChange={(patch) => void run(async () => {
        const next = await syncApi.commentEdit(path, c.id, patch.body, patch.resolved);
        if (patch.body) {
          const fresh = { ...next, mentions: next.mentions.filter((m) => !c.mentions.some((o) => o.kind === m.kind && o.id === m.id)) };
          announce(handToAgents(path, fresh, root, canAgents, prompt), fresh);
        }
      })}
      onDelete={() => onRemove(c)}
      onReact={(emoji) => void run(() => syncApi.commentReact(path, c.id, emoji))}
      onReply={reply ? undefined : () => setReplying(true)}
    />
  );

  return (
    <div className="cm-thread">
      {row(root, false)}
      {replies.length > 0 && <div className="cm-replies">{replies.map((r) => row(r, true))}</div>}
      {replying && (
        <div className="cm-reply-box">
          <MentionBox
            path={path} autoFocus busy={busy} placeholder={t.commentReplyPlaceholder} submitLabel={t.commentReply}
            onCancel={() => setReplying(false)}
            onSubmit={async (body) => {
              let posted: Comment | null = null;
              const ok = await run(async () => { posted = await syncApi.commentReply(path, root.id, body); });
              if (ok && posted) { announce(handToAgents(path, posted, root, canAgents, prompt), posted); setReplying(false); }
              return ok;
            }}
          />
        </div>
      )}
      {note && <div className="cm-note">{note}</div>}
    </div>
  );
}

export const groupThreads = (items: Comment[]) => {
  const replies = new Map<string, Comment[]>();
  for (const c of items) if (c.parentId) replies.set(c.parentId, [...(replies.get(c.parentId) ?? []), c]);
  for (const list of replies.values()) list.sort((a, b) => a.createdAt - b.createdAt);
  return { roots: items.filter((c) => !c.parentId), replies: (id: string) => replies.get(id) ?? [] };
};

export function CommentList({ path, file, line, quote, refresh, onOpen, onPreview, onAdded }: {
  path: string; file: string | null; line: number; quote: string; refresh: number;
  onOpen: (file: string, line: number) => void; onPreview?: (c: Comment) => void; onAdded?: () => void;
}) {
  const dict = useT();
  const t = dict.sync;
  const { account } = useAccount();
  const faces = useFaces(path, true);
  const { canAgents } = useMentionOptions(path);
  const [items, setItems] = useKept<Comment[] | null>(`collab:comments:${path}:${file ?? ''}`, null);
  const [role, setRole] = useKept<SyncRole | null>(`collab:role:${path}`, null);
  const [showResolved, setShowResolved] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [note, setNote] = useState('');

  const load = () => syncApi.comments(path, file).then(setItems).catch((e) => setError(String(e)));
  useEffect(() => { void load(); }, [path, file, refresh]);
  useEffect(() => { syncApi.members(path).then((m) => setRole(m.role)).catch(() => {}); }, [path, refresh]);
  useEffect(() => { if (!note) return; const id = setTimeout(() => setNote(''), 6000); return () => clearTimeout(id); }, [note]);

  const run = async (f: () => Promise<unknown>) => {
    setBusy(true); setError('');
    try { await f(); await load(); return true; } catch (e) { setError(String(e)); return false; } finally { setBusy(false); }
  };

  const remove = async (c: Comment) => {
    if (!(await ask(t.commentDeleteConfirm, { kind: 'warning' }))) return;
    await run(() => syncApi.commentDelete(path, c.id));
  };

  const { roots, replies } = groupThreads(items ?? []);
  const shown = roots.filter((c) => c.resolved === showResolved);
  const resolvedCount = roots.filter((c) => c.resolved).length;

  return (
    <>
      {error && <div className="banner err" onClick={() => setError('')}>{error}</div>}
      {file ? (
        <div className="cm-compose">
          <MentionBox
            path={path} busy={busy} placeholder={t.commentPlaceholder} submitLabel={t.commentSend}
            foot={t.commentAt(file, line)}
            onSubmit={async (body) => {
              let posted: Comment | null = null;
              const ok = await run(async () => { posted = await syncApi.commentAdd(path, file, line, quote, body); onAdded?.(); });
              if (ok && posted) {
                const p: Comment = posted;
                const names = handToAgents(path, p, p, canAgents, (b) => t.agentPrompt(file, line, quote, b, account?.name ?? ''));
                if (names.length) setNote(t.agentAsked(names.join(', ')));
                else if (p.mentions.some((m) => m.kind === 'agent')) setNote(t.agentNeedEditor);
              }
              return ok;
            }}
          />
          {note && <div className="cm-note">{note}</div>}
        </div>
      ) : <p className="share-note">{t.commentNeedEditor}</p>}

      <div className="cm-filter" role="tablist">
        <button role="tab" aria-selected={!showResolved} className={!showResolved ? 'on' : ''} onClick={() => setShowResolved(false)}>{t.commentShowOpen}</button>
        <button role="tab" aria-selected={showResolved} className={showResolved ? 'on' : ''} onClick={() => setShowResolved(true)}>{t.commentShowResolved} · {resolvedCount}</button>
      </div>

      {items === null
        ? <div className="muted hist-loading">{dict.common.loading}</div>
        : !shown.length
          ? <p className="share-note">{t.commentsEmpty}</p>
          : (
            <div className="cm-list">
              {shown.map((c) => (
                <CommentThread
                  key={c.id} root={c} replies={replies(c.id)} path={path} faces={faces} busy={busy} role={role}
                  run={run} onOpen={onOpen} onPreview={onPreview} onRemove={(x) => void remove(x)}
                />
              ))}
            </div>
          )}
    </>
  );
}
