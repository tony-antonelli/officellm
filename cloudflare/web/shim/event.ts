type Handler = (e: { event: string; payload: unknown }) => void;
const handlers = new Map<string, Set<Handler>>();

export async function listen<T>(event: string, cb: (e: { event: string; payload: T }) => void) {
  const set = handlers.get(event) ?? new Set<Handler>();
  handlers.set(event, set);
  set.add(cb as Handler);
  return () => { set.delete(cb as Handler); };
}

export async function emit(event: string, payload?: unknown) {
  for (const h of handlers.get(event) ?? []) h({ event, payload });
}

export const once = listen;
