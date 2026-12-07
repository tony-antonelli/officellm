import type { Peer } from '../../shared/types';
import { tint } from '../../shared/people';
import { useT } from '../../shared/i18n';

export default function Viewers({ people, page, onJump }: { people: Peer[]; page: number; onJump?: (p: Peer) => void }) {
  const t = useT().sync;
  const seen = new Set<string>();
  const peers = people.filter((p) => (p.page ?? 0) > 0 && !seen.has(p.id) && seen.add(p.id));
  if (!peers.length) return null;
  const here = peers.filter((p) => p.page === page);
  const counts = new Map<number, number>();
  for (const p of peers) counts.set(p.page!, (counts.get(p.page!) ?? 0) + 1);
  const target = here.length ? page : [...counts].sort((a, b) => b[1] - a[1] || Math.abs(a[0] - page) - Math.abs(b[0] - page))[0][0];
  const shown = here.length ? here : peers.filter((p) => p.page === target);
  const names = shown.map((p) => p.name || '?');
  const away = !here.length && !!onJump;
  return (
    <div className="viewers" role="status" style={away ? { pointerEvents: 'auto', cursor: 'pointer' } : undefined}
      title={away ? t.jumpToPage(names[0], target) : undefined} onClick={away ? () => onJump(shown[0]) : undefined}>
      <span className="faces">
        {shown.slice(0, 3).map((p) => (
          <span key={p.id} className="face" style={{ borderColor: tint(p.id) }}>
            {p.avatarUrl ? <img src={p.avatarUrl} alt="" /> : <span style={{ background: tint(p.id) }}>{(p.name[0] || '?').toUpperCase()}</span>}
          </span>
        ))}
      </span>
      <span className="viewers-text">{here.length ? t.viewingPage(names) : t.readingPage(names, target)}</span>
    </div>
  );
}
