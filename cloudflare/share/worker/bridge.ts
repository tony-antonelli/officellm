const script = `(function () {
  if (window.parent === window) return;
  var parent = window.parent;
  function tell() {
    var frames = Array.prototype.slice.call(document.querySelectorAll('.ol-frame'));
    var at = frames.findIndex(function (f) { return f.classList.contains('ol-current'); });
    if (at < 0) return;
    var steps = Array.prototype.filter.call(frames[at].querySelectorAll('[data-step]'), function (el) { return !el.closest('.notes'); });
    var left = steps.filter(function (el) { return el.classList.contains('ol-wait'); }).length;
    parent.postMessage({ ol: 'state', at: at, step: steps.length - left, steps: steps.length }, '*');
  }
  window.addEventListener('message', function (e) {
    if (e.source !== parent || !e.data || e.data.ol !== 'go') return;
    document.dispatchEvent(new KeyboardEvent('keydown', { key: e.data.dir < 0 ? 'ArrowLeft' : 'ArrowRight', bubbles: true, cancelable: true }));
  });
  document.addEventListener('keydown', function (e) { if (e.key === 'Escape') parent.postMessage({ ol: 'exit' }, '*'); });
  document.addEventListener('DOMContentLoaded', function () {
    new MutationObserver(tell).observe(document.body, { subtree: true, attributes: true, attributeFilter: ['class'] });
    tell();
  });
})();`;

const HEAD = new TextEncoder().encode(`<!doctype html><script>${script}</script>`);

export function withBridge(res: Response) {
  if (res.status !== 200 || !res.body) return res;
  const headers = new Headers(res.headers);
  headers.delete('content-length');
  headers.delete('etag');
  headers.set('cache-control', 'no-store');
  const { readable, writable } = new TransformStream<Uint8Array, Uint8Array>({ start: (c) => c.enqueue(HEAD) });
  void res.body.pipeTo(writable).catch(() => {});
  return new Response(readable, { status: 200, headers });
}
