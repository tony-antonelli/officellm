import { useEffect, useRef, useState, type ReactNode } from 'react';
import { ICheck } from '../../shared/ui/Icons';

export type PickItem = { value: string; label: string; tip?: string; icon?: ReactNode; warn?: boolean; section?: string; on?: boolean };

export default function Pick({ icon, label, title, items, value, onPick, tone, disabled }: {
  icon?: ReactNode; label: ReactNode; title: string; items: PickItem[]; value: string;
  onPick: (v: string) => void; tone?: string; disabled?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const down = (e: MouseEvent) => { if (!box.current?.contains(e.target as Node)) setOpen(false); };
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape') setOpen(false); };
    window.addEventListener('mousedown', down);
    window.addEventListener('keydown', key);
    return () => { window.removeEventListener('mousedown', down); window.removeEventListener('keydown', key); };
  }, [open]);

  return (
    <div className="pick" ref={box}>
      <button
        type="button" className={`pick-btn ${open ? 'on' : ''} ${tone ?? ''}`} title={title}
        disabled={disabled} aria-expanded={open} onClick={() => setOpen((v) => !v)}
      >
        {icon}
        <span className="ellipsis">{label}</span>
      </button>
      {open && (
        <div className="pick-pop" role="menu">
          {items.map((it, i) => { const on = it.on ?? it.value === value; return (
            <div key={`${it.section ?? ''}:${it.value}`}>
              {it.section && it.section !== items[i - 1]?.section && <div className="pick-head">{it.section}</div>}
              <button
                type="button" role="menuitemradio" aria-checked={on}
                className={`pick-row ${on ? 'on' : ''} ${it.warn ? 'warn' : ''}`}
                onClick={() => { onPick(it.value); setOpen(false); }}
              >
                {it.icon && <span className="pick-ic">{it.icon}</span>}
                <span className="pick-main">
                  <span className="ellipsis">{it.label}</span>
                  {it.tip && <span className="pick-tip">{it.tip}</span>}
                </span>
                <span className="pick-check">{on && <ICheck size={13} />}</span>
              </button>
            </div>
          ); })}
        </div>
      )}
    </div>
  );
}
