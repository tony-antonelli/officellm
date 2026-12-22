import { emitTo, listen } from '@tauri-apps/api/event';
import type { DeckData } from './deck';
import type { MediaCmd, MediaState } from './media';

export const AUDIENCE = 'audience';

export type AudienceDeck = { data: DeckData; dir: string };
export type AudienceView = { at: number; step: number; black: boolean };
export type AudienceMedia = { at: number; list: MediaState[] };

type ToAudience = { deck: AudienceDeck; view: AudienceView; media: { at: number; i: number; cmd: MediaCmd }; toggle: null };
type ToMain = { ready: null; key: string; step: 1 | -1; media: AudienceMedia; fail: null };

export const tellAudience = <K extends keyof ToAudience>(k: K, v: ToAudience[K]) => void emitTo(AUDIENCE, `present-${k}`, v).catch(() => {});
export const tellMain = <K extends keyof ToMain>(k: K, v: ToMain[K]) => void emitTo('main', `audience-${k}`, v).catch(() => {});
export const fromMain = <K extends keyof ToAudience>(k: K, fn: (v: ToAudience[K]) => void) => listen<ToAudience[K]>(`present-${k}`, (e) => fn(e.payload));
export const fromAudience = <K extends keyof ToMain | 'closed'>(k: K, fn: (v: K extends keyof ToMain ? ToMain[K] : null) => void) =>
  listen<K extends keyof ToMain ? ToMain[K] : null>(`audience-${k}`, (e) => fn(e.payload));
