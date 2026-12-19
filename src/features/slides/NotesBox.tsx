import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { useT } from '../../shared/i18n';

const WAIT = 1200;
const GROUP_MS = 700;
const HISTORY_LIMIT = 200;

type Snap = { value: string; start: number; end: number };

export default function NotesBox({ notes, readOnly, onSave }: {
  notes: string; readOnly: boolean; onSave: (text: string) => Promise<boolean>;
}) {
  const s = useT().slides;
  const [text, setText] = useState(notes);
  const [state, setState] = useState<'' | 'saving' | 'saved' | 'failed'>('');
  const box = useRef<HTMLTextAreaElement>(null);
  const draft = useRef<string | null>(null);
  const timer = useRef(0);
  const focused = useRef(false);
  const alive = useRef(true);
  const saveRef = useRef(onSave);
  saveRef.current = onSave;
  const textRef = useRef(notes);
  const sel = useRef({ start: notes.length, end: notes.length });
  const past = useRef<Snap[]>([]);
  const future = useRef<Snap[]>([]);
  const lastEdit = useRef<{ at: number; kind: string; delta: number } | null>(null);
  const pendingSel = useRef<{ start: number; end: number } | null>(null);

  const schedule = () => {
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => void flushRef.current(), WAIT);
  };
  const flush = async () => {
    window.clearTimeout(timer.current);
    const value = draft.current;
    if (value === null) return;
    draft.current = null;
    if (alive.current) setState('saving');
    const ok = await saveRef.current(value);
    if (!ok && draft.current === null) draft.current = value;
    if (alive.current) setState(ok ? 'saved' : 'failed');
  };
  const flushRef = useRef(flush);
  flushRef.current = flush;

  const restore = (snap: Snap) => {
    textRef.current = snap.value;
    setText(snap.value);
    draft.current = snap.value;
    pendingSel.current = { start: snap.start, end: snap.end };
    sel.current = { start: snap.start, end: snap.end };
    lastEdit.current = null;
    schedule();
  };
  const currentSel = () => {
    const el = box.current;
    return el ? { start: el.selectionStart, end: el.selectionEnd } : sel.current;
  };
  const undo = () => {
    const prev = past.current.pop();
    if (!prev) return;
    future.current.push({ value: textRef.current, ...currentSel() });
    restore(prev);
  };
  const redo = () => {
    const next = future.current.pop();
    if (!next) return;
    past.current.push({ value: textRef.current, ...currentSel() });
    restore(next);
  };

  useEffect(() => {
    if (focused.current || draft.current !== null || notes === textRef.current) return;
    textRef.current = notes;
    setText(notes);
  }, [notes]);
  useEffect(() => {
    alive.current = true;
    return () => { alive.current = false; void flushRef.current(); };
  }, []);
  useEffect(() => {
    if (state !== 'saved') return;
    const id = window.setTimeout(() => setState(''), 2000);
    return () => window.clearTimeout(id);
  }, [state]);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${el.scrollHeight}px`;
    if (pendingSel.current) {
      const p = pendingSel.current;
      pendingSel.current = null;
      el.setSelectionRange(p.start, p.end);
    }
  }, [text]);

  return (
    <>
      <textarea ref={box} className="sl-notes-input" rows={1} value={text} readOnly={readOnly} spellCheck={false}
        aria-label={s.notes} placeholder={readOnly ? s.noNotes : s.addNotes}
        onFocus={() => { focused.current = true; sel.current = currentSel(); }}
        onBlur={() => { focused.current = false; void flush(); }}
        onSelect={(e) => { sel.current = { start: e.currentTarget.selectionStart, end: e.currentTarget.selectionEnd }; }}
        onKeyDown={(e) => {
          if (e.key === 'Escape') { e.stopPropagation(); e.currentTarget.blur(); return; }
          sel.current = currentSel();
          if (!readOnly && (e.ctrlKey || e.metaKey) && !e.altKey) {
            const key = e.key.toLowerCase();
            if (key === 'z') { e.preventDefault(); if (e.shiftKey) redo(); else undo(); return; }
            if (key === 'y' && !e.shiftKey) { e.preventDefault(); redo(); return; }
          }
        }}
        onChange={(e) => {
          const next = e.target.value;
          const prev = textRef.current;
          if (next !== prev) {
            const delta = next.length - prev.length;
            const kind = delta > 0 ? 'insert' : delta < 0 ? 'delete' : 'replace';
            const now = Date.now();
            const last = lastEdit.current;
            const group = !!last && now - last.at < GROUP_MS && kind === last.kind
              && Math.abs(delta) === 1 && Math.abs(last.delta) === 1 && kind !== 'replace';
            if (!group) {
              if (past.current.length >= HISTORY_LIMIT) past.current.shift();
              past.current.push({ value: prev, ...sel.current });
              future.current = [];
            }
            lastEdit.current = { at: now, kind, delta };
          }
          textRef.current = next;
          sel.current = { start: e.target.selectionStart, end: e.target.selectionEnd };
          setText(next);
          draft.current = next;
          schedule();
        }} />
      {state && <span className={`sl-notes-state ${state}`} role="status">{state === 'saving' ? s.notesSaving : state === 'saved' ? s.notesSaved : s.notesFailed}</span>}
    </>
  );
}
