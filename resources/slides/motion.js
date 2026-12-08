(function (g) {
  var W = 1920;
  var H = 1080;
  var DECEL = 'cubic-bezier(0.3333, 0.6667, 0.6667, 1)';
  var DURATION = { appear: 0, fade: 500, 'float-in': 1000, 'fly-in': 500, zoom: 500, wipe: 500, none: 0 };
  var ALIAS = {
    rise: ['float-in', 'bottom'],
    'slide-left': ['fly-in', 'right'],
    'slide-right': ['fly-in', 'left'],
    draw: ['wipe', 'left'],
    pop: ['zoom', '']
  };
  var SIDES = { bottom: 1, top: 1, left: 1, right: 1 };
  var WIPE = {
    left: 'inset(0 100% 0 0)',
    right: 'inset(0 0 0 100%)',
    top: 'inset(0 0 100% 0)',
    bottom: 'inset(100% 0 0 0)'
  };

  function num(v) {
    var n = parseFloat(v);
    return isFinite(n) ? n : null;
  }

  function parse(el) {
    var raw = el.getAttribute('data-anim');
    if (raw === null && !el.hasAttribute('data-step')) return null;
    var name = (raw || 'fade').trim().toLowerCase();
    var effect = name;
    var from = '';
    if (ALIAS[name]) { effect = ALIAS[name][0]; from = ALIAS[name][1]; }
    if (!(effect in DURATION)) effect = 'fade';
    var side = (el.getAttribute('data-from') || '').trim().toLowerCase();
    if (SIDES[side]) from = side;
    if (effect === 'float-in') from = from === 'top' ? 'top' : 'bottom';
    else if (effect === 'fly-in') from = from || 'bottom';
    else if (effect === 'wipe') from = from || 'left';
    else from = '';
    var dur = num(el.getAttribute('data-duration'));
    var delay = num(el.getAttribute('data-delay'));
    return {
      effect: effect,
      from: from,
      dur: dur !== null && dur >= 0 ? dur : DURATION[effect],
      delay: delay !== null && delay > 0 ? delay : 0
    };
  }

  function tracks(a, box) {
    var t = [];
    if (!a || a.effect === 'none') return t;
    t.push({ prop: 'visible' });
    if (a.effect === 'appear') return t;
    if (a.effect === 'wipe') { t.push({ prop: 'wipe', from: a.from, ease: 'lin' }); return t; }
    if (a.effect !== 'fly-in') t.push({ prop: 'opacity', from: 0, to: 1, ease: 'lin' });
    if (a.effect === 'float-in') t.push({ prop: 'y', from: (a.from === 'top' ? -0.1 : 0.1) * H, to: 0, ease: 'decel' });
    if (a.effect === 'zoom') t.push({ prop: 'scale', from: 0, to: 1, ease: 'lin' });
    if (a.effect === 'fly-in') {
      if (a.from === 'bottom') t.push({ prop: 'y', from: H - box.y, to: 0, ease: 'decel' });
      else if (a.from === 'top') t.push({ prop: 'y', from: -(box.y + box.h), to: 0, ease: 'decel' });
      else if (a.from === 'left') t.push({ prop: 'x', from: -(box.x + box.w), to: 0, ease: 'decel' });
      else t.push({ prop: 'x', from: W - box.x, to: 0, ease: 'decel' });
    }
    return t;
  }

  function steps(root) {
    return Array.prototype.slice.call(root.querySelectorAll('[data-step]'))
      .filter(function (el) { return !el.closest('.notes'); })
      .map(function (el, i) { return { el: el, i: i, n: num(el.getAttribute('data-step')) || 0 }; })
      .sort(function (a, b) { return a.n - b.n || a.i - b.i; })
      .map(function (x) { return x.el; });
  }

  function plan(root) {
    var list = steps(root);
    var groups = list.map(function (el) { return [el]; });
    var auto = [];
    Array.prototype.forEach.call(root.querySelectorAll('[data-anim]'), function (el) {
      if (el.hasAttribute('data-step') || el.closest('.notes')) return;
      var owner = -1;
      for (var i = 0; i < list.length; i++) if (list[i].contains(el) && (owner < 0 || list[owner].contains(list[i]))) owner = i;
      if (owner >= 0) groups[owner].push(el);
      else auto.push(el);
    });
    return { auto: auto, steps: groups };
  }

  function boxOf(el, root) {
    var r = el.getBoundingClientRect();
    var s = root.getBoundingClientRect();
    var k = s.width / W || 1;
    return { x: (r.left - s.left) / k, y: (r.top - s.top) / k, w: r.width / k, h: r.height / k };
  }

  function baseTranslate(cs) {
    var v = cs.translate;
    if (!v || v === 'none') return [0, 0];
    var p = v.split(/\s+/).map(function (x) { return parseFloat(x) || 0; });
    return [p[0] || 0, p[1] || 0];
  }

  function play(el, root) {
    var a = parse(el);
    if (!a) return [];
    var win = el.ownerDocument.defaultView;
    var cs = win.getComputedStyle(el);
    var t = tracks(a, boxOf(el, root));
    var out = [];
    var timing = function (ease) { return { duration: Math.max(a.dur, 1), delay: a.delay, fill: 'backwards', easing: ease === 'decel' ? DECEL : 'linear' }; };
    var base = baseTranslate(cs);
    t.forEach(function (k) {
      if (k.prop === 'visible') {
        if (a.delay > 0) out.push(el.animate([{ visibility: 'hidden' }, { visibility: 'hidden' }], { duration: a.delay }));
      } else if (k.prop === 'opacity') {
        out.push(el.animate([{ opacity: 0 }, { opacity: cs.opacity }], timing(k.ease)));
      } else if (k.prop === 'x' || k.prop === 'y') {
        var dx = k.prop === 'x' ? k.from : 0;
        var dy = k.prop === 'y' ? k.from : 0;
        out.push(el.animate([
          { translate: (base[0] + dx) + 'px ' + (base[1] + dy) + 'px' },
          { translate: base[0] + 'px ' + base[1] + 'px' }
        ], timing(k.ease)));
      } else if (k.prop === 'scale') {
        var s = cs.scale && cs.scale !== 'none' ? cs.scale : '1';
        out.push(el.animate([{ scale: String(k.from) }, { scale: s }], timing(k.ease)));
      } else if (k.prop === 'wipe') {
        out.push(el.animate([{ clipPath: WIPE[k.from] || WIPE.left }, { clipPath: 'inset(0 0 0 0)' }], timing(k.ease)));
      }
    });
    return out;
  }

  function stage(root) {
    var p = plan(root);
    var running = [];
    var at = 0;
    function stop() { running.forEach(function (x) { x.cancel(); }); running = []; }
    function run(list) { list.forEach(function (el) { running = running.concat(play(el, root)); }); }
    function hideFrom(i) {
      p.steps.forEach(function (g, j) { g[0].classList.toggle('ol-wait', j >= i); });
    }
    return {
      count: p.steps.length,
      at: function () { return at; },
      still: function () { stop(); hideFrom(p.steps.length); p.steps.forEach(function (g) { g[0].classList.remove('ol-wait'); }); at = p.steps.length; },
      playAll: function () { stop(); hideFrom(p.steps.length); p.steps.forEach(function (g) { g[0].classList.remove('ol-wait'); }); at = p.steps.length; run(p.auto); p.steps.forEach(run); },
      open: function (fromEnd) {
        stop();
        at = fromEnd ? p.steps.length : 0;
        hideFrom(at);
        if (!fromEnd) run(p.auto);
      },
      next: function () {
        if (at >= p.steps.length) return false;
        var g = p.steps[at];
        g[0].classList.remove('ol-wait');
        run(g);
        at += 1;
        return true;
      },
      prev: function () {
        if (at <= 0) return false;
        at -= 1;
        stop();
        hideFrom(at);
        return true;
      }
    };
  }

  g.OLMotion = { W: W, H: H, DECEL: DECEL, parse: parse, tracks: tracks, plan: plan, boxOf: boxOf, play: play, stage: stage };
})(typeof window !== 'undefined' ? window : this);
