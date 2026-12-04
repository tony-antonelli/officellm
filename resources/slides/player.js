(function () {
  var frames = Array.prototype.slice.call(document.querySelectorAll('.ol-frame'));
  var at = 0;
  var step = 0;
  function steps(f) {
    var list = Array.prototype.slice.call(f.querySelectorAll('[data-step]'));
    return list
      .map(function (el, i) { return { el: el, i: i, n: parseFloat(el.getAttribute('data-step')) || 0 }; })
      .sort(function (a, b) { return a.n - b.n || a.i - b.i; })
      .map(function (x) { return x.el; });
  }
  function prepare(f) {
    Array.prototype.forEach.call(f.querySelectorAll('[data-delay],[data-duration]'), function (el) {
      var d = el.getAttribute('data-delay');
      var u = el.getAttribute('data-duration');
      if (d) el.style.setProperty('--ol-delay', parseFloat(d) + 'ms');
      if (u) el.style.setProperty('--ol-dur', parseFloat(u) + 'ms');
    });
  }
  function fit() {
    var s = Math.min(window.innerWidth / 1920, window.innerHeight / 1080);
    frames.forEach(function (f) { f.style.transform = 'translate(-50%,-50%) scale(' + s + ')'; });
  }
  function show(i, fromEnd) {
    if (i < 0 || i >= frames.length) return;
    frames.forEach(function (f, j) {
      f.classList.toggle('ol-current', j === i);
      f.classList.remove('ol-play');
    });
    var f = frames[i];
    void f.offsetWidth;
    f.classList.add('ol-play', 'ol-stepping');
    var list = steps(f);
    step = fromEnd ? list.length : 0;
    list.forEach(function (el, k) { el.classList.toggle('ol-shown', k < step); });
    at = i;
    if (location.hash !== '#' + (i + 1)) history.replaceState(null, '', '#' + (i + 1));
  }
  function next() {
    var list = steps(frames[at]);
    if (step < list.length) { list[step].classList.add('ol-shown'); step++; return; }
    show(at + 1, false);
  }
  function prev() {
    var list = steps(frames[at]);
    if (step > 0) { step--; list[step].classList.remove('ol-shown'); return; }
    show(at - 1, true);
  }
  frames.forEach(prepare);
  window.addEventListener('resize', fit);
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
