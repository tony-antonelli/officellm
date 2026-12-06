import { useKept } from '../../shared/kept';
import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { ask } from '@tauri-apps/plugin-dialog';
import { syncApi } from '../../shared/api/client';
import { useAccount } from '../../shared/account';
import { useT } from '../../shared/i18n';
import { useFaces } from '../../shared/people';
import type { Comment, SyncRole } from '../../shared/types';
import { CommentThread, groupThreads, splitPage } from './Comments';
import { MentionBox, handToAgents, useMentionOptions } from './Thread';

export type MarginDraft = { file: string; line: number; quote: string; page: number; y: number };
export type MarginLayout = { tops: Record<string, number | null>; left: number; room: number };

const GAP = 8;

export default function MarginComments({ host, path, notes, draft, layout, focus, onLayout, onChanged, onCancel, onOpen }: {
  focus?: { id: string; nonce: number } | null;
  host: HTMLElement; path: string; notes: Comment[]; draft: MarginDraft | null; layout: MarginLayout | null;
  onLayout: () => void; onChanged: () => void; onCancel: () => void; onOpen: (file: string, line: number) => void;
}) {
  const dict = useT();
  const t = dict.sync;
  const { account } = useAccount();
  const faces = useFaces(path, true);
  const [role, setRole] = useKept<SyncRole | null>(`collab:role:${path}`, null);
  const { canAgents } = useMentionOptions(path);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const [active, setActive] = useState<string | null>(null);
  const cards = useRef(new Map<string, HTMLDivElement>());

  useEffect(() => { syncApi.members(path).then((m) => setRole(m.role)).catch(() => {}); }, [path]);
  useEffect(() => { setError(''); if (draft) setActive('draft'); }, [draft]);
  useEffect(() => { onLayout(); }, [notes, draft]);
  useEffect(() => { if (focus) setActive(focus.id); }, [focus?.nonce]);

  const { roots, replies } = groupThreads(notes);
  const shown = roots.filter((c) => layout?.tops[c.id] != null);
  const want = (id: string) => layout?.tops[id] ?? 0;

  useLayoutEffect(() => {
    const ids = [...shown.map((c) => c.id), ...(draft && layout?.tops.draft != null ? ['draft'] : [])];
    ids.sort((a, b) => want(a) - want(b));
    const pivot = active && ids.includes(active) ? ids.indexOf(active) : -1;
    const place = new Map<string, number>();
    if (pivot >= 0) {
      place.set(ids[pivot], want(ids[pivot]));
      let floor = want(ids[pivot]) + (cards.current.get(ids[pivot])?.offsetHeight ?? 0) + GAP;
      for (let i = pivot + 1; i < ids.length; i++) { const top = Math.max(want(ids[i]), floor); place.set(ids[i], top); floor = top + (cards.current.get(ids[i])?.offsetHeight ?? 0) + GAP; }
      let ceil = want(ids[pivot]);
      for (let i = pivot - 1; i >= 0; i--) { const h = cards.current.get(ids[i])?.offsetHeight ?? 0; const top = Math.min(want(ids[i]), ceil - h - GAP); place.set(ids[i], top); ceil = top; }
    } else {
      let floor = -Infinity;
      for (const id of ids) { const top = Math.max(want(id), floor); place.set(id, top); floor = top + (cards.current.get(id)?.offsetHeight ?? 0) + GAP; }
    }
    for (const [id, top] of place) { const el = cards.current.get(id); if (el) el.style.top = `${Math.max(0, top)}px`; }
  });

  if (!layout) return null;
  const width = Math.max(220, Math.min(300, layout.room));
  const ref = (id: string) => (el: HTMLDivElement | null) => { if (el) cards.current.set(id, el); else cards.current.delete(id); };

  const run = async (f: () => Promise<unknown>, added = false) => {
    setBusy(true); setError('');
    try { await f(); if (added) onCancel(); onChanged(); return true; } catch (e) { setError(String(e)); return false; } finally { setBusy(false); }
  };
  const send = async (text: string) => {
    if (!draft) return false;
    const d = draft;
    let posted: Comment | null = null;
    const ok = await run(async () => { posted = await syncApi.commentAdd(path, d.file, d.line, d.quote, text); }, true);
    if (ok && posted) {
      const p: Comment = posted;
      handToAgents(path, p, p, canAgents, (b) => t.agentPrompt(d.file, d.line, splitPage(d.quote).quote, b, account?.name ?? ''));
    }
    return ok;
  };
  const remove = async (c: Comment) => {
    if (!(await ask(t.commentDeleteConfirm, { kind: 'warning' }))) return;
    await run(() => syncApi.commentDelete(path, c.id));
  };

  return createPortal(
    <div className="mc-col" style={{ left: layout.left, width }}>
      {shown.map((c) => (
        <div key={c.id} ref={ref(c.id)} className={`mc-card ${active === c.id ? 'on' : ''} ${focus?.id === c.id ? 'flash' : ''}`} onMouseDown={() => setActive(c.id)}>
          <CommentThread
            root={c} replies={replies(c.id)} path={path} faces={faces} busy={busy} role={role}
            run={(f) => run(f)} onOpen={onOpen} onRemove={(x) => void remove(x)}
          />
        </div>
      ))}
      {draft && layout.tops.draft != null && (
        <div ref={ref('draft')} className="mc-card on draft" onMouseDown={() => setActive('draft')}>
          {draft.quote && <blockquote className="cm-quote">{draft.quote}</blockquote>}
          <MentionBox
            path={path} autoFocus rows={3} busy={busy} placeholder={t.commentPlaceholder} submitLabel={t.commentSend}
            foot={<span title={t.commentAt(draft.file, draft.line)}>{t.commentAt(draft.file, draft.line)}</span>}
            onCancel={onCancel} onSubmit={send}
          />
          {error && <div className="mc-err">{error}</div>}
        </div>
      )}
    </div>,
    host,
  );
}
