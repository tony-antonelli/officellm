import { useEffect, useState, useSyncExternalStore } from 'react';
import { memoryApi } from './api/client';
import { getSettings, useSettings } from './settings';
import { policyFor } from './memoryPolicy';

export type TabStats = { open: number; awake: number; asleep: number; held: number };

export const memoryPolicy = () => policyFor(getSettings().memory);
export const useMemoryPolicy = () => policyFor(useSettings().memory);

const releasers = new Set<() => void>();

export function onMemoryRelease(f: () => void) {
  releasers.add(f);
  return () => { releasers.delete(f); };
}

const COLLECT_AFTER_MS = 1500;
let collecting = 0;

export function releaseMemory() {
  releasers.forEach((f) => f());
  window.clearTimeout(collecting);
  collecting = window.setTimeout(() => { memoryApi.collect().catch(() => {}); }, COLLECT_AFTER_MS);
}

let stats: TabStats = { open: 0, awake: 0, asleep: 0, held: 0 };
const watchers = new Set<() => void>();

export function setTabStats(next: TabStats) {
  if (next.open === stats.open && next.awake === stats.awake && next.asleep === stats.asleep && next.held === stats.held) return;
  stats = next;
  watchers.forEach((f) => f());
}

export const getTabStats = () => stats;

export const useTabStats = () => useSyncExternalStore(
  (f) => { watchers.add(f); return () => { watchers.delete(f); }; },
  getTabStats,
);

export function useAway(): boolean {
  const { awayMs } = useMemoryPolicy();
  const [away, setAway] = useState(false);
  useEffect(() => {
    let timer = 0;
    const look = () => {
      window.clearTimeout(timer);
      if (document.visibilityState === 'visible' || !awayMs) setAway(false);
      else timer = window.setTimeout(() => setAway(true), awayMs);
    };
    look();
    document.addEventListener('visibilitychange', look);
    return () => { window.clearTimeout(timer); document.removeEventListener('visibilitychange', look); };
  }, [awayMs]);
  return away;
}
