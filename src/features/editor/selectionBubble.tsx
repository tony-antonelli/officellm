import type { EditorView } from '@codemirror/view';
import { useEffect, useLayoutEffect, useState } from 'react';
import { getT } from '../../shared/i18n';

export type Picked = { text: string; line: number; endLine: number; top: number; left: number };

/// Position of the selection bubble, in the coordinates of `host`.
export function pickedFrom(view: EditorView, host: HTMLElement): Picked | null {
  const sel = view.state.selection.main;
  if (sel.empty) return null;
  const text = view.state.sliceDoc(sel.from, sel.to).trim();
  if (!text) return null;
  const line = view.state.doc.lineAt(sel.from).number;
  const endLine = view.state.doc.lineAt(sel.to).number;
  const coords = view.coordsAtPos(sel.from);
  if (!coords) return null;
  const box = host.getBoundingClientRect();
  return {
    text: text.slice(0, 400),
    line,
    endLine,
    top: coords.top - box.top,
    left: Math.max(8, Math.min(coords.left - box.left, box.width - 240)),
  };
}

export function SelectionBubble({ view, host, file, version, onComment }: {
  view: EditorView | null; host: HTMLElement | null; file: string | null; version: number;
  onComment: (p: Picked) => void;
}) {
  const t = getT();
  const [pick, setPick] = useState<Picked | null>(null);

  useEffect(() => {
    if (!view || !host || !file) { setPick(null); return; }
    const update = () => setPick(pickedFrom(view, host));
    const down = (e: MouseEvent) => { if (!(e.target as HTMLElement).closest?.('.sel-bubble')) setPick(null); };
    host.addEventListener('mouseup', update);
    host.addEventListener('keyup', update);
    host.addEventListener('mousedown', down);
    return () => {
      host.removeEventListener('mouseup', update);
      host.removeEventListener('keyup', update);
      host.removeEventListener('mousedown', down);
    };
  }, [view, host, file, version]);

  useLayoutEffect(() => { setPick(null); }, [file]);

  if (!pick) return null;
  return (
    <div className="sel-bubble" style={{ top: Math.max(36, pick.top - 38), left: pick.left }}>
      <button
        className="sel-comment"
        onMouseDown={(e) => e.preventDefault()}
        onClick={() => { onComment(pick); setPick(null); }}
        title={t.sync.commentSend}
      >
        <svg viewBox="0 0 16 16" width="13" height="13" aria-hidden><path d="M3 3.5h10a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H7l-3 2.5v-2.5H3a1 1 0 0 1-1-1v-6a1 1 0 0 1 1-1Z" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round" /></svg>
        {t.sync.commentSend}
      </button>
    </div>
  );
}
