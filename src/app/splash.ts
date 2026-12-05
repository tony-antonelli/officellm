import { uiApi } from '../shared/api/client';

const FADE_MS = 180;

export function hideSplash() {
  const el = document.getElementById('splash');
  if (!el || el.dataset.out) return;
  void uiApi.ready().catch(() => {});
  el.dataset.out = '1';
  requestAnimationFrame(() => requestAnimationFrame(() => {
    el.classList.add('out');
    setTimeout(() => el.remove(), FADE_MS + 40);
  }));
}
