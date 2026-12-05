import { StateEffect, StateField } from '@codemirror/state';
import { Decoration, EditorView, type DecorationSet } from '@codemirror/view';

const setMarked = StateEffect.define<number[]>();

const field = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(deco, tr) {
    let next = deco.map(tr.changes);
    for (const e of tr.effects) {
      if (!e.is(setMarked)) continue;
      const lines = [...new Set(e.value)].filter((n) => n >= 1 && n <= tr.state.doc.lines).sort((a, b) => a - b);
      next = Decoration.set(
        lines.map((n) => Decoration.line({ class: 'cm-commented' }).range(tr.state.doc.line(n).from)),
        true,
      );
    }
    return next;
  },
  provide: (f) => EditorView.decorations.from(f),
});

export const commentMarks = field;

/// Replaces the highlighted lines with the ones currently carrying comments.
export function markComments(view: EditorView, lines: number[]) {
  view.dispatch({ effects: setMarked.of(lines) });
}

export function scrollToLine(view: EditorView, line: number) {
  const l = view.state.doc.line(Math.max(1, Math.min(line, view.state.doc.lines)));
  view.dispatch({ selection: { anchor: l.from, head: l.to }, effects: EditorView.scrollIntoView(l.from, { y: 'center' }) });
  view.focus();
}
