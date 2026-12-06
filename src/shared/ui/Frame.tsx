import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { useT } from '../i18n';
import { IGear } from './Icons';
import { useOpenSettings } from './SettingsContext';
import { useTabActive } from './TabContext';

export type RailBadge = { kind: 'count'; value: number } | { kind: 'dot'; tone: 'run' | 'wait' };

let lastWide: boolean | null = null;

export function AppFrame({ rail, wide = false, status, children }: { rail: ReactNode; wide?: boolean; status?: ReactNode; children: ReactNode }) {
  const t = useT();
  const active = useTabActive();
  const [motion, setMotion] = useState('');
  useLayoutEffect(() => {
    if (!active) return;
    const changed = lastWide !== wide;
    const resize = lastWide !== null && changed ? (wide ? 'growing' : 'shrinking') : '';
    lastWide = wide;
    if (!changed) { setMotion(''); return; }
    setMotion(`enter ${resize}`);
    const done = window.setTimeout(() => setMotion(''), 900);
    return () => window.clearTimeout(done);
  }, [active, wide]);
  return (
    <>
      <div className={`frame-body ${status ? 'has-status' : ''}`}>
        <nav className={`rail ${wide ? 'wide' : ''} ${motion}`} aria-label={t.common.nav}>{rail}</nav>
        <main className="card">{children}</main>
      </div>
      {status}
    </>
  );
}

export function RailGroup({ kind, children }: { kind: 'top' | 'actions' | 'spaces' | 'end'; children: ReactNode }) {
  return <div className={`rail-group ${kind}`}>{children}</div>;
}

export function RailButton({ tip, label, active, expanded, onClick, children }: {
  tip: string; label?: string; active?: boolean; expanded?: boolean; onClick?: () => void; children: ReactNode;
}) {
  return (
    <button
      className="rail-btn" data-tip={tip} aria-label={tip}
      aria-current={active ? 'page' : undefined} aria-expanded={expanded}
      onClick={onClick}
    >
      {children}
      {label && <span className="rail-label">{label}</span>}
    </button>
  );
}

export function RailSpace({ label, tip, icon, active, badge, onClick }: {
  label: string; tip?: string; icon: ReactNode; active: boolean; badge?: RailBadge; onClick: () => void;
}) {
  return (
    <button className="rail-space" data-tip={tip || label} aria-current={active ? 'page' : undefined} onClick={onClick}>
      {icon}
      <span className="rail-space-label">{label}</span>
      {badge?.kind === 'count' && badge.value > 0 && <span className="rail-badge">{badge.value > 99 ? '99+' : badge.value}</span>}
      {badge?.kind === 'dot' && <span className={`rail-badge dot ${badge.tone}`} />}
    </button>
  );
}

export function RailPopover({ align, trigger, children }: {
  align: 'top' | 'bottom' | 'up';
  trigger: (open: boolean, toggle: () => void) => ReactNode;
  children: (close: () => void) => ReactNode;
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
    <div className="rail-pop" ref={box}>
      {trigger(open, () => setOpen((v) => !v))}
      {open && <div className={`rail-menu ${align}`} role="menu">{children(() => setOpen(false))}</div>}
    </div>
  );
}

export function SettingsButton({ labeled }: { labeled?: boolean }) {
  const t = useT();
  const open = useOpenSettings();
  return <RailButton tip={t.rail.settings} label={labeled ? t.settings.title : undefined} onClick={() => open()}><IGear /></RailButton>;
}
