import { useCallback, useEffect, useRef, useState } from 'react';
import { syncApi } from '../../shared/api/client';
import { timeAgo } from '../../shared/format';
import { useT } from '../../shared/i18n';
import { tint, useFaces } from '../../shared/people';
import type { ProjectEvent } from '../../shared/types';
import { LoadMore } from '../../shared/ui/LoadMore';

const FILTERS = ['all', 'truth', 'resource', 'skill', 'plugin', 'member', 'files'] as const;
type Filter = (typeof FILTERS)[number];
const num = (v: unknown) => (typeof v === 'number' ? v : 0);
const text = (v: unknown) => (typeof v === 'string' ? v : '');

export default function AuditLog({ path, refresh }: { path: string; refresh: unknown }) {
  const t = useT();
  const c = t.collab;
  const faces = useFaces(path, true);
  const [filter, setFilter] = useState<Filter>('all');
  const [events, setEvents] = useState<ProjectEvent[] | null>(null);
  const [more, setMore] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const gen = useRef(0);

  const load = useCallback(async (before?: number) => {
    const g = ++gen.current;
    setBusy(true);
    try {
      const page = await syncApi.events(path, before, filter === 'all' ? undefined : filter);
      if (g !== gen.current) return;
      setEvents((x) => (before ? [...(x ?? []), ...page.events] : page.events));
      setMore(page.more);
      setError('');
    } catch (e) {
      if (g === gen.current) setError(String((e as { message?: string })?.message ?? e));
    } finally {
      if (g === gen.current) setBusy(false);
    }
  }, [path, filter]);

  useEffect(() => { setEvents(null); void load(); }, [load, refresh]);

  const detail = (e: ProjectEvent) => {
    const d = e.detail;
    if (e.kind === 'files.change') {
      const paths = Array.isArray(d.paths) ? (d.paths as string[]) : [];
      return [c.changes(num(d.added), num(d.modified), num(d.removed)), paths.join(', ')].filter(Boolean).join(' — ');
    }
    if (e.kind === 'member.role') return c.roleChange(c.role[text(d.from)] ?? text(d.from), c.role[text(d.to)] ?? text(d.to));
    if (e.kind === 'member.join' || e.kind === 'invite.create') return c.role[text(d.role)] ?? '';
    if (e.kind.endsWith('.remove') && num(d.files) > 0) return c.removedFiles(num(d.files));
    if (e.kind.endsWith('.update') && 'added' in d) return c.changes(num(d.added), num(d.modified), num(d.removed));
    if (e.kind.endsWith('.add') && num(d.files) > 0) return c.files(num(d.files));
    if (e.kind === 'project.share') return c.files(num(d.files));
    return '';
  };

  return (
    <div className="audit">
      <p className="collab-intro">{c.auditIntro}</p>
      <div className="audit-filters" role="radiogroup" aria-label={c.show}>
        {FILTERS.map((f) => (
          <button key={f} role="radio" aria-checked={filter === f} className={`chip-btn ${filter === f ? 'on' : ''}`} onClick={() => setFilter(f)}>{c.filters[f]}</button>
        ))}
      </div>
      {error && <div className="banner err">{error}</div>}
      {events === null ? (
        <div className="muted hist-loading">{t.common.loading}</div>
      ) : events.length === 0 ? (
        <div className="empty-state"><div>{c.auditEmpty}</div></div>
      ) : (
        <ol className="audit-list">
          {events.map((e) => {
            const name = e.actor?.name || c.system;
            const face = e.actor ? faces[e.actor.id] : undefined;
            const color = tint(e.actor?.id || name);
            const say = c.event[e.kind]?.(e.title ? `“${e.title}”` : '') ?? e.kind;
            const more = detail(e);
            const tone = e.kind.endsWith('.remove') || e.kind === 'member.remove' ? 'del' : e.kind.endsWith('.add') || e.kind === 'member.join' ? 'add' : '';
            return (
              <li key={e.id} className={`audit-row ${tone}`}>
                {face?.avatarUrl
                  ? <img className="tl-face" src={face.avatarUrl} alt="" />
                  : <span className="tl-face" style={{ background: color }}>{(name[0] || '?').toUpperCase()}</span>}
                <div className="audit-body">
                  <div className="audit-line"><b>{name}</b> {say}</div>
                  {more && <div className="audit-detail ellipsis" title={more}>{more}</div>}
                </div>
                <span className="tl-time" title={new Date(e.at).toLocaleString(t.locale)}>{timeAgo(e.at)}</span>
              </li>
            );
          })}
        </ol>
      )}
      <LoadMore more={more} busy={busy && events !== null} onMore={() => { const last = events?.[events.length - 1]; if (last && !busy) void load(last.id); }} label={t.common.loading} />
    </div>
  );
}
