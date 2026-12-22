import { rememberOrigin } from './assets';

export type SlideMedia = {
  sync: () => void;
  hold: (on: boolean) => void;
  toggle: (el?: HTMLMediaElement) => boolean;
  at: (x: number, y: number) => HTMLMediaElement | null;
  stop: () => void;
};

const MEDIA = 'video,audio';
// WebKitGTK cannot stream media from a custom scheme such as asset://, only from blob: or http:.
const NEEDS_BLOB = typeof navigator !== 'undefined' && /linux/i.test(navigator.userAgent) && !/android/i.test(navigator.userAgent);

const blobs = new Map<string, { link: string; url: Promise<string> }>();
const loading = new WeakMap<Element, Promise<void>>();

function blobOf(link: string) {
  const file = link.replace(/[?#].*$/, '');
  const hit = blobs.get(file);
  if (hit?.link === link) return hit.url;
  void hit?.url.then((old) => { if (old.startsWith('blob:')) URL.revokeObjectURL(old); });
  const url = fetch(link).then(async (r) => {
    if (!r.ok) throw new Error(String(r.status));
    const made = URL.createObjectURL(await r.blob());
    rememberOrigin(made, link);
    return made;
  }).catch(() => { blobs.delete(file); return link; });
  blobs.set(file, { link, url });
  return url;
}

function ready(el: HTMLMediaElement): Promise<void> {
  if (!NEEDS_BLOB) return Promise.resolve();
  const hit = loading.get(el);
  if (hit) return hit;
  const parts = [el, ...el.querySelectorAll('source')].filter((x) => x.getAttribute('src')?.startsWith('asset:'));
  const job = Promise.all(parts.map(async (x) => x.setAttribute('src', await blobOf(x.getAttribute('src')!))))
    .then(() => { if (parts.length) el.load(); });
  loading.set(el, job);
  return job;
}

const mediaOf = (doc: Document) => [...doc.querySelectorAll<HTMLMediaElement>(MEDIA)].filter((el) => !el.closest('.notes'));

export const loadMedia = (doc: Document) => mediaOf(doc).forEach((el) => void ready(el));

// Slides run in a sandboxed frame without scripts, where browsers ignore the autoplay attribute, so the presenter starts playback itself.
export function slideMedia(doc: Document, onFail: () => void): SlideMedia {
  const all = mediaOf(doc);
  const started = new Set<HTMLMediaElement>();
  const wanted = new Set<HTMLMediaElement>();
  let held = false;

  const play = async (el: HTMLMediaElement) => {
    wanted.add(el);
    await ready(el);
    if (held || !wanted.has(el)) return;
    try { await el.play(); } catch (e) {
      if ((e as DOMException).name === 'NotSupportedError' && wanted.has(el)) onFail();
    }
  };
  const pause = (el: HTMLMediaElement) => { wanted.delete(el); el.pause(); };

  return {
    sync: () => all.forEach((el) => {
      if (el.closest('.ol-wait')) {
        pause(el);
        if (started.delete(el) && el.readyState > 0) el.currentTime = 0;
      } else if (!started.has(el)) {
        started.add(el);
        void play(el);
      }
    }),
    hold: (on) => {
      if (on === held) return;
      held = on;
      wanted.forEach((el) => { if (on) el.pause(); else if (!el.ended) void play(el); });
    },
    toggle: (el = all.find((x) => started.has(x) && !x.ended) ?? all.find((x) => started.has(x))) => {
      if (!el) return false;
      if (wanted.has(el) && !el.ended) pause(el);
      else void play(el);
      return true;
    },
    at: (x, y) => doc.elementFromPoint(x, y)?.closest<HTMLMediaElement>('video') ?? null,
    stop: () => all.forEach(pause),
  };
}
