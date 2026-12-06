import { useCallback, useSyncExternalStore, type SetStateAction } from 'react';

const values = new Map<string, unknown>();
const listeners = new Map<string, Set<() => void>>();

export function readKept<T>(key: string, initial: T): T {
  return values.has(key) ? (values.get(key) as T) : initial;
}

export function writeKept<T>(key: string, next: SetStateAction<T>, initial: T) {
  const prev = readKept(key, initial);
  const value = typeof next === 'function' ? (next as (p: T) => T)(prev) : next;
  if (Object.is(value, prev) && values.has(key)) return;
  values.set(key, value);
  listeners.get(key)?.forEach((l) => l());
}

export function useKept<T>(key: string, initial: T): [T, (next: SetStateAction<T>) => void] {
  const subscribe = useCallback((cb: () => void) => {
    const set = listeners.get(key) ?? new Set();
    set.add(cb);
    listeners.set(key, set);
    return () => { set.delete(cb); };
  }, [key]);
  const value = useSyncExternalStore(subscribe, () => readKept(key, initial));
  const set = useCallback((next: SetStateAction<T>) => writeKept(key, next, initial), [key, initial]);
  return [value, set];
}
