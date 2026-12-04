import { invoke } from '@tauri-apps/api/core';
import { useSyncExternalStore } from 'react';

export type Lang = 'vi' | 'en';
export type Settings = { lang: Lang; llm?: string; useCases?: string[]; useOther?: string };

const KEY = 'officellm.settings';
const DEFAULTS: Settings = { lang: 'vi' };

function load(): Settings {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) || 'null');
    return { ...DEFAULTS, ...(saved && typeof saved === 'object' ? saved : {}) };
  } catch {
    return DEFAULTS;
  }
}

let state = load();
const subscribers = new Set<() => void>();

const subscribe = (f: () => void) => {
  subscribers.add(f);
  return () => { subscribers.delete(f); };
};

function applyLanguage() {
  document.documentElement.lang = state.lang;
  invoke('set_language', { lang: state.lang }).catch(() => {});
}

export const getSettings = () => state;

export function updateSettings(patch: Partial<Settings>) {
  const next = { ...state, ...patch };
  const langChanged = next.lang !== state.lang;
  state = next;
  localStorage.setItem(KEY, JSON.stringify(state));
  if (langChanged) applyLanguage();
  subscribers.forEach((f) => f());
}

export const useSettings = () => useSyncExternalStore(subscribe, getSettings);

export const initSettings = applyLanguage;
