import { useContext, useEffect } from 'react';
import { TabId } from './ui/TabContext';

const holds = new Map<string, Set<symbol>>();

export function holdTab(id: string): () => void {
  const mine = Symbol(id);
  const set = holds.get(id) ?? new Set<symbol>();
  set.add(mine);
  holds.set(id, set);
  return () => {
    set.delete(mine);
    if (!set.size && holds.get(id) === set) holds.delete(id);
  };
}

export const tabHeld = (id: string) => holds.has(id);

export function useTabHold(on: boolean) {
  const id = useContext(TabId);
  useEffect(() => (on && id ? holdTab(id) : undefined), [on, id]);
}
