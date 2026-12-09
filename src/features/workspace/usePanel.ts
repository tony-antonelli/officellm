import { useCallback, useEffect, useState } from 'react';
import { useTabActiveRef } from '../../shared/ui/TabContext';

const KEY = 'officellm.panel';
const MIN = 200;
const MAX = 420;

type State = { open: boolean; width: number };

function load(): State {
  try { return { open: true, width: 264, ...JSON.parse(localStorage.getItem(KEY) || '{}') }; } catch { return { open: true, width: 264 }; }
}

export function usePanel() {
  const [state, setState] = useState<State>(load);
  const live = useTabActiveRef();

  useEffect(() => { localStorage.setItem(KEY, JSON.stringify(state)); }, [state]);

  const toggle = useCallback(() => setState((s) => ({ ...s, open: !s.open })), []);
  const hide = useCallback(() => setState((s) => (s.open ? { ...s, open: false } : s)), []);
  const show = useCallback(() => setState((s) => (s.open ? s : { ...s, open: true })), []);

  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (live.current && (e.metaKey || e.ctrlKey) && e.key === '\\') { e.preventDefault(); toggle(); }
    };
    window.addEventListener('keydown', key);
    return () => window.removeEventListener('keydown', key);
  }, [toggle]);

  const startResize = (e: React.MouseEvent) => {
    e.preventDefault();
    const x0 = e.clientX;
    const w0 = state.width;
    let moved = false;
    const move = (ev: MouseEvent) => {
      const dx = ev.clientX - x0;
      if (Math.abs(dx) > 2) moved = true;
      if (moved) setState((s) => ({ ...s, width: Math.min(MAX, Math.max(MIN, w0 + dx)) }));
    };
    const up = () => {
      window.removeEventListener('mousemove', move);
      window.removeEventListener('mouseup', up);
      document.body.classList.remove('resizing');
      if (!moved) toggle();
    };
    document.body.classList.add('resizing');
    window.addEventListener('mousemove', move);
    window.addEventListener('mouseup', up);
  };

  return { open: state.open, width: state.width, toggle, show, hide, startResize };
}
