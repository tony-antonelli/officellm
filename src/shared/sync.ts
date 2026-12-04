import { useEffect, useRef, useState } from 'react';
import { syncApi } from './api/client';
import { onPresence, onSync } from './api/events';
import type { Peer, SyncStatus } from './types';

export function useSync(path: string, onPulled?: () => void) {
  const [status, setStatus] = useState<SyncStatus | null>(null);
  const prev = useRef<SyncStatus | null>(null);
  const pulled = useRef(onPulled);
  pulled.current = onPulled;
  useEffect(() => {
    let alive = true;
    syncApi.status(path).then((s) => { if (alive) { prev.current = s; setStatus(s); } }).catch(() => {});
    syncApi.watch(path).then(() => syncApi.poke(path)).catch(() => {});
    const un = onSync((s) => {
      if (s.project !== path) return;
      if (prev.current?.phase === 'syncing' && s.phase !== 'syncing') pulled.current?.();
      prev.current = s;
      setStatus(s);
    });
    return () => { alive = false; un(); };
  }, [path]);
  return [status, setStatus] as const;
}

export function usePeople(path: string) {
  const [people, setPeople] = useState<Peer[]>([]);
  useEffect(() => {
    let alive = true;
    syncApi.people(path).then((p) => { if (alive) setPeople(p ?? []); }).catch(() => {});
    const un = onPresence((p) => { if (p.project === path) setPeople(p.people); });
    return () => { alive = false; un(); };
  }, [path]);
  return people;
}
