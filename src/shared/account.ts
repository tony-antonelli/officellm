import { useSyncExternalStore } from 'react';
import { Identify, identify, reset, setUserId } from '@amplitude/unified';
import { accountApi } from './api/client';
import type { Account, AuthProvider } from './types';

export type AccountStore = {
  loaded: boolean;
  onboarded: boolean;
  account: Account | null;
  server: string;
  signingIn: AuthProvider | null;
};

let state: AccountStore = { loaded: false, onboarded: false, account: null, server: '', signingIn: null };
const subscribers = new Set<() => void>();

const sameProfile = (a: Account, b: Account) =>
  a.id === b.id && a.name === b.name && a.email === b.email && a.avatarUrl === b.avatarUrl && a.provider === b.provider;

const optional = (who: Identify, key: string, value: string | null) =>
  value ? who.set(key, value) : who.unset(key);

const track = (before: Account | null, after: Account | null) => {
  if (after) {
    if (before && before.id !== after.id) reset();
    if (before?.id !== after.id) setUserId(after.id);
    if (before && sameProfile(before, after)) return;
    const who = new Identify().set('name', after.name).set('provider', String(after.provider));
    optional(who, 'email', after.email);
    optional(who, 'avatar', after.avatarUrl);
    identify(who);
  } else if (before) {
    reset();
  }
};

const set = (patch: Partial<AccountStore>) => {
  const before = state.account;
  state = { ...state, ...patch };
  if ('account' in patch) track(before, state.account);
  subscribers.forEach((f) => f());
};

const subscribe = (f: () => void) => {
  subscribers.add(f);
  return () => { subscribers.delete(f); };
};

export const useAccount = () => useSyncExternalStore(subscribe, () => state);

export async function initAccount() {
  try {
    const s = await accountApi.state();
    set({ ...s, loaded: true });
    if (s.account) {
      const account = await accountApi.refresh().catch(() => s.account);
      set({ account });
    }
  } catch {
    set({ loaded: true, onboarded: true });
  }
}

export async function signIn(provider: AuthProvider) {
  set({ signingIn: provider });
  try {
    const account = await accountApi.login(provider);
    set({ account });
    return account;
  } finally {
    set({ signingIn: null });
  }
}

export const cancelSignIn = () => accountApi.cancelLogin().catch(() => {});

export async function signOut() {
  await accountApi.logout();
  set({ account: null });
}

export async function resetEverything() {
  const s = await accountApi.resetSettings();
  set({ onboarded: s.onboarded });
}

export async function finishOnboarding() {
  const s = await accountApi.finishOnboarding();
  set({ onboarded: s.onboarded });
}
