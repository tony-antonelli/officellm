import { useEffect, useState } from 'react';
import { chatApi } from './api/client';
import type { RuntimeChoices, TurnOptions } from './types';

const EMPTY: TurnOptions = { model: null, effort: null, access: null };
const cache = new Map<string, Promise<RuntimeChoices>>();
const key = (llm: string) => `officellm.turn.${llm}`;

export function savedOptions(llm: string): TurnOptions {
  try { return { ...EMPTY, ...JSON.parse(localStorage.getItem(key(llm)) || '{}') }; } catch { return EMPTY; }
}

export function choicesFor(llm: string) {
  if (!cache.has(llm)) cache.set(llm, chatApi.choices(llm).catch(() => { cache.delete(llm); return { models: [], efforts: [], access: [], defaultAccess: null }; }));
  return cache.get(llm)!;
}

export function effortsFor(c: RuntimeChoices | null, model: string | null) {
  if (!c) return [];
  const m = c.models.find((x) => x.id === model);
  return m && m.efforts.length ? m.efforts : c.efforts;
}

export function useTurnOptions(llm: string) {
  const [choices, setChoices] = useState<RuntimeChoices | null>(null);
  const [opts, setOpts] = useState<TurnOptions>(() => savedOptions(llm));
  useEffect(() => {
    let alive = true;
    setOpts(savedOptions(llm));
    setChoices(null);
    if (llm) choicesFor(llm).then((c) => { if (alive) setChoices(c); });
    return () => { alive = false; };
  }, [llm]);
  const set = (patch: Partial<TurnOptions>) => setOpts((o) => {
    const next = { ...o, ...patch };
    localStorage.setItem(key(llm), JSON.stringify(next));
    return next;
  });
  const efforts = effortsFor(choices, opts.model);
  const effective: TurnOptions = {
    model: opts.model && choices?.models.some((m) => m.id === opts.model) ? opts.model : null,
    effort: opts.effort && efforts.includes(opts.effort) ? opts.effort : null,
    access: opts.access && choices?.access.includes(opts.access) ? opts.access : null,
  };
  return { choices, opts: effective, efforts, set };
}
