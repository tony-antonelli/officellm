(function () {
  var cfg = window.__reelConfig || { width: 1080, height: 1920, fps: 30 };
  var scenes = [].slice.call(document.querySelectorAll('.reel-scene'));
  var renders = new Map();
  var start = 0;
  scenes.forEach(function (el) {
    var d = Number(el.getAttribute('data-duration')) || 3;
    el.__start = start;
    el.__duration = d;
    start += d;
  });
  var duration = start;
  (window.__reelQueue || []).forEach(function (q) { if (q[0] && typeof q[1] === 'function') renders.set(q[0], q[1]); });
  function settle() {
    return (document.fonts ? document.fonts.ready : Promise.resolve()).then(function () {
      return new Promise(function (r) { requestAnimationFrame(function () { requestAnimationFrame(r); }); });
    });
  }
  function draw(t) {
    t = Math.max(0, Math.min(duration - 1e-6, Number(t) || 0));
    var cur = null;
    scenes.forEach(function (el) {
      var on = t >= el.__start && t < el.__start + el.__duration;
      el.style.display = on ? '' : 'none';
      if (on) cur = el;
    });
    if (!cur) return t;
    var local = t - cur.__start;
    cur.style.setProperty('--t', String(local));
    cur.style.setProperty('--p', String(local / cur.__duration));
    if (cur.getAnimations) {
      cur.getAnimations({ subtree: true }).forEach(function (a) {
        a.pause();
        a.currentTime = local * 1000;
      });
    }
    var fn = renders.get(cur);
    if (fn) {
      try { fn(local, cur, { duration: cur.__duration, progress: local / cur.__duration, time: t }); }
      catch (e) { console.error(e); }
    }
    return t;
  }
  var ready = settle().then(function () { draw(0); });
  window.__reel = {
    width: cfg.width, height: cfg.height, fps: cfg.fps, duration: duration,
    ready: ready,
    seek: function (t) { draw(t); return settle(); },
    draw: draw
  };
  function fit() {
    if (!window.__reelPreview) return;
    var s = Math.min(window.innerWidth / cfg.width, window.innerHeight / cfg.height);
    var stage = document.querySelector('.reel-stage');
    if (stage) stage.style.transform = 'translate(' + (window.innerWidth - cfg.width * s) / 2 + 'px,' + (window.innerHeight - cfg.height * s) / 2 + 'px) scale(' + s + ')';
  }
  window.addEventListener('resize', fit);
  window.addEventListener('message', function (e) {
    var m = e.data || {};
    if (m.reel === 'preview') { window.__reelPreview = true; fit(); }
    if (m.reel === 'seek') draw(m.t);
  });
  ready.then(function () {
    if (window.parent !== window) window.parent.postMessage({ reel: 'info', duration: duration, width: cfg.width, height: cfg.height, fps: cfg.fps, scenes: scenes.map(function (el) { return { start: el.__start, duration: el.__duration, file: el.getAttribute('data-file') }; }) }, '*');
  });
})();
