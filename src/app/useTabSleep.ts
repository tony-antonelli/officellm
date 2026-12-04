import { useEffect, useRef, useState } from 'react';
import type { TabMeta } from '../features/workspace/Workspace';
import type { View } from '../features/workspace/view';
import type { Tab } from './useTabs';

const KEEP_LIVE = 4;
const IDLE_MS = 15 * 60_000;
const TICK_MS = 60_000;

export type Wake = { view: View; token: number; wake: true };

export function useTabSleep(tabs: Tab[], active: string, meta: Record<string, TabMeta>, views: Record<string, View>) {
  const [used, setUsed] = useState<Record<string, number>>({});
  const [now, setNow] = useState(Date.now);
  const left = useRef(active);
  const slept = useRef(new Set<string>());
  const wakes = useRef(new Map<string, Wake>());

  useEffect(() => {
    const id = setInterval(() => setNow(Date.now()), TICK_MS);
    return () => clearInterval(id);
  }, []);

  useEffect(() => {
    const at = Date.now();
    setUsed((u) => ({ ...u, [left.current]: at, [active]: at }));
    left.current = active;
  }, [active]);

  if (slept.current.delete(active) && views[active]) {
    wakes.current.set(active, { view: views[active], token: Date.now(), wake: true });
  }

  const lastUsed = (id: string) => (id === left.current ? Infinity : used[id]);
  const live = new Set([active]);
  const candidates = tabs
    .filter((t) => t.project && t.id !== active && (used[t.id] !== undefined || t.id === left.current) && !slept.current.has(t.id))
    .sort((a, b) => lastUsed(b.id) - lastUsed(a.id));
  for (const t of candidates) {
    const idle = now - lastUsed(t.id);
    if (meta[t.id]?.busy || (live.size < KEEP_LIVE && idle < IDLE_MS)) live.add(t.id);
    else {
      slept.current.add(t.id);
      wakes.current.delete(t.id);
    }
  }

  return { live, wake: (id: string) => wakes.current.get(id) ?? null };
}
