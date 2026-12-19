import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { useT } from '../../shared/i18n';

const WAIT = 1200;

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

  useEffect(() => { if (!focused.current && draft.current === null) setText(notes); }, [notes]);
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
  }, [text]);

  return (
    <>
      <textarea ref={box} className="sl-notes-input" rows={1} value={text} readOnly={readOnly} spellCheck={false}
        aria-label={s.notes} placeholder={readOnly ? s.noNotes : s.addNotes}
        onFocus={() => { focused.current = true; }}
        onBlur={() => { focused.current = false; void flush(); }}
        onKeyDown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); e.currentTarget.blur(); } }}
        onChange={(e) => {
          setText(e.target.value);
          draft.current = e.target.value;
          window.clearTimeout(timer.current);
          timer.current = window.setTimeout(() => void flushRef.current(), WAIT);
        }} />
      {state && <span className={`sl-notes-state ${state}`} role="status">{state === 'saving' ? s.notesSaving : state === 'saved' ? s.notesSaved : s.notesFailed}</span>}
    </>
  );
}
