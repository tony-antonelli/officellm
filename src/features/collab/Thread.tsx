import './reactions.css';
import { useKept } from '../../shared/kept';
import { Fragment, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { syncApi } from '../../shared/api/client';
import { useAgents } from '../../shared/agents';
import { signalApp } from '../../shared/appActions';
import { useT } from '../../shared/i18n';
import { tint } from '../../shared/people';
import { useTabHold } from '../../shared/tabHold';
import type { Comment, Mention, SyncRole } from '../../shared/types';

export const REACTIONS = ['👍', '❤️', '😄', '🎉', '👀', '✅', '🙏', '🔥'];

const TOKEN = /@\[([^\]\n]{1,80})\]\((user|agent):([A-Za-z0-9_.:-]{1,80})\)/g;

export const plainBody = (body: string) => body.replace(TOKEN, (_, name: string) => `@${name}`);

const escapeRe = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

export function encodeMentions(text: string, picked: Mention[]) {
  const seen = new Set<string>();
  const list = picked.filter((m) => { const k = `${m.kind}:${m.id}`; if (seen.has(k)) return false; seen.add(k); return true; });
  list.sort((a, b) => b.name.length - a.name.length);
  let out = text;
  for (const m of list) {
    const name = m.name.replace(/[\]\n]/g, ' ').slice(0, 80);
    out = out.replace(new RegExp(`@${escapeRe(name)}(?![\\p{L}\\p{N}_])`, 'gu'), `@[${name}](${m.kind}:${m.id})`);
  }
  return out;
}

export function Body({ text }: { text: string }) {
  const parts: ReactNode[] = [];
  let last = 0;
  for (const m of text.matchAll(TOKEN)) {
    const at = m.index ?? 0;
    if (at > last) parts.push(text.slice(last, at));
    parts.push(<span key={at} className={`mention ${m[2]}`} title={m[2] === 'agent' ? m[3] : undefined}>@{m[1]}</span>);
    last = at + m[0].length;
  }
  if (last < text.length) parts.push(text.slice(last));
  return <>{parts.map((p, i) => <Fragment key={i}>{p}</Fragment>)}</>;
}

const fold = (s: string) => s.normalize('NFD').replace(/[̀-ͯ]/g, '').replace(/đ/g, 'd').replace(/Đ/g, 'D').toLowerCase();

type Option = Mention & { hint: string };

export function useMentionOptions(path: string) {
  const agents = useAgents();
  const [members, setMembers] = useKept<{ id: string; name: string; email: string | null }[] | null>(`collab:members:${path}`, null);
  const [role, setRole] = useKept<SyncRole | null>(`collab:role:${path}`, null);
  useEffect(() => {
    let alive = true;
    syncApi.members(path).then((m) => { if (alive) { setMembers(m.members); setRole(m.role); } }).catch(() => {});
    return () => { alive = false; };
  }, [path, setMembers, setRole]);
  const canAgents = role === 'owner' || role === 'editor';
  const options = useMemo<Option[]>(() => [
    ...(members ?? []).map((m) => ({ kind: 'user' as const, id: m.id, name: m.name || m.email || m.id, hint: m.email ?? '' })),
    ...(canAgents ? agents.list.map((a) => ({ kind: 'agent' as const, id: a.id, name: a.name, hint: a.description })) : []),
  ], [members, agents.list, canAgents]);
  return { options, role, canAgents };
}

export function MentionBox({ path, placeholder, rows = 2, autoFocus, busy, submitLabel, onSubmit, onCancel, foot, initial = '', initialPicks = [] }: {
  path: string; placeholder: string; rows?: number; autoFocus?: boolean; busy: boolean; submitLabel: string;
  onSubmit: (body: string) => Promise<boolean>; onCancel?: () => void; foot?: ReactNode; initial?: string; initialPicks?: Mention[];
}) {
  const dict = useT();
  const t = dict.sync;
  const { options } = useMentionOptions(path);
  const [text, setText] = useState(initial);
  const [picks, setPicks] = useState<Mention[]>(initialPicks);
  const [query, setQuery] = useState<{ at: number; q: string } | null>(null);
  const [hi, setHi] = useState(0);
  const box = useRef<HTMLTextAreaElement>(null);
  useTabHold(text.trim() !== initial.trim());

  const matches = useMemo(() => {
    if (!query) return [];
    const q = fold(query.q);
    return options.filter((o) => fold(o.name).includes(q) || fold(o.id).startsWith(q)).slice(0, 8);
  }, [query, options]);

  const scan = (value: string, caret: number) => {
    const before = value.slice(0, caret);
    const m = before.match(/(^|\s)@([^\s@]{0,30})$/);
    setQuery(m ? { at: caret - m[2].length - 1, q: m[2] } : null);
    setHi(0);
  };

  const pick = (o: Option) => {
    if (!query) return;
    const caret = box.current?.selectionStart ?? text.length;
    const insert = `@${o.name} `;
    const next = text.slice(0, query.at) + insert + text.slice(caret);
    setText(next);
    setPicks((p) => [...p, { kind: o.kind, id: o.id, name: o.name }]);
    setQuery(null);
    const pos = query.at + insert.length;
    requestAnimationFrame(() => { box.current?.focus(); box.current?.setSelectionRange(pos, pos); });
  };

  const submit = async () => {
    const body = encodeMentions(text.trim(), picks);
    if (!body || busy) return;
    if (await onSubmit(body)) { setText(''); setPicks([]); }
  };

  const users = matches.filter((o) => o.kind === 'user');
  const bots = matches.filter((o) => o.kind === 'agent');
  const row = (o: Option) => {
    const i = matches.indexOf(o);
    return (
      <button key={`${o.kind}:${o.id}`} className={`mn-opt ${i === hi ? 'on' : ''}`} onMouseDown={(e) => { e.preventDefault(); pick(o); }} onMouseEnter={() => setHi(i)}>
        <span className={`mn-face ${o.kind}`} style={o.kind === 'user' ? { background: tint(o.id) } : undefined}>{o.kind === 'agent' ? '✦' : (o.name[0] || '?').toUpperCase()}</span>
        <span className="mn-name ellipsis">{o.name}</span>
        {o.hint && <span className="mn-hint ellipsis">{o.hint}</span>}
      </button>
    );
  };

  return (
    <div className="mn-box">
      <textarea
        ref={box} value={text} rows={rows} autoFocus={autoFocus} placeholder={placeholder}
        onChange={(e) => { setText(e.target.value); scan(e.target.value, e.target.selectionStart); }}
        onClick={(e) => scan(text, e.currentTarget.selectionStart)}
        onBlur={() => setTimeout(() => setQuery(null), 120)}
        onKeyDown={(e) => {
          if (query && matches.length) {
            if (e.key === 'ArrowDown') { e.preventDefault(); setHi((h) => (h + 1) % matches.length); return; }
            if (e.key === 'ArrowUp') { e.preventDefault(); setHi((h) => (h - 1 + matches.length) % matches.length); return; }
            if (e.key === 'Enter' || e.key === 'Tab') { e.preventDefault(); pick(matches[hi]); return; }
          }
          if (e.key === 'Escape') { e.preventDefault(); if (query) setQuery(null); else onCancel?.(); return; }
          if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) { e.preventDefault(); void submit(); }
        }}
      />
      {query && (
        <div className="mn-pop" onMouseDown={(e) => e.preventDefault()}>
          {!matches.length && <div className="mn-empty">{t.mentionNone}</div>}
          {users.length > 0 && <div className="mn-sec">{t.mentionPeople}</div>}
          {users.map(row)}
          {bots.length > 0 && <div className="mn-sec">{t.mentionAgents}</div>}
          {bots.map(row)}
        </div>
      )}
      <div className="mn-foot">
        <span className="mn-foot-left muted ellipsis">{foot}</span>
        {onCancel && <button className="btn sm" disabled={busy} onClick={onCancel}>{dict.common.cancel}</button>}
        <button className="btn primary sm" disabled={busy || !text.trim()} onClick={() => void submit()}>{submitLabel}</button>
      </div>
    </div>
  );
}

export function Reactions({ c, busy, onReact }: { c: Comment; busy: boolean; onReact: (emoji: string) => void }) {
  const t = useT().sync;
  const [open, setOpen] = useState(false);
  const wrap = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const down = (e: MouseEvent) => { if (!wrap.current?.contains(e.target as Node)) setOpen(false); };
    window.addEventListener('mousedown', down);
    return () => window.removeEventListener('mousedown', down);
  }, [open]);
  return (
    <div className="rx-bar" ref={wrap}>
      {c.reactions.map((r) => {
        const names = (r.users ?? []).map((u) => u.name || '?').join(', ');
        return (
          <button
            key={r.emoji}
            className={`rx-pill ${r.mine ? 'mine' : ''}`}
            disabled={busy}
            onClick={() => onReact(r.emoji)}
            title={names || undefined}
            aria-label={`${r.emoji} ${r.count}${names ? ` — ${names}` : ''}`}
          >
            <span>{r.emoji}</span><b>{r.count}</b>
            {names && <span className="rx-tip" aria-hidden="true">{names}</span>}
          </button>
        );
      })}
      <button className="rx-add" title={t.commentReact} aria-label={t.commentReact} disabled={busy} onClick={() => setOpen((v) => !v)}>
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"><circle cx="12" cy="12" r="10" /><path d="M8 14s1.5 2 4 2 4-2 4-2" /><line x1="9" y1="9" x2="9.01" y2="9" /><line x1="15" y1="9" x2="15.01" y2="9" /></svg>
      </button>
      {open && (
        <div className="rx-pop">
          {REACTIONS.map((e) => <button key={e} onClick={() => { setOpen(false); onReact(e); }}>{e}</button>)}
        </div>
      )}
    </div>
  );
}

export function handToAgents(path: string, posted: Comment, root: Comment, canAgents: boolean, prompt: (body: string) => string) {
  const bots = posted.mentions.filter((m) => m.kind === 'agent');
  if (!bots.length || !canAgents) return [];
  const body = plainBody(posted.body);
  for (const b of bots) signalApp({ type: 'agent', path, agent: b.id, prompt: prompt(root.id === posted.id ? body : `${plainBody(root.body)}\n\n${body}`) });
  return bots.map((b) => b.name);
}
