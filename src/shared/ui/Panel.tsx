import type { ReactNode } from 'react';
import { IChevron } from './Icons';

export function PanelHeader({ title, children }: { title: ReactNode; children?: ReactNode }) {
  return (
    <div className="panel-head">
      <h2 className="panel-title">{title}</h2>
      {children && <div className="panel-actions">{children}</div>}
    </div>
  );
}

export function PanelSection({ label, count, collapsed, onToggle, action, children }: {
  label: string; count?: number; collapsed?: boolean; onToggle?: () => void; action?: ReactNode; children: ReactNode;
}) {
  return (
    <section className={`panel-section ${collapsed ? 'collapsed' : ''}`}>
      <div className="panel-section-head">
        {onToggle
          ? <button className="panel-section-toggle" aria-expanded={!collapsed} onClick={onToggle}>{label}<IChevron size={12} /></button>
          : <span>{label}</span>}
        {count !== undefined && count > 0 && <span className="panel-count">{count}</span>}
        {action && <span className="panel-section-action">{action}</span>}
      </div>
      {!collapsed && <ul className="panel-list">{children}</ul>}
    </section>
  );
}
