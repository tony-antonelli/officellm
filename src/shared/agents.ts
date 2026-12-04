import { useSyncExternalStore } from 'react';
import { agentsApi } from './api/client';
import type { Agent, AgentDraft } from './types';
import type { Dict } from './i18n';

export const WRITER = 'writer';

type AgentsStore = { loaded: boolean; list: Agent[] };

let state: AgentsStore = { loaded: false, list: [] };
const subscribers = new Set<() => void>();

const set = (patch: Partial<AgentsStore>) => {
  state = { ...state, ...patch };
  subscribers.forEach((f) => f());
};

const subscribe = (f: () => void) => {
  subscribers.add(f);
  return () => { subscribers.delete(f); };
};

export const useAgents = () => useSyncExternalStore(subscribe, () => state);

export async function loadAgents() {
  try {
    set({ list: await agentsApi.list(), loaded: true });
  } catch {
    set({ loaded: true });
  }
}

export async function saveAgent(draft: AgentDraft) {
  const a = await agentsApi.save(draft);
  await loadAgents();
  return a;
}

export async function deleteAgent(id: string) {
  await agentsApi.remove(id);
  await loadAgents();
}

export const isDefaultWriter = (a: Agent) => a.builtin && a.id === WRITER && !a.updated;

export const agentName = (a: Agent | undefined, t: Dict) =>
  !a || isDefaultWriter(a) ? t.agents.writerName : a.name;

export const agentDescription = (a: Agent, t: Dict) =>
  isDefaultWriter(a) ? t.agents.writerDesc : a.description;

export async function resetAgent(id: string) {
  await agentsApi.reset(id);
  await loadAgents();
}

export const findAgent = (list: Agent[], id: string | null | undefined) =>
  list.find((a) => a.id === (id || WRITER)) ?? list.find((a) => a.id === WRITER);
