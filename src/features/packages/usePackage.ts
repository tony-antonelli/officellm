import { useEffect, useRef, useState } from 'react';
import { packagesApi } from '../../shared/api/client';
import { onPackage } from '../../shared/api/events';
import type { BuildState } from '../../shared/types';
import { renderThumbnail } from '../pdf/thumbs';

export type PackageInfo = { source: string; savedAt: number | null };

export function usePackage(path: string, build: BuildState | null): PackageInfo | null {
  const [info, setInfo] = useState<PackageInfo | null>(null);
  const last = useRef(0);

  useEffect(() => {
    packagesApi.source(path).then((s) => setInfo(s ? { source: s, savedAt: null } : null)).catch(() => setInfo(null));
    return onPackage((e) => {
      if (e.work === path && e.state !== 'error') setInfo({ source: e.source, savedAt: e.at });
    });
  }, [path]);

  useEffect(() => {
    if (!info || build?.status !== 'ok' || !build.finishedAt || build.finishedAt === last.current) return;
    last.current = build.finishedAt;
    void renderThumbnail(path, 480).then((url) => {
      if (url) void packagesApi.preview(path, url.slice(url.indexOf(',') + 1)).catch(() => {});
    });
  }, [build?.finishedAt, !!info]);

  return info;
}
