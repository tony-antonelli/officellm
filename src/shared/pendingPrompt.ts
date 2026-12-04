const queued = new Map<string, string>();

export const queuePrompt = (path: string, text: string) => { if (text.trim()) queued.set(path, text.trim()); };

export function takePrompt(path: string) {
  const text = queued.get(path);
  queued.delete(path);
  return text;
}
