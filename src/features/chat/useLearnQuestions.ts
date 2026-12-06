import { useEffect, useState } from 'react';
import { projectsApi } from '../../shared/api/client';

const asked = new Map<string, Promise<string[]>>();

export function useLearnQuestions(path: string, on: boolean): string[] | null {
  const [list, setList] = useState<string[] | null>(null);
  useEffect(() => {
    if (!on) return;
    let live = true;
    let job = asked.get(path);
    if (!job) {
      job = projectsApi.learnQuestions(path).catch(() => [] as string[]);
      asked.set(path, job);
      job.then((q) => { if (!q.length) asked.delete(path); });
    }
    job.then((q) => { if (live) setList(q); });
    return () => { live = false; };
  }, [path, on]);
  return on ? list : null;
}
