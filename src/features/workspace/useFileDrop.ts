import { useEffect, useRef, useState } from 'react';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { getT } from '../../shared/i18n';
import { useTabActiveRef } from '../../shared/ui/TabContext';

export type DropTarget = 'chat' | 'truth' | 'resources';

function targetAt(pos?: { x: number; y: number }): DropTarget | null {
  if (!pos) return null;
  const el = document.elementFromPoint(pos.x / devicePixelRatio, pos.y / devicePixelRatio) as HTMLElement | null;
  return (el?.closest('[data-drop]')?.getAttribute('data-drop') as DropTarget) || null;
}

export function useFileDrop(onDrop: (target: DropTarget, paths: string[]) => void, blocked?: () => string) {
  const [hint, setHint] = useState('');
  const cb = useRef(onDrop);
  cb.current = onDrop;
  const stop = useRef(blocked);
  stop.current = blocked;
  const live = useTabActiveRef();

  useEffect(() => {
    const un = getCurrentWebview().onDragDropEvent((e) => {
      if (!live.current) return;
      const p = e.payload as { type: string; position?: { x: number; y: number }; paths?: string[] };
      if (p.type === 'leave') { setHint(''); return; }
      const target = targetAt(p.position);
      const no = stop.current?.() || '';
      if (p.type === 'over' || p.type === 'enter') { setHint(no || (target ? getT().drop[target] : '')); return; }
      if (no) { setHint(''); return; }
      if (p.type !== 'drop') return;
      setHint('');
      if (target && p.paths?.length) cb.current(target, p.paths);
    });
    return () => { un.then((f) => f()); };
  }, []);

  return hint;
}
