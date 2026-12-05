const EDITABLE = 'input, textarea, select, [contenteditable=""], [contenteditable="true"], .cm-editor';
const READABLE = '.msg, .md, .tool-detail, .editable, .src-editor, .textLayer, .diff-body';

function allowsMenu(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) return false;
  if (target.closest(EDITABLE)) return true;
  const sel = window.getSelection();
  return !!target.closest(READABLE) && !!sel && !sel.isCollapsed;
}

function devtoolsKey(e: KeyboardEvent): boolean {
  const k = e.key.toLowerCase();
  if (e.key === 'F12') return true;
  return (e.metaKey || e.ctrlKey) && (e.altKey || e.shiftKey) && (k === 'i' || k === 'j' || k === 'c');
}

export function lockChrome() {
  window.addEventListener('contextmenu', (e) => {
    if (!e.defaultPrevented && !allowsMenu(e.target)) e.preventDefault();
  });
  window.addEventListener('keydown', (e) => {
    if (devtoolsKey(e)) { e.preventDefault(); e.stopPropagation(); }
  }, true);
}
