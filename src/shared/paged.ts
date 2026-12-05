import { useCallback, useEffect, useRef, useState } from 'react';
import type { Page } from './types';

export function usePaged<T>(load: (offset: number, limit: number) => Promise<Page<T>>, key: string, refresh: unknown, size = 20) {
  const [items, setItems] = useState<T[] | null>(null);
  const [more, setMore] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState('');
  const loadRef = useRef(load);
  loadRef.current = load;
  const count = useRef(0);
  const gen = useRef(0);

  const fetch = useCallback(async (offset: number, limit: number, replace: boolean) => {
    const g = gen.current;
    setBusy(true);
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
      if (g === gen.current) setBusy(false);
    }
  }, []);

  useEffect(() => {
    gen.current++;
    count.current = 0;
    setItems(null);
    setMore(false);
    void fetch(0, size, true);
  }, [key]);

  useEffect(() => {
    if (count.current) void fetch(0, Math.max(size, count.current), true);
  }, [refresh]);

  const loadMore = useCallback(() => {
    if (!busy && more) void fetch(count.current, size, false);
  }, [busy, more, size]);

  return { items, more, busy, error, loadMore };
}
