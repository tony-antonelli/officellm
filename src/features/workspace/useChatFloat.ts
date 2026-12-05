import { useCallback, useEffect, useState } from 'react';
import { flushSync } from 'react-dom';

const KEY = 'officellm.chatFloat';

export type FloatState = 'off' | 'open' | 'min';

function load(): FloatState {
  const v = localStorage.getItem(KEY);
  return v === 'open' || v === 'min' ? v : 'off';
}

type Doc = Document & { startViewTransition?: (cb: () => void) => unknown };

export function morph(change: () => void) {
  const doc = document as Doc;
  const calm = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  if (!doc.startViewTransition || calm) { change(); return; }
  doc.startViewTransition(() => flushSync(change));
}

export function useChatFloat() {
  const [state, setState] = useState<FloatState>(load);
  useEffect(() => { localStorage.setItem(KEY, state); }, [state]);
  const set = useCallback((next: FloatState, also?: () => void) => {
    morph(() => { setState(next); also?.(); });
  }, []);
  return { state, set };
}
