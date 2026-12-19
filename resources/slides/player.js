(function () {
  var frames = Array.prototype.slice.call(document.querySelectorAll('.ol-frame'));
  var at = 0;
  var ctl = null;
  function fit() {
    var s = Math.min(window.innerWidth / 1920, window.innerHeight / 1080);
    frames.forEach(function (f) { f.style.transform = 'translate(-50%,-50%) scale(' + s + ')'; });
  }
  function show(i, fromEnd) {
    if (i < 0 || i >= frames.length) return;
    frames.forEach(function (f, j) { f.classList.toggle('ol-current', j === i); });
    var root = frames[i].querySelector('.slide') || frames[i];
    ctl = OLMotion.stage(root);
    ctl.open(fromEnd);
    at = i;
    if (location.hash !== '#' + (i + 1)) history.replaceState(null, '', '#' + (i + 1));
  }
  function next() { if (!ctl || !ctl.next()) show(at + 1, false); }
  function prev() { if (!ctl || !ctl.prev()) show(at - 1, true); }
  window.addEventListener('resize', fit);
  if (window.ResizeObserver) new ResizeObserver(fit).observe(document.documentElement);
  document.addEventListener('keydown', function (e) {
    if (['ArrowRight', 'ArrowDown', 'PageDown', ' ', 'Enter'].indexOf(e.key) >= 0) { e.preventDefault(); next(); }
    else if (['ArrowLeft', 'ArrowUp', 'PageUp', 'Backspace'].indexOf(e.key) >= 0) { e.preventDefault(); prev(); }
    else if (e.key === 'Home') show(0, false);
    else if (e.key === 'End') show(frames.length - 1, false);
    else if (e.key === 'f') { if (document.fullscreenElement) document.exitFullscreen(); else document.documentElement.requestFullscreen(); }
  });
  document.addEventListener('click', function (e) { if (e.button === 0) next(); });
  fit();
  show(Math.max(0, Math.min(frames.length - 1, (parseInt(location.hash.slice(1), 10) || 1) - 1)), false);
})();
