import { useCallback, useEffect, useState } from 'react';
import { track } from '@amplitude/unified';
import { SINGLE_TAB } from '../shared/platform';

export type Tab = { id: string; project: string | null };

const KEY = 'officellm.tabs';

const newTab = (project: string | null = null): Tab => ({ id: crypto.randomUUID(), project });

type State = { tabs: Tab[]; active: string };

const single = (s: State): State => {
  if (!SINGLE_TAB || s.tabs.length <= 1) return s;
  const t = s.tabs.find((x) => x.id === s.active) ?? s.tabs[0];
  return { tabs: [t], active: t.id };
};

function load(): State {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) || 'null');
    if (saved?.tabs?.length) {
      const active = saved.tabs.some((t: Tab) => t.id === saved.active) ? saved.active : saved.tabs[0].id;
      return single({ tabs: saved.tabs, active });
    }
  } catch { }
  const legacy = sessionStorage.getItem('officellm.project');
  const first = newTab(legacy);
  return { tabs: [first], active: first.id };
}

export function useTabs() {
  const [state, setRaw] = useState(load);
  const setState = useCallback((f: (s: State) => State) => setRaw((s) => single(f(s))), []);

  useEffect(() => { localStorage.setItem(KEY, JSON.stringify(state)); }, [state]);

  const select = useCallback((id: string) => setState((s) => (s.tabs.some((t) => t.id === id) ? { ...s, active: id } : s)), []);

  const add = useCallback((project: string | null = null) => setState((s) => {
    const t = newTab(project);
    const at = s.tabs.findIndex((x) => x.id === s.active) + 1;
    return { tabs: [...s.tabs.slice(0, at), t, ...s.tabs.slice(at)], active: t.id };
  }), []);

  const close = useCallback((id: string) => setState((s) => {
    const at = s.tabs.findIndex((t) => t.id === id);
    if (at < 0) return s;
    const rest = s.tabs.filter((t) => t.id !== id);
    if (!rest.length) { const t = newTab(); return { tabs: [t], active: t.id }; }
    const active = s.active === id ? rest[Math.min(at, rest.length - 1)].id : s.active;
    return { tabs: rest, active };
  }), []);

  const openProject = useCallback((from: string, project: string) => {
    track('Project Opened');
    setState((s) => {
      const existing = s.tabs.find((t) => t.project === project);
      if (existing) {
        const source = s.tabs.find((t) => t.id === from);
        const tabs = source && !source.project && s.tabs.length > 1 ? s.tabs.filter((t) => t.id !== from) : s.tabs;
        return { tabs, active: existing.id };
      }
      return { tabs: s.tabs.map((t) => (t.id === from ? { ...t, project } : t)), active: from };
    });
  }, []);

  const goHome = useCallback(() => setState((s) => {
    const home = s.tabs.find((t) => !t.project);
    if (home) return { ...s, active: home.id };
    const t = newTab();
    const at = s.tabs.findIndex((x) => x.id === s.active) + 1;
    return { tabs: [...s.tabs.slice(0, at), t, ...s.tabs.slice(at)], active: t.id };
  }), []);

  const move = useCallback((from: string, to: string) => setState((s) => {
    const a = s.tabs.findIndex((t) => t.id === from);
    const b = s.tabs.findIndex((t) => t.id === to);
    if (a < 0 || b < 0 || a === b) return s;
    const tabs = [...s.tabs];
    const [t] = tabs.splice(a, 1);
    tabs.splice(b, 0, t);
    return { ...s, tabs };
  }), []);

  const step = useCallback((delta: number) => setState((s) => {
    const at = s.tabs.findIndex((t) => t.id === s.active);
    return { ...s, active: s.tabs[(at + delta + s.tabs.length) % s.tabs.length].id };
  }), []);

  const nth = useCallback((n: number) => setState((s) => {
    const t = n >= 9 ? s.tabs[s.tabs.length - 1] : s.tabs[n - 1];
    return t ? { ...s, active: t.id } : s;
  }), []);

  return { tabs: state.tabs, active: state.active, select, add, close, openProject, goHome, move, step, nth };
}
