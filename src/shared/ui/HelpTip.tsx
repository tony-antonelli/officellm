import { useEffect, useRef, useState, type ReactNode } from 'react';

export default function HelpTip({ children, label, icon }: { children: ReactNode; label: string; icon?: ReactNode }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (!open) return;
    const away = (e: MouseEvent) => { if (!box.current?.contains(e.target as Node)) setOpen(false); };
    const key = (e: KeyboardEvent) => { if (e.key === 'Escape') setOpen(false); };
    window.addEventListener('mousedown', away);
    window.addEventListener('keydown', key);
    return () => { window.removeEventListener('mousedown', away); window.removeEventListener('keydown', key); };
  }, [open]);
  return (
    <span className="help-tip" ref={box}>
      <button type="button" className={`help-tip-btn ${open ? 'on' : ''}`} aria-label={label} aria-expanded={open} title={label} onClick={() => setOpen((x) => !x)}>{icon ?? '?'}</button>
      {open && <div className="help-tip-pop" role="tooltip">{children}</div>}
    </span>
  );
}
