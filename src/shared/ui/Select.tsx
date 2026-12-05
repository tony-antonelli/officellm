import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { ICheck } from './Icons';

export type SelectOption<T extends string = string> = { value: T; label: ReactNode; hint?: ReactNode; disabled?: boolean; danger?: boolean };

type Place = { left: number; top: number; width: number; up: boolean; max: number };

export default function Select<T extends string = string>({ value, options, onChange, placeholder, className = '', disabled, ariaLabel, title }: {
  value: T; options: SelectOption<T>[]; onChange: (v: T) => void; placeholder?: ReactNode;
  className?: string; disabled?: boolean; ariaLabel?: string; title?: string;
}) {
  const [open, setOpen] = useState(false);
  const [hot, setHot] = useState(-1);
  const [place, setPlace] = useState<Place | null>(null);
  const btn = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const current = options.find((o) => o.value === value);

  const measure = () => {
    const r = btn.current?.getBoundingClientRect();
    if (!r) return;
    const below = window.innerHeight - r.bottom - 12;
    const above = r.top - 12;
    const up = below < 220 && above > below;
    setPlace({ left: r.left, top: up ? r.top - 6 : r.bottom + 6, width: r.width, up, max: Math.min(320, up ? above : below) });
  };

  useLayoutEffect(() => { if (open) measure(); }, [open]);
  useEffect(() => {
    if (!open) return;
    setHot(Math.max(0, options.findIndex((o) => o.value === value)));
    const away = (e: MouseEvent) => {
      const n = e.target as Node;
      if (!btn.current?.contains(n) && !list.current?.contains(n)) setOpen(false);
    };
    const close = () => setOpen(false);
    window.addEventListener('mousedown', away, true);
    window.addEventListener('resize', close);
    window.addEventListener('scroll', measure, true);
    return () => { window.removeEventListener('mousedown', away, true); window.removeEventListener('resize', close); window.removeEventListener('scroll', measure, true); };
  }, [open]);
  useEffect(() => { list.current?.querySelector<HTMLElement>(`[data-i="${hot}"]`)?.scrollIntoView({ block: 'nearest' }); }, [hot]);

  const pick = (o: SelectOption<T> | undefined) => {
    if (!o || o.disabled) return;
    setOpen(false);
    btn.current?.focus();
    if (o.value !== value) onChange(o.value);
  };
  const step = (d: number) => {
    if (!options.length) return;
    let i = hot;
    for (let k = 0; k < options.length; k++) {
      i = (i + d + options.length) % options.length;
      if (!options[i].disabled) break;
    }
    setHot(i);
  };
  const onKey = (e: KeyboardEvent) => {
    if (disabled) return;
    if (!open) {
      if (['ArrowDown', 'ArrowUp', 'Enter', ' '].includes(e.key)) { e.preventDefault(); setOpen(true); }
      return;
    }
    if (e.key === 'ArrowDown') { e.preventDefault(); step(1); }
    else if (e.key === 'ArrowUp') { e.preventDefault(); step(-1); }
    else if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); pick(options[hot]); }
    else if (e.key === 'Escape' || e.key === 'Tab') { e.preventDefault(); e.stopPropagation(); setOpen(false); }
  };

  return (
    <>
      <button
        ref={btn} type="button" className={`ui-select ${open ? 'open' : ''} ${className}`} disabled={disabled}
        aria-haspopup="listbox" aria-expanded={open} aria-label={ariaLabel} title={title}
        onClick={() => setOpen((x) => !x)} onKeyDown={onKey}
      >
        <span className={`ui-select-value ${current ? '' : 'placeholder'}`}>{current ? current.label : placeholder}</span>
        <svg className="ui-select-chev" width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round"><path d="m5 6.5 3-3 3 3M5 9.5l3 3 3-3" /></svg>
      </button>
      {open && place && createPortal(
        <div
          ref={list} role="listbox" className={`ui-select-pop ${place.up ? 'up' : ''}`}
          style={{ left: place.left, top: place.top, minWidth: place.width, maxHeight: place.max, transform: place.up ? 'translateY(-100%)' : undefined }}
        >
          {options.map((o, i) => (
            <div
              key={o.value} data-i={i} role="option" aria-selected={o.value === value} aria-disabled={o.disabled}
              className={`ui-select-opt ${i === hot ? 'hot' : ''} ${o.value === value ? 'on' : ''} ${o.disabled ? 'off' : ''} ${o.danger ? 'danger' : ''}`}
              onMouseEnter={() => !o.disabled && setHot(i)} onMouseDown={(e) => e.preventDefault()} onClick={() => pick(o)}
            >
              <span className="ui-select-opt-main">
                <span className="ui-select-opt-label">{o.label}</span>
                {o.hint && <span className="ui-select-opt-hint">{o.hint}</span>}
              </span>
              {o.value === value && <ICheck size={13} />}
            </div>
          ))}
        </div>,
        document.body,
      )}
    </>
  );
}
