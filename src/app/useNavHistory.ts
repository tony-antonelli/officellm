import { useCallback, useEffect, useRef, useState } from 'react';
import type { View } from '../features/workspace/view';

export type Place = { project: string | null; view?: View };
export type Restore = { project: string; view: View; token: number };

const LIMIT = 100;
const SETTLE_MS = 600;

export function viewKey(v?: View) {
  if (!v) return '';
  if (v.kind === 'chat') return `chat:${v.conv ?? ''}`;
  if (v.kind === 'source') return `source:${v.file ?? ''}`;
  return v.kind;
}

export const placeKey = (p: Place) => (p.project ? `p:${p.project}|${viewKey(p.view)}` : 'home');

const isBlank = (p: Place) => (p.view?.kind === 'chat' && !p.view.conv) || (p.view?.kind === 'source' && !p.view.file);

export function useNavHistory(current: Place, go: (p: Place) => void) {
  const list = useRef<Place[]>([]);
  const index = useRef(-1);
  const pending = useRef<{ key: string; until: number } | null>(null);
  const [, bump] = useState(0);
  const key = placeKey(current);

  useEffect(() => {
    if (current.project && !current.view) return;
    const p = pending.current;
    if (p) {
      if (p.key === key) { pending.current = null; return; }
      if (Date.now() <= p.until) return;
      pending.current = null;
    }
    const at = list.current[index.current];
    if (at && placeKey(at) === key) { list.current[index.current] = current; return; }
    const replace = at && at.project === current.project && isBlank(at) && at.view?.kind === current.view?.kind;
    const kept = list.current.slice(0, replace ? index.current : index.current + 1);
    kept.push(current);
    list.current = kept.slice(-LIMIT);
    index.current = list.current.length - 1;
    bump((n) => n + 1);
  }, [key]);

  const travel = useCallback((delta: number) => {
    const to = index.current + delta;
    const target = list.current[to];
    if (!target) return;
    index.current = to;
    pending.current = { key: placeKey(target), until: Date.now() + SETTLE_MS };
    bump((n) => n + 1);
    go(target);
  }, [go]);

  return {
    canBack: index.current > 0,
    canForward: index.current < list.current.length - 1,
    back: useCallback(() => travel(-1), [travel]),
    forward: useCallback(() => travel(1), [travel]),
  };
}
