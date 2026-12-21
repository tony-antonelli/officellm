type Listed = { file: string; missing: boolean; hidden: boolean };
type Order = { slides: string[]; [key: string]: unknown };

export const hiddenFiles = (v: unknown) => new Set(Array.isArray(v) ? v.map(String) : []);

export const playable = <T extends Listed>(slides: T[]) => slides.filter((s) => !s.missing && !s.hidden);

export function playIndex(slides: Listed[], current: number) {
  const before = playable(slides.slice(0, current)).length;
  return Math.max(0, Math.min(before, playable(slides).length - 1));
}

export function arrange<T extends Order>(deck: T, slides: string[], hidden: Set<string>): T {
  const { hidden: _, ...rest } = deck;
  const kept = [...new Set(slides)].filter((f) => hidden.has(f));
  return { ...rest, slides, ...(kept.length ? { hidden: kept } : {}) } as unknown as T;
}
