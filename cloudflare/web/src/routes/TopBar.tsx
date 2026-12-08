import type { ReactNode } from 'react';
import { logout, type Me } from '../api';
import { t } from '../i18n';

export function TopBar({ me, children }: { me: Me; children?: ReactNode }) {
  const signOut = async () => {
    await logout();
    window.location.assign('/app/login');
  };
  return (
    <header className="flex items-center gap-3 border-b border-line bg-white px-6 py-3">
      <a href="/app/" className="flex items-center gap-2">
        <img src="/app/icon.png" alt="" className="size-7 rounded-lg" />
        <span className="font-semibold">OfficeLLM</span>
      </a>
      {children}
      <span className="flex-1" />
      <a href="https://officellm.vn/download" className="hidden text-sm text-muted hover:text-ink sm:inline">{t.getApp}</a>
      {me.avatarUrl ? <img src={me.avatarUrl} alt="" className="size-7 rounded-full" /> : null}
      <span className="hidden text-sm sm:inline">{me.name}</span>
      <button onClick={signOut} className="rounded-md border border-line px-3 py-1 text-sm hover:bg-sunken">{t.signOut}</button>
    </header>
  );
}

export const button = 'rounded-md border border-line bg-white px-3 py-1.5 text-sm hover:bg-sunken disabled:opacity-50';
export const primary = 'rounded-md bg-accent px-3 py-1.5 text-sm font-medium text-white hover:bg-accent-hover disabled:opacity-50';
export const input = 'rounded-md border border-line bg-white px-3 py-1.5 text-sm outline-none focus:border-accent';
