import type { Llm } from './types';

const SHORT: Record<string, string> = { claude: 'Claude', codex: 'Codex', gemini: 'Gemini', copilot: 'Copilot', apikey: 'API key', ollama: 'Ollama', free: 'Free' };

export const llmName = (id: string, llms?: Llm[]) => SHORT[id] || llms?.find((l) => l.id === id)?.name || id;

export const usableLlms = (llms: Llm[]) => llms.filter((l) => l.supported && l.available);
