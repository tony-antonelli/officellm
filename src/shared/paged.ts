import { useCallback, useEffect, useRef, useState } from 'react';
import type { Page } from './types';

const kept = new Map<string, { items: unknown[]; more: boolean }>();

export function usePaged<T>(load: (offset: number, limit: number) => Promise<Page<T>>, key: string, refresh: unknown, size = 20, keep = '') {
  const slot = keep ? `${keep}:${key}` : '';
  const [items, setItems] = useState<T[] | null>(() => (slot ? (kept.get(slot)?.items as T[] | undefined) ?? null : null));
  const [more, setMore] = useState(() => (slot ? kept.get(slot)?.more ?? false : false));
  const started = useRef(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const loadRef = useRef(load);
  loadRef.current = load;
  const count = useRef(0);
  const gen = useRef(0);

  const fetch = useCallback(async (offset: number, limit: number, replace: boolean) => {
    const g = gen.current;
    if (!replace) setBusy(true);
    try {
      const p = await loadRef.current(offset, limit);
      if (g !== gen.current) return;
      setItems((x) => {
        const next = replace ? p.items : [...(x ?? []), ...p.items];
        count.current = next.length;
        return next;
      });
      setMore(p.more);
      setError('');
    } catch (e) {
      if (g !== gen.current) return;
      setItems((x) => x ?? []);
      setError(String((e as { message?: string })?.message ?? e));
    } finally {
      if (g === gen.current && !replace) setBusy(false);
    }
  }, []);

  useEffect(() => {
    gen.current++;
    const hit = slot ? kept.get(slot) : undefined;
    if (hit) {
      count.current = hit.items.length;
      setItems(hit.items as T[]);
      setMore(hit.more);
      void fetch(0, Math.max(size, hit.items.length), true);
      return;
    }
    count.current = 0;
    setItems(null);
    setMore(false);
    void fetch(0, size, true);
  }, [key]);

  useEffect(() => {
    if (!started.current) { started.current = true; return; }
    if (count.current) void fetch(0, Math.max(size, count.current), true);
  }, [refresh]);

  useEffect(() => {
    if (slot && items) kept.set(slot, { items, more });
  }, [slot, items, more]);

  const loadMore = useCallback(() => {
    if (!busy && more) void fetch(count.current, size, false);
  }, [busy, more, size]);

  return { items, more, busy, error, loadMore };
}
