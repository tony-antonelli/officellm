import { useEffect, useRef, useState } from 'react';
import type { TabMeta } from '../features/workspace/Workspace';
import type { View } from '../features/workspace/view';
import { memoryApi } from '../shared/api/client';
import { onMemoryRelease, releaseMemory, setTabStats, useMemoryPolicy } from '../shared/memory';
import { overLimit } from '../shared/memoryPolicy';
import { IS_WEB } from '../shared/platform';
import { getSettings } from '../shared/settings';
import { tabHeld } from '../shared/tabHold';
import { planTabs } from './tabPlan';
import type { Tab } from './useTabs';

const TICK_MS = 60_000;

export type Wake = { view: View; token: number; wake: true };

export function useTabSleep(tabs: Tab[], active: string, meta: Record<string, TabMeta>, views: Record<string, View>) {
  const policy = useMemoryPolicy();
  const [used, setUsed] = useState<Record<string, number>>({});
  const [now, setNow] = useState(Date.now);
  const left = useRef(active);
  const slept = useRef(new Set<string>());
  const wakes = useRef(new Map<string, Wake>());
  const release = useRef(false);

  useEffect(() => {
    const tick = () => {
      setNow(Date.now());
      const limit = getSettings().memoryLimit;
      if (!limit || IS_WEB) return;
      memoryApi.usage().then((u) => { if (u && overLimit(u.total, limit)) releaseMemory(); }).catch(() => {});
    };
    const id = setInterval(tick, TICK_MS);
    const off = onMemoryRelease(() => { release.current = true; setNow(Date.now()); });
    return () => { clearInterval(id); off(); };
  }, []);

  useEffect(() => {
    const at = Date.now();
    setUsed((u) => ({ ...u, [left.current]: at, [active]: at }));
    left.current = active;
  }, [active]);

  if (slept.current.delete(active) && views[active]) {
    wakes.current.set(active, { view: views[active], token: Date.now(), wake: true });
  }

  const plan = planTabs({
    tabs, active, now,
    lastUsed: (id) => (id === left.current ? Infinity : used[id]),
    asleep: (id) => slept.current.has(id),
    held: (id) => !!meta[id]?.busy || tabHeld(id),
    liveTabs: policy.liveTabs,
    idleMs: policy.idleMs,
    release: release.current,
  });
  release.current = false;
  for (const id of plan.sleep) {
    slept.current.add(id);
    wakes.current.delete(id);
  }

  const open = tabs.filter((t) => t.project).length;
  const awake = tabs.filter((t) => t.project && plan.live.has(t.id)).length;
  const held = plan.held.length;
  useEffect(() => { setTabStats({ open, awake, asleep: open - awake, held }); }, [open, awake, held]);

  return { live: plan.live, wake: (id: string) => wakes.current.get(id) ?? null };
}
