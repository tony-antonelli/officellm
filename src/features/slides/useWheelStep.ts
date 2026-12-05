import { useEffect, useRef, type RefObject } from 'react';

const THRESHOLD = 50;
const QUIET = 220;
const UNIT = [1, 16, 400];

export function useWheelStep(ref: RefObject<HTMLElement | null>, step: (dir: 1 | -1) => void, skip = '') {
  const fn = useRef(step);
  fn.current = step;
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    let acc = 0;
    let locked = false;
    let timer = 0;
    const wheel = (e: WheelEvent) => {
      if (e.ctrlKey || e.metaKey) return;
      if (skip && (e.target as HTMLElement | null)?.closest?.(skip)) return;
      e.preventDefault();
      window.clearTimeout(timer);
      timer = window.setTimeout(() => { acc = 0; locked = false; }, QUIET);
      if (locked) return;
      const d = Math.abs(e.deltaY) >= Math.abs(e.deltaX) ? e.deltaY : e.deltaX;
      acc += d * (UNIT[e.deltaMode] ?? 1);
      if (Math.abs(acc) < THRESHOLD) return;
      fn.current(acc > 0 ? 1 : -1);
      acc = 0;
      locked = true;
    };
    el.addEventListener('wheel', wheel, { passive: false });
    return () => { el.removeEventListener('wheel', wheel); window.clearTimeout(timer); };
  }, [ref, skip]);
}
