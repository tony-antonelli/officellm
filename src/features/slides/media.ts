import { rememberOrigin } from './assets';

export type MediaState = { t: number; d: number; paused: boolean; ended: boolean; muted: boolean; volume: number };
export type MediaCmd = { toggle: true } | { seek: number } | { volume: number } | { muted: boolean };
export type Rect = { x: number; y: number; w: number; h: number };

export type SlideMedia = {
  count: number;
  list: () => MediaState[];
  send: (i: number, cmd: MediaCmd) => void;
  box: (i: number) => Rect | null;
  mirror: (list: MediaState[]) => void;
  sync: () => void;
  hold: (on: boolean) => void;
  toggle: (el?: HTMLMediaElement) => boolean;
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

type Swap = { spot: HTMLElement; player: HTMLVideoElement; stop: () => void };
const swaps = new WeakMap<Document, Map<HTMLVideoElement, Swap>>();
const players = new WeakMap<Element, HTMLVideoElement>();
const SPOT = 'data-ol-video';

type Item = { el: Element; player: HTMLMediaElement };

const mediaOf = (doc: Document): Item[] => [...doc.querySelectorAll(`${MEDIA},[${SPOT}]`)]
  .filter((el) => !el.closest('.notes') && !el.parentElement?.closest(`[${SPOT}]`))
  .map((el) => ({ el, player: players.get(el) ?? (el as HTMLMediaElement) }));

export const loadMedia = (doc: Document) => mediaOf(doc).forEach((x) => void ready(x.player));

// Rules written for the video tag itself (video { width: 100% }) would not reach the stand-in, so they move to its style attribute.
function ownRules(el: Element, other: Element) {
  let css = '';
  const visit = (rules: CSSRuleList) => {
    for (const rule of rules) {
      if ('selectorText' in rule) {
        const r = rule as CSSStyleRule;
        try { if (el.matches(r.selectorText) && !other.matches(r.selectorText)) css += `${r.style.cssText};`; } catch { /* selector this engine cannot match */ }
      } else if ('cssRules' in rule && !('name' in rule)) visit((rule as CSSGroupingRule).cssRules);
    }
  };
  for (const sheet of el.ownerDocument.styleSheets) visit(sheet.cssRules);
  return css;
}

// The player is this many times taller than the picture and shows it in the second band, so that WebKit's own
// buttons (along the top, in the centre and along the bottom) fall outside the clipped stand-in.
const BANDS = 5;

function pictureIn(w: number, h: number, vw: number, vh: number, fit: string) {
  const k = fit === 'cover' ? Math.max(w / vw, h / vh) : fit === 'none' ? 1 : Math.min(w / vw, h / vh);
  return { w: vw * k, h: vh * k };
}

// Slides often carry `muted` only because browsers demand it for autoplay. The presenter does not need it, so videos keep their sound.
const silent = (el: Element) => el.hasAttribute('data-muted');

function makeSwap(el: HTMLVideoElement): Swap {
  const doc = el.ownerDocument;
  const spot = doc.createElement('div');
  for (const { name, value } of el.attributes) {
    if (['class', 'id', 'style'].includes(name) || name.startsWith('data-')) spot.setAttribute(name, value);
  }
  const attrSize = ['width', 'height'].map((k) => {
    const v = el.getAttribute(k) ?? '';
    return /^\d+%?$/.test(v) ? `${k}:${v}${v.endsWith('%') ? '' : 'px'};` : '';
  }).join('');
  const css = `${attrSize}${ownRules(el, spot)}${el.getAttribute('style') ?? ''}`;
  const fit = doc.defaultView?.getComputedStyle(el).objectFit ?? 'contain';
  const flows = doc.defaultView?.getComputedStyle(el).position === 'static';

  const player = el.cloneNode(true) as HTMLVideoElement;
  for (const { name } of [...player.attributes]) if (!['src', 'loop'].includes(name)) player.removeAttribute(name);
  player.muted = silent(el);
  player.playsInline = true;
  player.preload = 'auto';

  spot.setAttribute(SPOT, '');
  spot.append(player);
  players.set(spot, player);

  const place = () => {
    const vw = player.videoWidth || 16;
    const vh = player.videoHeight || 9;
    const natural = /(^|[;\s])(width|height|inset|right)\s*:/i.test(css) ? '' : `width:${vw}px;`;
    const next = `display:inline-block;box-sizing:border-box;aspect-ratio:${vw}/${vh};${natural}${css};overflow:hidden;${flows ? 'position:relative;' : ''}`;
    if (spot.dataset.olCss !== next) { spot.dataset.olCss = next; spot.setAttribute('style', next); }
    const w = spot.clientWidth;
    const h = spot.clientHeight;
    if (!w || !h) return;
    const p = pictureIn(w, h, vw, vh, fit);
    player.style.cssText = `all:initial;display:block;position:absolute;pointer-events:none;max-width:none;max-height:none;`
      + `width:${p.w}px;height:${p.h * BANDS}px;left:${(w - p.w) / 2}px;top:${(h - p.h) / 2 - p.h}px;`
      + `object-fit:contain;object-position:50% ${100 / (BANDS - 1)}%;`
      + (fit === 'fill' ? `transform-origin:50% ${150 / BANDS}%;transform:scale(${w / p.w},${h / p.h})` : '');
  };
  place();
  const watch = new ResizeObserver(place);
  watch.observe(spot);
  player.addEventListener('loadedmetadata', place);

  return {
    spot, player,
    stop: () => {
      watch.disconnect();
      player.pause();
      player.removeAttribute('src');
      player.replaceChildren();
      player.load();
    },
  };
}

// WebKit always draws its own controls on a video in a frame without scripts, and that frame never receives the mouse.
// A stand-in takes the place of each video, keeping its box, order and effects, and VideoLayer draws controls that work.
export function coverVideos(doc: Document) {
  const map = swaps.get(doc) ?? new Map<HTMLVideoElement, Swap>();
  swaps.set(doc, map);
  doc.querySelectorAll<HTMLVideoElement>('video').forEach((el) => {
    if (el.closest(`.notes,[${SPOT}]`)) return;
    const made = map.get(el) ?? makeSwap(el);
    map.set(el, made);
    el.replaceWith(made.spot);
  });
}

export const originalOf = (doc: Document, el: Element): Element => {
  for (const [video, x] of swaps.get(doc) ?? []) if (x.spot === el || x.player === el) return video;
  return el;
};

export function restoreVideos(doc: Document) {
  swaps.get(doc)?.forEach((x, el) => { x.player.pause(); if (x.spot.isConnected) x.spot.replaceWith(el); });
}

export function releaseVideos(doc: Document) {
  swaps.get(doc)?.forEach((x) => x.stop());
  swaps.delete(doc);
}

// Slides run in a sandboxed frame without scripts, where browsers ignore the autoplay attribute, so the presenter starts playback itself.
export function slideMedia(doc: Document, onFail: () => void): SlideMedia {
  const items = mediaOf(doc);
  const all = items.map((x) => x.player);
  items.forEach(({ el, player }) => { if (el === player && el.tagName === 'AUDIO') player.muted = silent(el); });
  const started = new Set<HTMLMediaElement>();
  const wanted = new Set<HTMLMediaElement>();
  let held = false;

  const play = async (el: HTMLMediaElement) => {
    wanted.add(el);
    await ready(el);
    if (held || !wanted.has(el)) return;
    try { await el.play(); } catch (e) {
      if (!wanted.has(el)) return;
      if ((e as DOMException).name === 'NotSupportedError') onFail();
    }
  };
  const pause = (el: HTMLMediaElement) => { wanted.delete(el); el.pause(); };

  const toggle = (el: HTMLMediaElement) => {
    started.add(el);
    if ((wanted.has(el) || !el.paused) && !el.ended) pause(el);
    else void play(el);
  };

  return {
    count: all.length,
    list: () => all.map((el) => ({
      t: el.currentTime, d: Number.isFinite(el.duration) ? el.duration : 0, paused: el.paused, ended: el.ended, muted: el.muted, volume: el.volume,
    })),
    send: (i, cmd) => {
      const el = all[i];
      if (!el) return;
      if ('toggle' in cmd) toggle(el);
      else if ('seek' in cmd) el.currentTime = cmd.seek;
      else if ('volume' in cmd) { el.volume = Math.max(0, Math.min(1, cmd.volume)); el.muted = cmd.volume <= 0; }
      else { el.muted = cmd.muted; if (!cmd.muted && el.volume === 0) el.volume = 1; }
    },
    box: (i) => {
      const el = items[i]?.el;
      if (!el || el.closest('.ol-wait')) return null;
      const r = el.getBoundingClientRect();
      return r.width && r.height ? { x: r.left, y: r.top, w: r.width, h: r.height } : null;
    },
    // Follows the audience window silently, so the presenter sees what the audience sees.
    mirror: (list) => list.forEach((s, i) => {
      const el = all[i];
      if (!el) return;
      el.muted = true;
      if (Math.abs(el.currentTime - s.t) > 0.5 && el.readyState > 0) el.currentTime = s.t;
      if (s.paused && !el.paused) pause(el);
      else if (!s.paused && el.paused && !wanted.has(el)) void play(el);
    }),
    sync: () => items.forEach(({ el: spot, player: el }) => {
      if (spot.closest('.ol-wait')) {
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
      toggle(el);
      return true;
    },
    stop: () => all.forEach(pause),
  };
}
