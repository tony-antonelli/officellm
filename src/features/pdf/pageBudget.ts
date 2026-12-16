export function farPages(drawn: number[], visible: number[], keep: number): number[] {
  if (!visible.length) return [];
  const first = Math.min(...visible) - keep;
  const last = Math.max(...visible) + keep;
  return drawn.filter((page) => page < first || page > last);
}
