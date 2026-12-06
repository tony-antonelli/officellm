import { useKept } from '../../shared/kept';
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

function dayOf(at: number, locale: string) {
  const d = new Date(at);
  const start = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((start(new Date()) - start(d)) / 86_400_000);
  const label = diff >= 0 && diff < 2
    ? new Intl.RelativeTimeFormat(locale, { numeric: 'auto' }).format(-diff, 'day')
    : d.toLocaleDateString(locale, { weekday: 'long', day: 'numeric', month: 'long' });
  return label.charAt(0).toUpperCase() + label.slice(1);
}

export type AuditFocus = { kind: string; target: string; title: string; nonce: number };

export default function AuditLog({ path, refresh, focus }: { path: string; refresh: unknown; focus?: AuditFocus | null }) {
  const t = useT();
  const c = t.collab;
  const faces = useFaces(path, true);
  const [filter, setFilterRaw] = useState<Filter>(() => (FILTERS as readonly string[]).includes(focus?.kind ?? '') ? (focus!.kind as Filter) : 'all');
  const [only, setOnly] = useState<{ target: string; title: string } | null>(focus ? { target: focus.target, title: focus.title } : null);
  const setFilter = (f: Filter) => { setFilterRaw(f); setOnly(null); };
  useEffect(() => {
    if (!focus) return;
    if ((FILTERS as readonly string[]).includes(focus.kind)) setFilterRaw(focus.kind as Filter);
    setOnly({ target: focus.target, title: focus.title });
  }, [focus?.nonce]);
  const [events, setEvents] = useKept<ProjectEvent[] | null>(`collab:audit:${path}:${filter}`, null);
  const [more, setMore] = useKept(`collab:audit-more:${path}:${filter}`, false);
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
  }, [path, filter, setEvents, setMore]);

  useEffect(() => { void load(); }, [load, refresh]);

  const shown = (events ?? []).filter((e) => !only || e.target === only.target);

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
      {only && (
        <div className="audit-only">
          <span className="ellipsis">{c.onlyItem(only.title)}</span>
          <button type="button" onClick={() => setOnly(null)}>{c.showAllItems}</button>
        </div>
      )}
      {error && <div className="banner err">{error}</div>}
      {events === null ? (
        <div className="muted hist-loading">{t.common.loading}</div>
      ) : shown.length === 0 && !more ? (
        <div className="empty-state"><div>{c.auditEmpty}</div></div>
      ) : (
        <div className="audit-list">
          {shown.map((e, i) => {
            const name = e.actor?.name || c.system;
            const face = e.actor ? faces[e.actor.id] : undefined;
            const color = tint(e.actor?.id || name);
            const say = c.event[e.kind]?.(e.title ? `“${e.title}”` : '') ?? e.kind;
            const more = detail(e);
            const tone = e.kind.endsWith('.remove') || e.kind === 'member.remove' ? 'del' : e.kind.endsWith('.add') || e.kind === 'member.join' ? 'add' : 'edit';
            const day = dayOf(e.at, t.locale);
            const newDay = i === 0 || dayOf(shown[i - 1].at, t.locale) !== day;
            return (
              <div key={e.id}>
                {newDay && <div className="audit-day">{day}</div>}
                <div className={`audit-row ${tone}`}>
                  <span className="audit-who">
                    {face?.avatarUrl
                      ? <img className="tl-face" src={face.avatarUrl} alt="" />
                      : <span className="tl-face" style={{ background: color }}>{(name[0] || '?').toUpperCase()}</span>}
                    <i className="audit-mark" aria-hidden="true">{tone === 'add' ? '+' : tone === 'del' ? '−' : '•'}</i>
                  </span>
                  <div className="audit-body">
                    <div className="audit-line"><b>{name}</b> <span>{say}</span></div>
                    {more && <div className="audit-detail ellipsis" title={more}>{more}</div>}
                  </div>
                  <span className="audit-time" title={`${new Date(e.at).toLocaleString(t.locale)} · ${timeAgo(e.at)}`}>
                    {new Date(e.at).toLocaleTimeString(t.locale, { hour: '2-digit', minute: '2-digit' })}
                  </span>
                </div>
              </div>
            );
          })}
        </div>
      )}
      <LoadMore more={more} busy={busy && events !== null} onMore={() => { const last = events?.[events.length - 1]; if (last && !busy) void load(last.id); }} label={t.common.loading} />
    </div>
  );
}
