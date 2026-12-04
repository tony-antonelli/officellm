const FADE_MS = 180;

export function hideSplash() {
  const el = document.getElementById('splash');
  if (!el || el.dataset.out) return;
  el.dataset.out = '1';
  requestAnimationFrame(() => requestAnimationFrame(() => {
    el.classList.add('out');
    setTimeout(() => el.remove(), FADE_MS + 40);
  }));
}
