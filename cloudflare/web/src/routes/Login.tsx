import { useLoaderData, useSearch } from '@tanstack/react-router';
import { loginUrl } from '../api';
import { t } from '../i18n';

export function Login() {
  const { error } = useSearch({ from: '/login' });
  const providers = useLoaderData({ from: '/login' });
  return (
    <main className="grid h-full place-items-center px-6">
      <div className="w-full max-w-sm text-center">
        <img src="/app/icon.png" alt="" className="mx-auto mb-6 size-14 rounded-2xl" />
        <h1 className="text-xl font-semibold">{t.signInTitle}</h1>
        <p className="mt-2 text-sm text-muted">{t.signInBody}</p>
        {error && <p className="mt-4 rounded-lg bg-red-50 px-3 py-2 text-sm text-red-700">{t.signInFailed}</p>}
        <div className="mt-8 grid gap-3">
          {providers.map((p, i) => (
            <a
              key={p}
              href={loginUrl(p)}
              className={i === 0
                ? 'rounded-lg bg-accent px-4 py-2.5 text-sm font-medium text-white hover:bg-accent-hover'
                : 'rounded-lg border border-line bg-white px-4 py-2.5 text-sm font-medium hover:bg-sunken'}
            >
              {t[p]}
            </a>
          ))}
        </div>
      </div>
    </main>
  );
}
