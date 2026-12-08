import { useEffect, useRef, useState, type MouseEvent as RMouseEvent, type ReactNode } from 'react';

type Drag = { mode: 'move' | 'size'; dx: number; dy: number };

const MIN_W = 240;
const MAX_W = 1200;
const MIN_H = 160;
const MAX_H = 900;
const clamp = (n: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, n));

export default function ChartBox({ left, top, width, height, locked, onMove, onResize, children }: {
  left: number; top: number; width: number; height: number; locked?: boolean;
  onMove: (left: number, top: number) => void; onResize: (width: number, height: number) => void;
  children: (width: number, height: number) => ReactNode;
}) {
  const [drag, setDrag] = useState<Drag | null>(null);
  const stop = useRef<(() => void) | null>(null);
  useEffect(() => () => stop.current?.(), []);

  const begin = (e: RMouseEvent, mode: Drag['mode']) => {
    if (locked || e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    const x0 = e.clientX;
    const y0 = e.clientY;
    let last: Drag = { mode, dx: 0, dy: 0 };
    const move = (ev: MouseEvent) => { last = { mode, dx: ev.clientX - x0, dy: ev.clientY - y0 }; setDrag(last); };
    const end = () => {
      window.removeEventListener('mousemove', move);
      window.removeEventListener('mouseup', up);
      document.body.classList.remove('sh-dragging');
      stop.current = null;
    };
    const up = () => {
      end();
      setDrag(null);
      if (Math.abs(last.dx) < 3 && Math.abs(last.dy) < 3) return;
      if (mode === 'move') onMove(Math.max(0, left + last.dx), Math.max(0, top + last.dy));
      else onResize(clamp(Math.round(width + last.dx), MIN_W, MAX_W), clamp(Math.round(height + last.dy), MIN_H, MAX_H));
    };
    stop.current = end;
    document.body.classList.add('sh-dragging');
    window.addEventListener('mousemove', move);
    window.addEventListener('mouseup', up);
  };

  const moving = drag?.mode === 'move';
  const w = drag?.mode === 'size' ? clamp(width + drag.dx, MIN_W, MAX_W) : width;
  const h = drag?.mode === 'size' ? clamp(height + drag.dy, MIN_H, MAX_H) : height;
  return (
    <div className={`sh-chart-at${drag ? ' busy' : ''}${locked ? '' : ' free'}`}
      style={{ left: Math.max(0, left + (moving ? drag.dx : 0)), top: Math.max(0, top + (moving ? drag.dy : 0)) }}
      onMouseDownCapture={(e) => { const t = e.target as Element; if (t.closest('.sh-chart-head') && !t.closest('button')) begin(e, 'move'); }}>
      {children(w, h)}
      {!locked && <span className="sh-chart-size" onMouseDown={(e) => begin(e, 'size')} />}
    </div>
  );
}
