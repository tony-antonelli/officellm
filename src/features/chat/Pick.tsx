import { useEffect, useRef, useState, type ReactNode } from 'react';
import { ICheck, IChevron } from '../../shared/ui/Icons';

export type PickItem = { value: string; label: string; tip?: string; icon?: ReactNode; warn?: boolean; section?: string; on?: boolean; sub?: PickItem[] };

export default function Pick({ icon, label, title, items, value, onPick, tone, disabled }: {
  icon?: ReactNode; label: ReactNode; title: string; items: PickItem[]; value: string;
  onPick: (v: string) => void; tone?: string; disabled?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const [expanded, setExpanded] = useState<string | null>(null);
  useEffect(() => { if (open) setExpanded(items.find((it) => it.sub?.some((x) => x.on))?.value ?? null); }, [open]);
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
          {items.map((it, i) => { const on = it.on ?? it.value === value; const sub = it.sub?.length ? it.sub : null; const wide = expanded === it.value; return (
            <div key={`${it.section ?? ''}:${it.value}`}>
              {it.section && it.section !== items[i - 1]?.section && <div className="pick-head">{it.section}</div>}
              <button
                type="button" role={sub ? 'menuitem' : 'menuitemradio'} aria-checked={sub ? undefined : on} aria-expanded={sub ? wide : undefined}
                className={`pick-row ${on ? 'on' : ''} ${it.warn ? 'warn' : ''}`}
                onClick={() => { if (sub) { setExpanded(wide ? null : it.value); return; } onPick(it.value); setOpen(false); }}
              >
                {it.icon && <span className="pick-ic">{it.icon}</span>}
                <span className="pick-main">
                  <span className="ellipsis">{it.label}</span>
                  {it.tip && <span className="pick-tip">{it.tip}</span>}
                </span>
                <span className={`pick-check ${sub ? 'pick-more' : ''}`}>{sub ? <IChevron size={12} className={wide ? 'open' : ''} /> : on && <ICheck size={13} />}</span>
              </button>
              {sub && wide && (
                <div className="pick-sub" role="group">
                  {sub.map((x) => (
                    <button key={x.value} type="button" role="menuitemradio" aria-checked={!!x.on}
                      className={`pick-row ${x.on ? 'on' : ''}`} onClick={() => { onPick(x.value); setOpen(false); }}>
                      {x.icon && <span className="pick-ic">{x.icon}</span>}
                      <span className="pick-main">
                        <span className="ellipsis">{x.label}</span>
                        {x.tip && <span className="pick-tip">{x.tip}</span>}
                      </span>
                      <span className="pick-check">{x.on && <ICheck size={13} />}</span>
                    </button>
                  ))}
                </div>
              )}
            </div>
          ); })}
        </div>
      )}
    </div>
  );
}
