import { useEffect, useRef, useState } from 'react';
import { ask } from '@tauri-apps/plugin-dialog';
import { syncApi } from '../../shared/api/client';
import { useAccount } from '../../shared/account';
import { timeAgo } from '../../shared/format';
import { useT } from '../../shared/i18n';
import { tint, useFaces } from '../../shared/people';
import type { Comment, SyncRole } from '../../shared/types';
import { ICheck, IEdit, IRestore, ITrash } from '../../shared/ui/Icons';

const PAGE = /^(?:Page|Trang) (\S+) · /;

export const splitPage = (quote: string) => {
  const m = quote.match(PAGE);
  return m ? { page: m[1], quote: quote.slice(m[0].length) } : { page: '', quote };
};

export function CommentRow({ c, mine, canDelete, faces, busy, onOpen, onChange, onDelete }: {
  c: Comment; mine: boolean; canDelete: boolean; busy: boolean;
  faces: Record<string, { name: string; avatarUrl: string | null }>;
  onOpen: () => void; onChange: (patch: { body?: string; resolved?: boolean }) => void; onDelete: () => void;
}) {
  const dict = useT();
  const t = dict.sync;
  const [editing, setEditing] = useState(false);
  const [draft, setDraft] = useState(c.body);
  const face = faces[c.author.id];
  const color = tint(c.author.id);
  const { page, quote } = splitPage(c.quote);
  const save = () => {
    const body = draft.trim();
    if (!body || body === c.body) { setEditing(false); return; }
    setEditing(false);
    onChange({ body });
  };
  return (
    <div className={`cm-row ${c.resolved ? 'done' : ''}`}>
      <div className="cm-head">
        {face?.avatarUrl
          ? <img className="tl-face" src={face.avatarUrl} alt="" />
          : <span className="tl-face" style={{ background: color }}>{(c.author.name[0] || '?').toUpperCase()}</span>}
        <b className="ellipsis">{c.author.name}</b>
        <span className="tl-time" title={new Date(c.createdAt).toLocaleString(dict.locale)}>{timeAgo(c.createdAt)}</span>
        {c.resolved && <span className="hist-badge now">{t.commentResolved}</span>}
      </div>
      {editing ? (
        <>
          <textarea className="cm-edit" value={draft} rows={2} autoFocus onChange={(e) => setDraft(e.target.value)} />
          <div className="cm-acts">
            <button className="cm-act primary" disabled={busy} onClick={save}><ICheck size={12} /> {t.commentSave}</button>
            <button className="cm-act" disabled={busy} onClick={() => { setDraft(c.body); setEditing(false); }}>{dict.common.cancel}</button>
          </div>
        </>
      ) : (
        <>
          <div className="cm-body">{c.body}</div>
          <button className="cm-context" onClick={onOpen} title={t.commentAt(c.path, c.line)}>
            <span className="cm-where"><span className="ellipsis">{c.path.split(/[\\/]/).pop()}</span><span className="cm-line">· {page ? dict.pdf.pageRef(page) : t.commentOnLine(c.line)}</span></span>
            {quote && <span className="cm-quote">{quote}</span>}
          </button>
          <div className="cm-acts">
            <button className="cm-act ok" disabled={busy} onClick={() => onChange({ resolved: !c.resolved })}>
              {c.resolved ? <IRestore size={12} /> : <ICheck size={12} />} {c.resolved ? t.commentReopen : t.commentResolve}
            </button>
            {mine && <button className="cm-act" disabled={busy} onClick={() => setEditing(true)}><IEdit size={12} /> {t.commentEdit}</button>}
            {canDelete && <button className="cm-act danger" disabled={busy} onClick={onDelete} title={t.commentDelete}><ITrash size={12} /><span className="cm-act-text">{t.commentDelete}</span></button>}
          </div>
        </>
      )}
    </div>
  );
}

export function CommentList({ path, file, line, quote, refresh, onOpen, onAdded }: {
  path: string; file: string | null; line: number; quote: string; refresh: number;
  onOpen: (file: string, line: number) => void; onAdded?: () => void;
}) {
  const dict = useT();
  const t = dict.sync;
  const { account } = useAccount();
  const faces = useFaces(path, true);
  const [items, setItems] = useState<Comment[] | null>(null);
  const [role, setRole] = useState<SyncRole | null>(null);
  const [showResolved, setShowResolved] = useState(false);
  const [draft, setDraft] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const box = useRef<HTMLTextAreaElement>(null);

  const load = () => syncApi.comments(path, file).then(setItems).catch((e) => setError(String(e)));
  useEffect(() => { setItems(null); void load(); }, [path, file, refresh]);
  useEffect(() => { syncApi.members(path).then((m) => setRole(m.role)).catch(() => setRole(null)); }, [path, refresh]);

  const run = async (f: () => Promise<unknown>) => {
    setBusy(true); setError('');
    try { await f(); await load(); } catch (e) { setError(String(e)); } finally { setBusy(false); }
  };

  const send = () => {
    const body = draft.trim();
    if (!body || !file) return;
    setDraft('');
    void run(async () => { await syncApi.commentAdd(path, file, line, quote, body); onAdded?.(); box.current?.focus(); });
  };

  const remove = async (c: Comment) => {
    if (!(await ask(t.commentDeleteConfirm, { kind: 'warning' }))) return;
    await run(() => syncApi.commentDelete(path, c.id));
  };

  const shown = (items ?? []).filter((c) => c.resolved === showResolved);
  const resolvedCount = (items ?? []).filter((c) => c.resolved).length;

  return (
    <>
      {error && <div className="banner err" onClick={() => setError('')}>{error}</div>}
      {file ? (
        <div className="cm-compose">
          <textarea ref={box} value={draft} placeholder={t.commentPlaceholder} rows={2} onChange={(e) => setDraft(e.target.value)} />
          <div className="cm-compose-foot">
            <span className="muted ellipsis">{t.commentAt(file, line)}</span>
            <button className="btn primary sm" disabled={busy || !draft.trim()} onClick={send}>{t.commentSend}</button>
          </div>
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
                <CommentRow
                  key={c.id} c={c} faces={faces} busy={busy}
                  mine={!!account && c.author.id === account.id}
                  canDelete={!!account && (c.author.id === account.id || role === 'owner')}
                  onOpen={() => onOpen(c.path, c.line)}
                  onChange={(patch) => run(() => syncApi.commentEdit(path, c.id, patch.body, patch.resolved))}
                  onDelete={() => remove(c)}
                />
              ))}
            </div>
          )}
    </>
  );
}
