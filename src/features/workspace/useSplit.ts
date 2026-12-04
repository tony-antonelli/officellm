import { useState } from 'react';

const KEY = 'officellm.split';
const MIN = 28;
const MAX = 70;

export function useSplit(initial = 44) {
  const [split, setSplit] = useState(() => Number(localStorage.getItem(KEY) || initial));

  const startDrag = (e: React.MouseEvent) => {
    e.preventDefault();
    const box = (e.currentTarget.parentElement as HTMLElement).getBoundingClientRect();
    const move = (ev: MouseEvent) => {
      const v = Math.min(MAX, Math.max(MIN, ((ev.clientX - box.left) / box.width) * 100));
      setSplit(v);
      localStorage.setItem(KEY, String(v));
    };
    const up = () => {
      window.removeEventListener('mousemove', move);
      window.removeEventListener('mouseup', up);
      document.body.classList.remove('resizing');
    };
    document.body.classList.add('resizing');
    window.addEventListener('mousemove', move);
    window.addEventListener('mouseup', up);
  };

  return { split, startDrag };
}
