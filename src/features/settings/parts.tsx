import type { ReactNode } from 'react';

export function Section({ title, description, action, children }: { title?: ReactNode; description?: ReactNode; action?: ReactNode; children: ReactNode }) {
  return (
    <section className="st-section">
      {(title || description || action) && (
        <div className="st-section-head">
          <div>
            {title && <h3>{title}</h3>}
            {description && <p>{description}</p>}
          </div>
          {action}
        </div>
      )}
      {children}
    </section>
  );
}

export function Card({ children }: { children: ReactNode }) {
  return <div className="st-card">{children}</div>;
}

export function Row({ icon, label, hint, children, onClick, on }: {
  icon?: ReactNode; label: ReactNode; hint?: ReactNode; children?: ReactNode; onClick?: () => void; on?: boolean;
}) {
  const body = (
    <>
      {icon && <span className="st-row-ic">{icon}</span>}
      <span className="st-row-main">
        <span className="st-row-label">{label}</span>
        {hint && <span className="st-row-hint">{hint}</span>}
      </span>
      {children !== undefined && <span className="st-row-side">{children}</span>}
    </>
  );
  return onClick
    ? <button type="button" role="radio" aria-checked={!!on} className={`st-row clickable ${on ? 'on' : ''}`} onClick={onClick}>{body}</button>
    : <div className="st-row">{body}</div>;
}

export const RadioMark = ({ on }: { on: boolean }) => <span className={`st-radio ${on ? 'on' : ''}`} aria-hidden="true" />;
