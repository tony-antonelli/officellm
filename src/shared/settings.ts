import { invoke } from '@tauri-apps/api/core';
import { useSyncExternalStore } from 'react';
import type { MemoryMode } from './memoryPolicy';

export type Lang = 'vi' | 'en';
export type Theme = 'system' | 'light' | 'dark';
export type Settings = { lang: Lang; theme?: Theme; llm?: string; useCases?: string[]; useOther?: string; memory?: MemoryMode; memoryLimit?: number };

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

const darkQuery = window.matchMedia('(prefers-color-scheme: dark)');

function applyTheme() {
  const theme = state.theme || 'system';
  const dark = theme === 'dark' || (theme === 'system' && darkQuery.matches);
  document.documentElement.dataset.theme = dark ? 'dark' : 'light';
}

darkQuery.addEventListener('change', applyTheme);

export const getSettings = () => state;

export function updateSettings(patch: Partial<Settings>) {
  const next = { ...state, ...patch };
  const langChanged = next.lang !== state.lang;
  state = next;
  localStorage.setItem(KEY, JSON.stringify(state));
  if (langChanged) applyLanguage();
  applyTheme();
  subscribers.forEach((f) => f());
}

export function resetSettings() {
  state = { ...DEFAULTS, lang: state.lang };
  localStorage.setItem(KEY, JSON.stringify(state));
  applyTheme();
  subscribers.forEach((f) => f());
}

export const useSettings = () => useSyncExternalStore(subscribe, getSettings);

export function initSettings() {
  applyTheme();
  applyLanguage();
}
