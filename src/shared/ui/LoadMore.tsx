import { useEffect, useRef } from 'react';

export function LoadMore({ more, busy, onMore, label }: { more: boolean; busy: boolean; onMore: () => void; label: string }) {
  const ref = useRef<HTMLDivElement>(null);
  const cb = useRef(onMore);
  cb.current = onMore;
  useEffect(() => {
    const el = ref.current;
    if (!el || !more) return;
    const io = new IntersectionObserver((es) => { if (es.some((e) => e.isIntersecting)) cb.current(); }, { rootMargin: '200px' });
    io.observe(el);
    return () => io.disconnect();
  }, [more, busy]);
  if (!more && !busy) return null;
  return <div ref={ref} className="load-more muted">{busy ? label : ''}</div>;
}
