import { useCallback, useEffect, useState } from 'react';
import { buildApi, projectsApi } from '../../shared/api/client';
import { onBuild } from '../../shared/api/events';
import type { BuildState, Manifest, ProjectCommand } from '../../shared/types';

export function useProject(path: string) {
  const [manifest, setManifest] = useState<Manifest | null>(null);
  const [build, setBuild] = useState<BuildState | null>(null);
  const [error, setError] = useState('');

  useEffect(() => {
    projectsApi.open(path).then(setManifest).catch((e) => setError(String(e)));
    buildApi.watch(path).then(setBuild).catch((e) => setError(String(e)));
    const off = onBuild((s) => { if (s.project === path) setBuild(s); });
    return () => { off(); buildApi.unwatch(path); };
  }, [path]);

  const reload = useCallback(() => projectsApi.open(path).then(setManifest), [path]);
  const apply = useCallback((op: ProjectCommand) => projectsApi.apply(path, op).then((m) => { setManifest(m); return m; }), [path]);

  const createConversation = useCallback(async (llm: string, purpose: string, learn = false) => {
    const c = await projectsApi.createConversation(path, llm, purpose, learn);
    setManifest((m) => (m ? { ...m, conversations: [c, ...m.conversations] } : m));
    return c;
  }, [path]);

  return { manifest, setManifest, build, error, setError, reload, apply, createConversation };
}
