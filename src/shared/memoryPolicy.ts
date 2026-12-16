export type MemoryMode = 'saver' | 'balanced' | 'performance';

export type MemoryPolicy = {
  liveTabs: number;
  idleMs: number;
  pdfSleepMs: number;
  awayMs: number;
  pdfPages: number;
};

const MINUTE = 60_000;

export const MEMORY_MODES: MemoryMode[] = ['saver', 'balanced', 'performance'];
export const MEMORY_LIMITS = [0, 1024, 2048, 4096];

export const POLICIES: Record<MemoryMode, MemoryPolicy> = {
  saver: { liveTabs: 2, idleMs: 3 * MINUTE, pdfSleepMs: 20_000, awayMs: 2 * MINUTE, pdfPages: 1 },
  balanced: { liveTabs: 4, idleMs: 15 * MINUTE, pdfSleepMs: 2 * MINUTE, awayMs: 10 * MINUTE, pdfPages: 3 },
  performance: { liveTabs: 8, idleMs: 60 * MINUTE, pdfSleepMs: 10 * MINUTE, awayMs: 0, pdfPages: 0 },
};

export const policyFor = (mode: unknown): MemoryPolicy =>
  POLICIES[MEMORY_MODES.includes(mode as MemoryMode) ? (mode as MemoryMode) : 'balanced'];

export const overLimit = (bytes: number, limitMb: unknown) =>
  typeof limitMb === 'number' && limitMb > 0 && bytes > limitMb * 1024 * 1024;
