import { useLoaderData } from '@tanstack/react-router';
import { logout } from '../api';
import { t, when } from '../i18n';

export function Projects() {
  const { me, projects } = useLoaderData({ from: '/' });
  const signOut = async () => {
    await logout();
    window.location.assign('/app/login');
  };
  return (
    <div className="flex h-full flex-col">
      <header className="flex items-center gap-3 border-b border-line bg-white px-6 py-3">
        <img src="/app/icon.png" alt="" className="size-7 rounded-lg" />
        <span className="font-semibold">OfficeLLM</span>
        <span className="flex-1" />
        <a href="https://officellm.vn/download" className="text-sm text-muted hover:text-ink">{t.getApp}</a>
        {me.avatarUrl ? <img src={me.avatarUrl} alt="" className="size-7 rounded-full" /> : null}
        <span className="text-sm">{me.name}</span>
        <button onClick={signOut} className="rounded-md border border-line px-3 py-1 text-sm hover:bg-sunken">{t.signOut}</button>
      </header>
      <main className="mx-auto w-full max-w-4xl flex-1 overflow-auto px-6 py-8">
        <h1 className="mb-6 text-lg font-semibold">{t.projects}</h1>
        {projects.length === 0 ? (
          <p className="rounded-xl border border-dashed border-line p-10 text-center text-sm text-muted">{t.empty}</p>
        ) : (
          <ul className="grid gap-3 sm:grid-cols-2">
            {projects.map((p) => (
              <li key={p.id} data-kind={p.kind} className="rounded-xl border border-line bg-white p-4">
                <div className="flex items-center gap-2">
                  <span className="truncate font-medium">{p.name}</span>
                  {p.unread && <span className="size-2 shrink-0 rounded-full bg-accent" />}
                </div>
                <div className="mt-1 text-xs text-muted">{t.kinds[p.kind] ?? p.kind} · {t.roles[p.role] ?? p.role}</div>
                <div className="mt-3 text-xs text-muted">{t.updated(when(p.updatedAt))}</div>
                {p.role !== 'owner' && <div className="mt-1 text-xs text-muted">{t.owner(p.owner)}</div>}
              </li>
            ))}
          </ul>
        )}
      </main>
    </div>
  );
}
