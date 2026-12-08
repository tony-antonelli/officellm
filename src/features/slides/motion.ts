import '../../../resources/slides/motion.js';

export type Box = { x: number; y: number; w: number; h: number };
export type Anim = { effect: 'appear' | 'fade' | 'float-in' | 'fly-in' | 'zoom' | 'wipe' | 'none'; from: '' | 'bottom' | 'top' | 'left' | 'right'; dur: number; delay: number };
export type Track =
  | { prop: 'visible' }
  | { prop: 'opacity' | 'x' | 'y' | 'scale'; from: number; to: number; ease: 'lin' | 'decel' }
  | { prop: 'wipe'; from: 'bottom' | 'top' | 'left' | 'right'; ease: 'lin' | 'decel' };
export type Stage = {
  count: number;
  at: () => number;
  still: () => void;
  playAll: () => void;
  open: (fromEnd?: boolean) => void;
  next: () => boolean;
  prev: () => boolean;
};
type Motion = {
  W: number;
  H: number;
  parse: (el: Element) => Anim | null;
  tracks: (a: Anim, box: Box) => Track[];
  plan: (root: Element) => { auto: HTMLElement[]; steps: HTMLElement[][] };
  boxOf: (el: Element, root: Element) => Box;
  stage: (root: Element) => Stage;
};

export const motion = (window as unknown as { OLMotion: Motion }).OLMotion;
