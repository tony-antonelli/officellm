import { createContext, useContext, useRef } from 'react';

export const TabActive = createContext(true);
export const TabId = createContext('');

export function useTabActive() {
  return useContext(TabActive);
}

export function useTabActiveRef() {
  const active = useContext(TabActive);
  const ref = useRef(active);
  ref.current = active;
  return ref;
}
