import { useEffect, useState } from 'react';
import { syncApi } from './api/client';

const PALETTE = ['#2f7de1', '#2f9e8f', '#c2571a', '#8a4fd1', '#c23a6b', '#5f7d1e'];
export const tint = (id: string) => PALETTE[[...id].reduce((n, ch) => (n * 31 + ch.charCodeAt(0)) >>> 0, 7) % PALETTE.length];

export type Face = { name: string; avatarUrl: string | null };

export function useFaces(path: string, on: boolean) {
  const [faces, setFaces] = useState<Record<string, Face>>({});
  useEffect(() => {
    if (!on) return;
    let alive = true;
    syncApi.members(path)
      .then((m) => { if (alive) setFaces(Object.fromEntries(m.members.map((x) => [x.id, { name: x.name, avatarUrl: x.avatarUrl }]))); })
      .catch(() => {});
    return () => { alive = false; };
  }, [path, on]);
  return faces;
}
