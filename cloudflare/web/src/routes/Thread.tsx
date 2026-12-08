import { useState } from 'react';
import { addComment, can, deleteComment, plainBody, react, updateComment, type Comment, type Me, type ProjectInfo } from '../api';
import { t, when } from '../i18n';
import { button, primary } from './TopBar';

const EMOJIS = ['👍', '❤️', '🎉', '👀', '✅'];

export function Composer({ onSend, onCancel, initial = '', label = t.send }: { onSend: (text: string) => Promise<void>; onCancel?: () => void; initial?: string; label?: string }) {
  const [text, setText] = useState(initial);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState(false);
  const send = async () => {
    if (!text.trim()) return;
    setBusy(true);
    setError(false);
    try {
      await onSend(text.trim());
      setText('');
    } catch {
      setError(true);
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="grid gap-2">
      <textarea
        autoFocus
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => { if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) void send(); }}
        placeholder={t.writeComment}
        rows={3}
        className="w-full resize-y rounded-md border border-line bg-white px-3 py-2 text-sm outline-none focus:border-accent"
      />
      {error && <p className="text-xs text-red-600">{t.failed}</p>}
      <div className="flex justify-end gap-2">
        {onCancel && <button className={button} onClick={onCancel}>{t.cancel}</button>}
        <button className={primary} disabled={busy || !text.trim()} onClick={send}>{label}</button>
      </div>
    </div>
  );
}

function Bubble({ c, project, me, onChange }: { c: Comment; project: ProjectInfo; me: Me; onChange: () => void }) {
  const [editing, setEditing] = useState(false);
  const mine = c.author.id === me.id;
  const commenter = can(project.role, 'commenter');
  return (
    <div className="grid gap-1">
      <div className="flex items-baseline gap-2 text-xs">
        <span className="font-medium text-ink">{c.author.name}</span>
        <span className="text-muted">{when(c.createdAt)}</span>
      </div>
      {editing ? (
        <Composer initial={c.body} label={t.save} onCancel={() => setEditing(false)} onSend={async (body) => { await updateComment(project.id, c.id, { body }); setEditing(false); onChange(); }} />
      ) : (
        <p className="whitespace-pre-wrap text-sm">{plainBody(c.body)}</p>
      )}
      <div className="flex flex-wrap items-center gap-1 text-xs">
        {c.reactions.map((r) => (
          <button key={r.emoji} disabled={!commenter} onClick={async () => { await react(project.id, c.id, r.emoji); onChange(); }} className={`rounded-full border px-2 py-0.5 ${r.mine ? 'border-accent bg-accent/10' : 'border-line'}`}>
            {r.emoji} {r.count}
          </button>
        ))}
        {commenter && EMOJIS.filter((e) => !c.reactions.some((r) => r.emoji === e)).map((e) => (
          <button key={e} onClick={async () => { await react(project.id, c.id, e); onChange(); }} className="rounded-full px-1.5 py-0.5 opacity-40 hover:opacity-100">{e}</button>
        ))}
        <span className="flex-1" />
        {mine && !editing && <button className="text-muted hover:text-ink" onClick={() => setEditing(true)}>{t.edit}</button>}
        {(mine || project.role === 'owner') && (
          <button className="text-muted hover:text-red-600" onClick={async () => { if (confirm(t.confirmDelete)) { await deleteComment(project.id, c.id); onChange(); } }}>{t.remove}</button>
        )}
      </div>
    </div>
  );
}

export function Thread({ root, replies, project, me, onChange, onOpen }: { root: Comment; replies: Comment[]; project: ProjectInfo; me: Me; onChange: () => void; onOpen?: (path: string, line: number) => void }) {
  const [replying, setReplying] = useState(false);
  const commenter = can(project.role, 'commenter');
  return (
    <div className={`grid gap-3 rounded-xl border bg-white p-4 ${root.resolved ? 'border-line opacity-70' : 'border-line'}`}>
      <div className="flex items-center gap-2 text-xs text-muted">
        {onOpen ? (
          <button className="truncate hover:text-accent" onClick={() => onOpen(root.path, root.line)}>{t.line(root.path, root.line)}</button>
        ) : (
          <span className="truncate">{t.line(root.path, root.line)}</span>
        )}
        <span className="flex-1" />
        {root.resolved && <span className="rounded-full bg-sunken px-2 py-0.5">{t.resolved}</span>}
        {commenter && (
          <button className="hover:text-ink" onClick={async () => { await updateComment(project.id, root.id, { resolved: !root.resolved }); onChange(); }}>
            {root.resolved ? t.reopen : t.resolve}
          </button>
        )}
      </div>
      {root.quote && <blockquote className="border-l-2 border-line pl-3 text-xs text-muted">{root.quote}</blockquote>}
      <Bubble c={root} project={project} me={me} onChange={onChange} />
      {replies.map((r) => (
        <div key={r.id} className="border-l border-line pl-4">
          <Bubble c={r} project={project} me={me} onChange={onChange} />
        </div>
      ))}
      {commenter && (replying ? (
        <Composer onCancel={() => setReplying(false)} onSend={async (body) => { await addComment(project.id, { parentId: root.id, body }); setReplying(false); onChange(); }} />
      ) : (
        <button className="justify-self-start text-xs text-muted hover:text-accent" onClick={() => setReplying(true)}>{t.reply}</button>
      ))}
    </div>
  );
}

export function threads(comments: Comment[]) {
  const roots = comments.filter((c) => !c.parentId);
  const replies = (id: string) => comments.filter((c) => c.parentId === id).sort((a, b) => a.createdAt - b.createdAt);
  return roots.map((root) => ({ root, replies: replies(root.id) }));
}
