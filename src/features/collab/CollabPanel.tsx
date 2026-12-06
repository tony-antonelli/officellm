import { useKept } from '../../shared/kept';
import { useEffect, useMemo, useState } from 'react';
import { syncApi } from '../../shared/api/client';
import { timeAgo } from '../../shared/format';
import { useT } from '../../shared/i18n';
import { tint, useFaces } from '../../shared/people';
import type { BuildState, Comment, TimelineEntry, TimelineFile } from '../../shared/types';
import { IClose, IUsers } from '../../shared/ui/Icons';
import { CommentList } from './Comments';
import { pageOf, pageTexts } from '../pdf/pageText';
import { usePaged } from '../../shared/paged';
import { LoadMore } from '../../shared/ui/LoadMore';
import AuditLog, { type AuditFocus } from './AuditLog';

type Row = { col: number; before: (string | null)[]; after: (string | null)[] };

const LANE = 14;
const SHOW_KEY = 'officellm.collab.show';
const MIN_SHOWN = 8;

type Show = 'edit' | 'sync' | 'all';
const SHOWS: Show[] = ['edit', 'sync', 'all'];
const edited = (e: TimelineEntry) => e.files.length > 0 || e.more > 0;
const keep = (show: Show) => (e: TimelineEntry) => show === 'all' || (show === 'edit') === edited(e);

export function lanes(entries: TimelineEntry[]): Row[] {
  const ids = new Set(entries.map((e) => e.id));
  let open: (string | null)[] = [];
  return entries.map((e) => {
    const before = [...open];
    let col = open.indexOf(e.id);
    if (col < 0) {
      col = open.indexOf(null);
      if (col < 0) col = open.push(e.id) - 1;
      else open[col] = e.id;
    }
    const next = open.map((x) => (x === e.id ? null : x));
    const parent = e.parent && ids.has(e.parent) ? e.parent : null;
    if (parent && !next.includes(parent)) next[col] = parent;
    while (next.length && next[next.length - 1] === null) next.pop();
    open = next;
    return { col, before: before.length ? before : [e.id], after: [...next] };
  });
}

function Graph({ row, color }: { row: Row; color: string }) {
  const width = Math.max(row.before.length, row.after.length, row.col + 1) * LANE;
  const x = (i: number) => i * LANE + LANE / 2;
  return (
    <div className="tl-graph" style={{ width }}>
      {row.before.map((id, i) => id && <span key={`b${i}`} className="tl-line top" style={{ left: x(i) }} />)}
      {row.after.map((id, i) => id && <span key={`a${i}`} className="tl-line bottom" style={{ left: x(i) }} />)}
      <span className="tl-node" style={{ left: x(row.col), borderColor: color }} />
    </div>
  );
}

function FileChange({ f, page, onOpen }: { f: TimelineFile; page: number | null; onOpen: (file: string, line?: number) => void }) {
  const t = useT();
  const text = f.added + f.removed > 0;
  return (
    <div className="tl-file">
      <button className="tl-path" onClick={() => onOpen(f.path, f.firstLine ?? undefined)} title={f.path}>
        <span className={`hist-mark ${f.change}`}>{t.history.mark[f.change]}</span>
        <span className="ellipsis">{f.path}</span>
      </button>
      <div className="tl-where">
        {text ? <><b className="add">+{f.added}</b> <b className="del">−{f.removed}</b></> : f.change !== 'removed' && <span>{t.collab.binary}</span>}
        {f.firstLine && <span>· {t.collab.line(f.firstLine)}</span>}
        {page && <span>· {t.collab.page(page)}</span>}
      </div>
      {f.preview.length > 0 && (
        <div className="tl-preview">
          {f.preview.map((l, i) => <div key={i} className={l.kind}><span className="sign">{l.kind === 'add' ? '+' : '−'}</span>{l.text}</div>)}
        </div>
      )}
    </div>
  );
}

export default function CollabPanel({ path, build, syncedAt, file, line, quote = '', tabNonce = 0, audit = null, onComment, onOpen, onPreview, onClose }: {
  path: string; build: BuildState | null; syncedAt: number; file: string | null; line: number; quote?: string; audit?: AuditFocus | null;
  tabNonce?: number; onComment?: () => void; onOpen: (file: string, line?: number) => void; onPreview?: (c: Comment) => void; onClose: () => void;
}) {
  const t = useT();
  const faces = useFaces(path, true);
  const [tab, setTab] = useKept<'timeline' | 'comments' | 'audit'>(`collab:tab:${path}`, 'timeline');
  const [tick, setTick] = useState(0);
  useEffect(() => { setTick((n) => n + 1); }, [syncedAt]);
  useEffect(() => { if (tabNonce) setTab('comments'); }, [tabNonce]);
  useEffect(() => { if (audit) setTab('audit'); }, [audit?.nonce]);
  const { items: entries, more, busy, error, loadMore } = usePaged((o, l) => syncApi.timeline(path, o, l), path, syncedAt, 15, 'timeline');
  const [pages, setPages] = useState<string[]>([]);
  const [show, setShowRaw] = useState<Show>(() => {
    const v = localStorage.getItem(SHOW_KEY);
    return v === 'sync' || v === 'all' ? v : 'edit';
  });
  const setShow = (v: Show) => { setShowRaw(v); localStorage.setItem(SHOW_KEY, v); };
  const shown = useMemo(() => (entries ?? []).filter(keep(show)), [entries, show]);
  useEffect(() => {
    if (entries && more && !busy && shown.length < MIN_SHOWN) loadMore();
  }, [entries, more, busy, shown.length]);

  useEffect(() => {
    let live = true;
    if (build?.status === 'ok' && build.finishedAt) pageTexts(path, build.finishedAt).then((p) => { if (live) setPages(p); });
    return () => { live = false; };
  }, [path, build?.finishedAt]);

  const rows = useMemo(() => lanes(shown), [shown]);
  const pageFor = (f: TimelineFile) => {
    const line = f.preview.find((l) => l.kind === 'add');
    return pages.length && line ? pageOf(pages, line.text) : null;
  };

  return (
    <aside className="collab" aria-label={t.collab.title}>
      <header className="collab-bar">
        <IUsers /><span className="ellipsis">{t.collab.title}</span>
        <button className="icon-btn sm bar-end" title={t.collab.hide} onClick={onClose}><IClose /></button>
      </header>
      <div className="collab-tabs" role="tablist">
        <button role="tab" aria-selected={tab === 'timeline'} className={tab === 'timeline' ? 'on' : ''} onClick={() => setTab('timeline')}>{t.collab.tabs.timeline}</button>
        <button role="tab" aria-selected={tab === 'comments'} className={tab === 'comments' ? 'on' : ''} onClick={() => setTab('comments')}>{t.sync.comments}</button>
        <button role="tab" aria-selected={tab === 'audit'} className={tab === 'audit' ? 'on' : ''} onClick={() => setTab('audit')}>{t.collab.tabs.audit}</button>
      </div>
      {tab === 'timeline' ? (
        <>
      <p className="collab-intro">{t.collab.intro}</p>
      <div className="collab-show">
        <span className="collab-show-label">{t.collab.show}</span>
        <div className="seg" role="radiogroup" aria-label={t.collab.show}>
          {SHOWS.map((s) => (
            <button key={s} role="radio" aria-checked={show === s} className={show === s ? 'on' : ''} onClick={() => setShow(s)} title={t.collab.showTip[s]}>{t.collab.shows[s]}</button>
          ))}
        </div>
      </div>
      {error && <div className="banner err">{error}</div>}
      {entries === null ? (
        <div className="muted hist-loading">{t.common.loading}</div>
      ) : shown.length === 0 ? (
        <div className="empty-state"><IUsers size={24} /><div>{entries.length === 0 || show === 'all' ? t.collab.empty : t.collab.emptyShown}</div></div>
      ) : (
        <ol className="tl">
          {shown.map((e, i) => {
            const face = e.author ? faces[e.author.id] : undefined;
            const name = e.author?.name || t.collab.someone;
            const color = tint(e.author?.id || name);
            return (
              <li key={e.id} className="tl-row">
                <Graph row={rows[i]} color={color} />
                <div className="tl-body">
                  <div className="tl-head">
                    <span className={`tl-avatar ${e.current ? 'live' : ''}`} title={e.current ? t.collab.current : undefined}>
                      {face?.avatarUrl
                        ? <img className="tl-face" src={face.avatarUrl} alt="" />
                        : <span className="tl-face" style={{ background: color }}>{(name[0] || '?').toUpperCase()}</span>}
                    </span>
                    <b className="ellipsis">{name}</b>
                    <span className="tl-time" title={new Date(e.at).toLocaleString(t.locale)}>{timeAgo(e.at)}</span>
                  </div>
                  {e.message && <div className="tl-msg">{e.message}</div>}
                  {!edited(e) && <div className="tl-sync">{t.collab.syncOnly}</div>}
                  {e.files.map((f) => <FileChange key={f.path} f={f} page={pageFor(f)} onOpen={onOpen} />)}
                  {e.more > 0 && <div className="tl-more">{t.collab.more(e.more)}</div>}
                </div>
              </li>
            );
          })}
        </ol>
      )}
      <LoadMore more={more} busy={busy && entries !== null} onMore={loadMore} label={t.common.loading} />
        </>
      ) : tab === 'audit' ? (
        <AuditLog path={path} refresh={syncedAt} focus={audit} />
      ) : (
        <CommentList
          path={path} file={file} line={line} quote={quote} refresh={tick}
          onOpen={(f, l) => onOpen(f, l)} onPreview={onPreview}
          onAdded={() => { setTick((n) => n + 1); onComment?.(); }}
        />
      )}
    </aside>
  );
}
