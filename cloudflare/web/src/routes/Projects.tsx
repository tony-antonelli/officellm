import { Link, useLoaderData } from '@tanstack/react-router';
import { t, when } from '../i18n';
import { TopBar } from './TopBar';

export function Projects() {
  const { me, projects } = useLoaderData({ from: '/' });
  return (
    <div className="flex h-full flex-col">
      <TopBar me={me} />
      <main className="mx-auto w-full max-w-4xl flex-1 overflow-auto px-6 py-8">
        <h1 className="mb-6 text-lg font-semibold">{t.projects}</h1>
        {projects.length === 0 ? (
          <p className="rounded-xl border border-dashed border-line p-10 text-center text-sm text-muted">{t.empty}</p>
        ) : (
          <ul className="grid gap-3 sm:grid-cols-2">
            {projects.map((p) => (
              <li key={p.id} data-kind={p.kind}>
                <Link to="/p/$id" params={{ id: p.id }} search={{ tab: 'preview' }} className="block rounded-xl border border-line bg-white p-4 hover:border-accent">
                  <div className="flex items-center gap-2">
                    <span className="truncate font-medium">{p.name}</span>
                    {p.unread && <span className="size-2 shrink-0 rounded-full bg-accent" />}
                  </div>
                  <div className="mt-1 text-xs text-muted">{t.kinds[p.kind] ?? p.kind} · {t.roles[p.role] ?? p.role}</div>
                  <div className="mt-3 text-xs text-muted">{t.updated(when(p.updatedAt))}</div>
                  {p.role !== 'owner' && <div className="mt-1 text-xs text-muted">{t.owner(p.owner)}</div>}
                </Link>
              </li>
            ))}
          </ul>
        )}
      </main>
    </div>
  );
}
