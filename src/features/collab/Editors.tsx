import { useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { syncApi } from '../../shared/api/client';
import { onSync } from '../../shared/api/events';
import { signalApp } from '../../shared/appActions';
import { timeAgo } from '../../shared/format';
import { useT } from '../../shared/i18n';
import { tint } from '../../shared/people';
import type { Member, ProjectEvent } from '../../shared/types';

export type EditorKind = 'truth' | 'resource' | 'skill' | 'plugin';
export type Edit = { actor: { id: string; name: string }; at: number; kind: string };
type Known = { edits: Record<string, Edit>; members: Record<string, Member> };

const HOLD = 420;
const LIMIT = 200;
const cache = new Map<string, Known>();
const EMPTY: Known = { edits: {}, members: {} };
const slash = (p: string) => p.replace(/\\/g, '/').replace(/\/+$/, '');

const lastEdits = (events: ProjectEvent[]) => {
  const out: Record<string, Edit> = {};
  for (const e of events) {
    if (!e.target || !e.actor || e.target in out || e.kind.endsWith('.remove')) continue;
    out[e.target] = { actor: e.actor, at: e.at, kind: e.kind };
  }
  return out;
};

export function useEditors(path: string | undefined, kind: EditorKind) {
  const key = `${path ?? ''}\n${kind}`;
  const [known, setKnown] = useState<Known>(cache.get(key) ?? EMPTY);
  useEffect(() => {
    if (!path) { setKnown(EMPTY); return; }
    let alive = true;
    let timer = 0;
    setKnown(cache.get(key) ?? EMPTY);
    const load = () => {
      Promise.all([syncApi.events(path, undefined, kind, LIMIT), syncApi.members(path)])
        .then(([page, m]) => {
          const next = { edits: lastEdits(page.events), members: Object.fromEntries(m.members.map((x) => [x.id, x])) };
          cache.set(key, next);
          if (alive) setKnown(next);
        })
        .catch(() => { if (alive) setKnown(EMPTY); });
    };
    load();
    const off = onSync((s) => {
      if (slash(s.project) !== slash(path) || s.phase !== 'idle') return;
      window.clearTimeout(timer);
      timer = window.setTimeout(load, 600);
    });
    return () => { alive = false; window.clearTimeout(timer); off(); };
  }, [path, kind, key]);
  return known;
}

function Face({ name, id, url, size }: { name: string; id: string; url?: string | null; size: number }) {
  return url
    ? <img className="ed-face" src={url} alt="" style={{ width: size, height: size }} />
    : <span className="ed-face" style={{ width: size, height: size, background: tint(id || name), fontSize: Math.round(size * 0.48) }}>{(name[0] || '?').toUpperCase()}</span>;
}

export function EditorBadge({ path, kind, target, title, known }: { path: string; kind: EditorKind; target: string; title: string; known: Known }) {
  const t = useT();
  const c = t.collab;
  const edit = known.edits[target];
  const [card, setCard] = useState<{ x: number; y: number } | null>(null);
  const hold = useRef(0);
  const held = useRef(false);
  const btn = useRef<HTMLButtonElement>(null);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!card) return;
    const away = (e: PointerEvent) => { const n = e.target as Node; if (!btn.current?.contains(n) && !box.current?.contains(n)) setCard(null); };
    const esc = (e: KeyboardEvent) => { if (e.key === 'Escape') setCard(null); };
    window.addEventListener('pointerdown', away);
    window.addEventListener('keydown', esc);
    window.addEventListener('scroll', () => setCard(null), { capture: true, once: true });
    return () => { window.removeEventListener('pointerdown', away); window.removeEventListener('keydown', esc); };
  }, [card]);
  useEffect(() => () => window.clearTimeout(hold.current), []);

  if (!edit) return null;
  const member = known.members[edit.actor.id];
  const name = member?.name || edit.actor.name || c.someone;
  const action = edit.kind.endsWith('.add') ? c.editorAdded : c.editorEdited;

  const show = () => {
    const r = btn.current?.getBoundingClientRect();
    if (r) setCard({ x: Math.min(r.left, window.innerWidth - 268), y: r.bottom + 6 });
  };
  const down = (e: React.PointerEvent) => {
    if (e.button !== 0) return;
    held.current = false;
    window.clearTimeout(hold.current);
    hold.current = window.setTimeout(() => { held.current = true; show(); }, HOLD);
  };
  const up = () => window.clearTimeout(hold.current);
  const click = () => {
    if (held.current) { held.current = false; return; }
    setCard(null);
    signalApp({ type: 'audit', path, kind, target, title });
  };

  return (
    <>
      <button
        ref={btn}
        type="button"
        className="ed-badge"
        aria-label={c.editorTip(name, action)}
        title={card ? undefined : c.editorTip(name, action)}
        onPointerDown={down}
        onPointerUp={up}
        onPointerLeave={up}
        onContextMenu={(e) => { e.preventDefault(); show(); }}
        onClick={click}
      >
        <Face name={name} id={edit.actor.id} url={member?.avatarUrl} size={20} />
      </button>
      {card && createPortal(
        <div ref={box} className="ed-card" role="dialog" aria-label={name} style={{ left: Math.max(8, card.x), top: card.y }}>
          <div className="ed-card-head">
            <Face name={name} id={edit.actor.id} url={member?.avatarUrl} size={40} />
            <div className="ed-card-who">
              <b className="ellipsis">{name}</b>
              {member?.email && <span className="ellipsis">{member.email}</span>}
              {member && <span className="ed-role">{c.role[member.role] ?? member.role}</span>}
            </div>
          </div>
          <div className="ed-card-what">
            {action} <b>“{title}”</b>
            <span title={new Date(edit.at).toLocaleString(t.locale)}> · {timeAgo(edit.at)}</span>
          </div>
          <button type="button" className="ed-card-open" onClick={() => { setCard(null); signalApp({ type: 'audit', path, kind, target, title }); }}>
            {c.editorOpenLog}
          </button>
        </div>,
        document.body,
      )}
    </>
  );
}
