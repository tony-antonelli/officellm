import { useSyncExternalStore } from 'react';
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

const set = (patch: Partial<AccountStore>) => {
  state = { ...state, ...patch };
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

export async function finishOnboarding() {
  const s = await accountApi.finishOnboarding();
  set({ onboarded: s.onboarded });
}
