export type PlanTab = { id: string; project: string | null };

export type PlanInput = {
  tabs: PlanTab[];
  active: string;
  now: number;
  lastUsed: (id: string) => number | undefined;
  asleep: (id: string) => boolean;
  held: (id: string) => boolean;
  liveTabs: number;
  idleMs: number;
  release: boolean;
};

export type Plan = { live: Set<string>; sleep: string[]; held: string[] };

export function planTabs({ tabs, active, now, lastUsed, asleep, held, liveTabs, idleMs, release }: PlanInput): Plan {
  const live = new Set([active]);
  const sleep: string[] = [];
  const kept: string[] = [];
  const candidates = tabs
    .flatMap((t) => {
      const at = lastUsed(t.id);
      return t.project && t.id !== active && at !== undefined && !asleep(t.id) ? [{ id: t.id, at }] : [];
    })
    .sort((a, b) => b.at - a.at);
  for (const { id, at } of candidates) {
    const fits = !release && live.size < liveTabs && now - at < idleMs;
    if (fits) live.add(id);
    else if (held(id)) { live.add(id); kept.push(id); }
    else sleep.push(id);
  }
  return { live, sleep, held: kept };
}
