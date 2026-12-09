import { useEffect, useState } from 'react';

export const IS_WEB = import.meta.env.VITE_WEB === '1';
export const SINGLE_TAB = IS_WEB;

const NARROW = '(max-width: 768px)';

export function useMobile() {
  const [on, setOn] = useState(() => IS_WEB && window.matchMedia(NARROW).matches);
  useEffect(() => {
    if (!IS_WEB) return;
    const q = window.matchMedia(NARROW);
    const change = () => setOn(q.matches);
    q.addEventListener('change', change);
    return () => q.removeEventListener('change', change);
  }, []);
  return on;
}
