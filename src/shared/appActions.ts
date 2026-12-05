export type AppAction =
  | { type: 'open'; path: string; prompt?: string | null }
  | { type: 'closed'; path: string }
  | { type: 'refresh'; path: string }
  | { type: 'skills' }
  | { type: 'plugins' }
  | { type: 'audit'; path: string; kind: string; target: string; title: string }
  | { type: 'settings'; patch: { lang?: 'vi' | 'en' } };

const SIGNAL = 'officellm:app-action';

export const signalApp = (a: AppAction) => window.dispatchEvent(new CustomEvent<AppAction>(SIGNAL, { detail: a }));

export function onAppSignal(cb: (a: AppAction) => void) {
  const h = (e: Event) => cb((e as CustomEvent<AppAction>).detail);
  window.addEventListener(SIGNAL, h);
  return () => window.removeEventListener(SIGNAL, h);
}
