import type { Peer } from '../../shared/types';
import { tint } from '../../shared/people';
import { useT } from '../../shared/i18n';

export default function Viewers({ people }: { people: Peer[] }) {
  const t = useT().sync;
  if (!people.length) return null;
  const names = people.map((p) => p.name || '?');
  return (
    <div className="viewers" role="status">
      <span className="faces">
        {people.slice(0, 3).map((p) => (
          <span key={p.id} className="face" style={{ borderColor: tint(p.id) }}>
            {p.avatarUrl ? <img src={p.avatarUrl} alt="" /> : <span style={{ background: tint(p.id) }}>{(p.name[0] || '?').toUpperCase()}</span>}
          </span>
        ))}
      </span>
      <span className="viewers-text">{t.viewingPage(names)}</span>
    </div>
  );
}
