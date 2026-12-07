(() => {
  const $ = (s, r = document) => r.querySelector(s);
  const $$ = (s, r = document) => [...r.querySelectorAll(s)];
  const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v));
  const seg = (v, a, b) => clamp((v - a) / (b - a));
  const lerp = (a, b, t) => a + (b - a) * t;
  const ease = (t) => 1 - Math.pow(1 - t, 3);
  const reduce = matchMedia('(prefers-reduced-motion: reduce)').matches;

  const nav = $('.nav');
  const reveals = $$('.reveal');
  const io = new IntersectionObserver((entries) => {
    for (const e of entries) if (e.isIntersecting) { e.target.classList.add('in'); io.unobserve(e.target); }
  }, { threshold: .15, rootMargin: '0px 0px -40px 0px' });
  reveals.forEach((el) => io.observe(el));
  requestAnimationFrame(() => $$('.hero .reveal').forEach((el) => el.classList.add('in')));


  $$('.magnetic').forEach((b) => {
    b.addEventListener('pointermove', (e) => {
      const r = b.getBoundingClientRect();
      const x = (e.clientX - r.left - r.width / 2) * .25;
      const y = (e.clientY - r.top - r.height / 2) * .35;
      b.style.transform = `translate(${x}px, ${y}px)`;
    });
    b.addEventListener('pointerleave', () => { b.style.transform = ''; });
  });

  $$('.card').forEach((c) => {
    c.addEventListener('pointermove', (e) => {
      const r = c.getBoundingClientRect();
      const px = (e.clientX - r.left) / r.width, py = (e.clientY - r.top) / r.height;
      c.style.setProperty('--mx', `${px * 100}%`);
      c.style.setProperty('--my', `${py * 100}%`);
      if (!reduce) c.style.transform = `perspective(900px) rotateY(${(px - .5) * 3}deg) rotateX(${(.5 - py) * 3}deg) translateY(-3px)`;
    });
    c.addEventListener('pointerleave', () => { c.style.transform = ''; });
  });

  const EN = document.documentElement.lang === 'en';
  const L = (vi, en) => (EN ? en : vi);
  const THEMES = [
    { name: L('Mặc định', 'Default'), bg: '#fbfaf7', ink: '#17171c', muted: '#62626e', accent: '#2f5bea', card: '#ffffff', line: '#e4e2dc', radius: '14px', head: 700, font: '-apple-system, "SF Pro Display", "Segoe UI", sans-serif' },
    { name: L('Ban đêm', 'Midnight'), bg: '#0d1017', ink: '#eef1f7', muted: '#98a0b3', accent: '#4fd1c5', card: '#161b26', line: '#262d3d', radius: '14px', head: 700, font: '-apple-system, "SF Pro Display", "Segoe UI", sans-serif' },
    { name: L('Học thuật', 'Academic'), bg: '#ffffff', ink: '#16213e', muted: '#545d78', accent: '#a4161a', card: '#f5f6fa', line: '#dde1ea', radius: '4px', head: 700, font: '"Iowan Old Style", Charter, Georgia, serif' },
    { name: 'Bauhaus', bg: '#f4efe3', ink: '#111111', muted: '#333333', accent: '#e03c27', card: '#ffffff', line: '#111111', radius: '0px', head: 800, font: '-apple-system, "SF Pro Display", "Segoe UI", sans-serif' },
    { name: 'Tokyo Night', bg: '#1a1b26', ink: '#c0caf5', muted: '#9aa5ce', accent: '#7aa2f7', card: '#24283b', line: '#2f3549', radius: '16px', head: 700, font: '-apple-system, "SF Pro Display", "Segoe UI", sans-serif' },
    { name: L('Hoàng hôn', 'Sunset'), bg: '#fff8f1', ink: '#2b1a12', muted: '#7a5a48', accent: '#ea580c', card: '#ffffff', line: '#f3dcc7', radius: '18px', head: 800, font: '-apple-system, "SF Pro Display", "Segoe UI", sans-serif' },
  ];
  const TEMPLATES = [
    [L('Mặc định', 'Default'), '#fbfaf7', '#17171c', '#2f5bea', '#ffffff', '#e4e2dc'],
    [L('Học thuật', 'Academic'), '#ffffff', '#16213e', '#a4161a', '#f5f6fa', '#dde1ea', 'Georgia, serif'],
    [L('Tối giản', 'Minimal'), '#ffffff', '#111111', '#e5322d', '#ffffff', '#e8e8e8'],
    [L('Doanh nghiệp', 'Corporate'), '#f5f7fb', '#0f2a4a', '#1f6feb', '#ffffff', '#dbe3ef'],
    [L('Tạp chí', 'Magazine'), '#f6f1e7', '#1d1b17', '#b5502b', '#fffaf1', '#e3d8c4', 'Georgia, serif'],
    [L('Ban đêm', 'Midnight'), '#0d1017', '#eef1f7', '#4fd1c5', '#161b26', '#262d3d'],
    [L('Kỹ thuật', 'Technical'), '#0f1729', '#e2e8f0', '#38bdf8', '#16213a', '#22304d', 'Menlo, monospace'],
    ['Pastel', '#fdf7fb', '#3b2b4a', '#a855f7', '#ffffff', '#f0e1f3'],
    [L('Thiên nhiên', 'Nature'), '#f4f1e8', '#1f2a1c', '#3f7a3a', '#fbfaf5', '#dfd9c6'],
    [L('Hoàng hôn', 'Sunset'), '#fff8f1', '#2b1a12', '#ea580c', '#ffffff', '#f3dcc7'],
    [L('Tương phản', 'High contrast'), '#0a0a0a', '#ffffff', '#e5ff3c', '#151515', '#2a2a2a'],
    [L('Đơn sắc', 'Monochrome'), '#f4f4f2', '#141414', '#141414', '#ffffff', '#d9d9d6'],
    ['Nord', '#2e3440', '#eceff4', '#88c0d0', '#3b4252', '#4c566a'],
    ['Tokyo Night', '#1a1b26', '#c0caf5', '#7aa2f7', '#24283b', '#2f3549'],
    ['Dracula', '#282a36', '#f8f8f2', '#bd93f9', '#343746', '#44475a'],
    ['Catppuccin', '#eff1f5', '#4c4f69', '#8839ef', '#ffffff', '#ccd0da'],
    ['Solarized', '#fdf6e3', '#073642', '#268bd2', '#ffffff', '#eee8d5'],
    ['Gruvbox', '#282828', '#ebdbb2', '#fabd2f', '#32302f', '#504945'],
    ['Rosé Pine', '#191724', '#e0def4', '#ebbcba', '#1f1d2e', '#26233a'],
    [L('Lưới Thuỵ Sĩ', 'Swiss grid'), '#ffffff', '#111111', '#e30613', '#ffffff', '#111111'],
    ['Bauhaus', '#f4efe3', '#111111', '#e03c27', '#ffffff', '#111111'],
    [L('Nhật tối giản', 'Japanese minimal'), '#faf8f3', '#1a1a18', '#c0392b', '#ffffff', '#e6e1d6', 'Georgia, serif'],
    [L('Tạp chí đậm', 'Bold editorial'), '#f4ece0', '#141414', '#ea5a1a', '#fbf6ee', '#141414', 'Georgia, serif'],
    [L('Bản tin', 'Newsletter'), '#ffffff', '#0a0a0a', '#e11d2d', '#ffffff', '#0a0a0a'],
    [L('Giữa thế kỷ', 'Mid-century'), '#f3ead8', '#2b2118', '#c8502a', '#faf4e8', '#d9c9a8', 'Georgia, serif'],
    [L('Bản vẽ', 'Blueprint'), '#0b3a6f', '#e6f0ff', '#9fd0ff', '#0f4580', '#3f6fa8', 'Menlo, monospace'],
    [L('Kính mờ', 'Frosted glass'), '#0b1024', '#f1f5ff', '#7dd3fc', '#1a2142', '#2c3566'],
    ['Neo-brutalism', '#fffdf0', '#000000', '#ffd400', '#ffffff', '#000000'],
    ['Memphis', '#fff8ec', '#1a1a1a', '#ff3d8b', '#ffffff', '#1a1a1a'],
    ['Cyberpunk', '#05030d', '#f5f5ff', '#ff2bd6', '#0f0f1a', '#2a1a40', 'Menlo, monospace'],
    ['Vaporwave', '#2a0b4a', '#fff1fb', '#ff71ce', '#3a1460', '#5b2a86'],
    [L('TV cổ', 'Retro TV'), '#f1e4c3', '#2a1a0a', '#c2410c', '#fbf3dd', '#d8c49a', 'Georgia, serif'],
    ['Chrome Y2K', '#e6ebf4', '#1c2333', '#7c5cff', '#f8faff', '#c3cde0'],
    [L('Bắc cực', 'Arctic'), '#f2f6fa', '#0f2537', '#1e6fb0', '#ffffff', '#d6e2ec'],
    ['Catppuccin Mocha', '#1e1e2e', '#cdd6f4', '#cba6f7', '#28283d', '#45475a'],
  ];
  const STAT = ['47%', '34′', '-30%', '3×', '92%', L('1,8s', '1.8s')];
  const tplHtml = ([name, bg, ink, accent, card, line, font], i) =>
    `<div class="tpl" style="--t-bg:${bg};--t-ink:${ink};--t-accent:${accent};--t-card:${card};--t-line:${line};${font ? `--t-font:${font};` : ''}"><small>${L('Kết quả', 'Results')}</small><b>${L('Những con số nổi bật', 'The numbers that matter')}</b><div class="tpl-row"><i>${STAT[i % 6]}</i><i>${STAT[(i + 2) % 6]}</i><i>${STAT[(i + 4) % 6]}</i></div><span class="tpl-name">${name}</span></div>`;
  const half = Math.ceil(TEMPLATES.length / 2);
  const fill = (el, list, off) => { const h = list.map((t, i) => tplHtml(t, i + off)).join(''); el.innerHTML = h + h; };
  fill($('#mqA'), TEMPLATES.slice(0, half), 0);
  fill($('#mqB'), TEMPLATES.slice(half), 3);

  const heroShot = $('#heroShot');
  const chips = $$('.float-chip');

  const demo = $('#demo');
  const stage = $('#stage');
  const wrap = $('.stage-wrap');
  const stepBtns = $$('.steps button');
  const captions = $$('.caption');
  const dprog = $('.demo-progress i');
  const preview = $('.preview');
  const paper = $('.paper');
  const oldPara = $('.para.old');
  const newPara = $('.para.new');
  const sel = $('.sel');
  const hint = $('.hint-cursor');
  const kbdPop = $('.kbd-pop');
  const status = $('.status');
  const stText = $('.st-text');
  const composer = $('.composer');
  const compInput = $('.comp-input');
  const compText = $('.comp-text');
  const send = $('.send');
  const m1 = $('.m1'), m2 = $('.m2'), a1 = $('.a1');
  const t1 = $('.t1'), t2 = $('.t2'), t3 = $('.t3'), t4 = $('.t4'), m3 = $('.m3');
  const m1Text = $('.m1 .typed').dataset.text;
  const m2Text = $('.m2 .typed').dataset.text;
  $('.m1 .typed').textContent = m1Text;
  $('.m2 .typed').textContent = m2Text;
  const slidePrompt = $('.m3 .typed').dataset.text;
  $('.m3 .typed').textContent = slidePrompt;
  const thumbs = $$('.thumb');
  const deck = $('.deck');
  const tcName = $('.tc-name');
  const tcChip = $('.theme-chip');
  const lis = $$('.pr-slide li');
  const people = $$('.people i');
  const pin = $('.comment-pin');
  const remote = $('.remote-cursor');
  const toast = $('.sync-toast');
  const exportBtn = $('.export-btn');
  const obRows = $$('[data-ob-row]');
  const obConnect = $('[data-ob-connect]');
  const obNext = $('.ob-next');

  let applied = -1;
  const setTheme = (i) => {
    if (applied === i) return;
    applied = i;
    const t = THEMES[i];
    const s = deck.style;
    s.setProperty('--d-bg', t.bg); s.setProperty('--d-ink', t.ink); s.setProperty('--d-muted', t.muted);
    s.setProperty('--d-accent', t.accent); s.setProperty('--d-card', t.card); s.setProperty('--d-line', t.line);
    s.setProperty('--d-radius', t.radius); s.setProperty('--d-head', t.head); s.setProperty('--d-font', t.font);
    tcName.textContent = t.name;
    tcChip.style.setProperty('--chip', t.accent);
  };
  setTheme(0);

  const toggle = (el, cls, on) => el.classList.toggle(cls, !!on);
  const grow = (para, t) => $$('.ln', para).forEach((l, i, all) => l.style.setProperty('--grow', ease(seg(t, i / all.length, (i + 1) / all.length))));

  let panMax = 0;
  const fit = () => {
    const r = wrap.getBoundingClientRect();
    const narrow = r.width < 760;
    const s = narrow ? Math.min(r.width / 660, r.height / 720) : Math.min(r.width / 1200, r.height / 720);
    panMax = narrow ? Math.max(0, (1200 - r.width / s) / 2) : 0;
    toggle(stage, 'narrow', narrow);
    stage.style.setProperty('--obpad', `${Math.round(panMax + 28)}px`);
    stage.style.setProperty('--stage', Math.max(.2, s).toFixed(4));
    if (!panMax) stage.style.setProperty('--pan', '0px');
  };
  const focusAt = (s0, s1, s2, s3) => {
    if (s3 > 0) return lerp(-1, 0, seg(s3, 0, .1));
    if (s2 > 0) return s2 < .24 ? lerp(-1, 1, seg(s2, 0, .06)) : lerp(1, -1, seg(s2, .26, .34));
    if (s1 > 0) return s1 < .4 ? -1 : s1 < .8 ? lerp(-1, 1, seg(s1, .4, .46)) : lerp(1, -1, seg(s1, .82, .88));
    return s0 < .5 ? 1 : lerp(1, -1, seg(s0, .5, .62));
  };
  addEventListener('resize', fit);
  fit();

  const render = (R) => {
    const step = Math.min(5, Math.floor(R * 6));
    const ob = seg(R, 0, 1 / 6);
    const P = seg(R, 1 / 6, 1);
    toggle(stage, 'onboarding', R < 1 / 6 * .94);
    obRows.forEach((r, i) => {
      toggle(r, 'show', ob > .04 + i * .05);
      toggle(r, 'found', ob > .36 + i * .06);
    });
    toggle(obConnect, 'press', ob > .7 && ob < .76);
    toggle(obConnect, 'linked', ob > .76);
    toggle(obNext, 'press', ob > .86);
    stepBtns.forEach((b, i) => toggle(b, 'on', i === step));
    captions.forEach((c, i) => toggle(c, 'on', i === step));
    dprog.parentElement.style.setProperty('--dp', R.toFixed(4));
    dprog.style.setProperty('--dp', R.toFixed(4));

    const s0 = seg(P, 0, .2), s1 = seg(P, .2, .4), s2 = seg(P, .4, .6), s3 = seg(P, .6, .8), s4 = seg(P, .8, 1);
    if (panMax) stage.style.setProperty('--pan', `${(R < 1 / 6 ? 0 : s4 > 0 ? -1 : focusAt(s0, s1, s2, s3)) * panMax}px`);

    let typing = '';
    if (s0 < .44) typing = m1Text.slice(0, Math.round(m1Text.length * seg(s0, .02, .38)));
    else if (s1 > .45 && s1 < .72) typing = m2Text.slice(0, Math.round(m2Text.length * seg(s1, .5, .68)));
    else if (s2 > .02 && s2 < .24) typing = slidePrompt.slice(0, Math.round(slidePrompt.length * seg(s2, .04, .2)));
    compText.textContent = typing;
    toggle(compInput, 'has', typing);
    toggle(send, 'press', (s0 > .38 && s0 < .46) || (s1 > .68 && s1 < .74) || (s2 > .2 && s2 < .26));
    toggle(composer, 'quoted', s1 > .44 && s1 < .72);

    toggle(m1, 'show', s0 > .44);
    toggle(t1, 'show', s0 > .5); toggle(t1, 'done', s0 > .6);
    toggle(t2, 'show', s0 > .6); toggle(t2, 'done', s0 > .88);
    toggle(a1, 'show', s0 > .9);
    toggle(m2, 'show', s1 > .72);
    toggle(t3, 'show', s1 > .78); toggle(t3, 'done', s1 > .92);
    toggle(m3, 'show', s2 > .24);
    toggle(t4, 'show', s2 > .28); toggle(t4, 'done', s2 > .42);

    const busy = (s0 > .6 && s0 < .9) || (s1 > .78 && s1 < .92) || (s2 > .26 && s2 < .42);
    toggle(status, 'busy', busy);
    stText.textContent = busy ? L('Đang dựng…', 'Building…') : L('Đã dựng', 'Built');

    toggle(paper, 'h1', s0 > .62);
    toggle(paper, 'h2', s0 > .66);
    const swapped = s1 > .88;
    oldPara.style.opacity = swapped ? 0 : 1;
    newPara.style.opacity = swapped ? 1 : 0;
    grow(oldPara, seg(s0, .66, .8));
    grow(newPara, seg(s1, .88, .98));
    toggle(newPara, 'swap', s2 > 0);
    toggle(paper, 'tb', s0 > .78);
    paper.style.setProperty('--bars', ease(seg(s0, .8, .92)).toFixed(3));

    sel.style.setProperty('--sel', s1 > .88 ? 0 : ease(seg(s1, .1, .34)).toFixed(3));
    const cursorOn = s1 > .02 && s1 < .5;
    hint.style.opacity = cursorOn ? 1 : 0;
    const cx = lerp(560, 92, ease(seg(s1, .02, .1))) + (s1 > .1 ? lerp(0, 470, ease(seg(s1, .1, .34))) : 0);
    const cy = lerp(520, 168, ease(seg(s1, .02, .1))) + (s1 > .1 ? lerp(0, 36, ease(seg(s1, .1, .34))) : 0);
    hint.style.setProperty('--cx', `${cx}px`);
    hint.style.setProperty('--cy', `${cy}px`);
    const kp = s1 > .36 && s1 < .5 ? Math.sin(seg(s1, .36, .5) * Math.PI) : 0;
    kbdPop.style.setProperty('--kp', kp.toFixed(3));

    const slides = s2 > .22 && P < .8;
    toggle(preview, 'slides', slides || (P >= .6 && P < .8));
    thumbs.forEach((th, i) => toggle(th, 'show', s2 > .28 + i * .04));
    thumbs.forEach((th, i) => toggle(th, 'on', i === 2));
    toggle(deck, 'go', s2 > .44);
    const ti = s2 < .52 ? 0 : Math.min(THEMES.length - 1, Math.floor(seg(s2, .52, .98) * THEMES.length));
    setTheme(ti);
    tcChip.style.setProperty('--tc', (s2 > .5 && P < .6 ? 1 : 0));

    toggle(stage, 'presenting', s3 > .06 && P < .8);
    lis.forEach((li, i) => toggle(li, 'show', s3 > .28 + i * .2));
    $('.pr-progress').style.setProperty('--pp', seg(s3, .1, .95).toFixed(3));

    people.forEach((p, i) => { p.style.transform = `scale(${s4 > .12 + i * .07 ? 1 : 0})`; });
    const rc = s4 > .28 ? 1 : 0;
    remote.style.setProperty('--rc', rc);
    const rt = ease(seg(s4, .28, .62));
    remote.style.setProperty('--rx2', `${lerp(560, 300, rt) + Math.sin(rt * 6) * 18}px`);
    remote.style.setProperty('--ry2', `${lerp(470, 250, rt)}px`);
    pin.style.setProperty('--pin', ease(seg(s4, .5, .62)).toFixed(3));
    toast.style.setProperty('--st', ease(seg(s4, .7, .82)).toFixed(3));
    exportBtn.textContent = slides ? L('Trình chiếu', 'Present') : L('Xuất PDF', 'Export PDF');
  };

  stepBtns.forEach((b, i) => b.addEventListener('click', () => {
    const top = demo.offsetTop + (demo.offsetHeight - innerHeight) * ((i + .5) / 6);
    scrollTo({ top, behavior: 'smooth' });
  }));

  let target = 0, cur = 0, last = -1;
  const measure = () => {
    const y = scrollY;
    toggle(nav, 'scrolled', y > 20);
    const r = clamp(y / (innerHeight * .75));
    const e = ease(r);
    chips.forEach((c, i) => {
      c.style.setProperty('--fo', r > .25 + i * .08 ? 1 : 0);
      c.style.setProperty('--fy', `${(1 - e) * (40 + i * 30) - y * .04 * (i + 1)}px`);
    });
    const span = demo.offsetHeight - innerHeight;
    target = clamp((y - demo.offsetTop) / span);
  };

  const tick = () => {
    cur += (target - cur) * (reduce ? 1 : .14);
    if (Math.abs(target - cur) < .0004) cur = target;
    if (Math.abs(cur - last) > .00005) { render(cur); last = cur; }
    requestAnimationFrame(tick);
  };
  addEventListener('scroll', measure, { passive: true });
  addEventListener('resize', measure);
  measure();
  render(0);
  requestAnimationFrame(tick);

  const rot = $$('#rotator span');
  let ri = 0;
  const rbox = $('#rotator');
  const sizeRot = () => { if (rbox && rot[ri]) rbox.style.width = `${Math.ceil(rot[ri].getBoundingClientRect().width) + 8}px`; };
  addEventListener('resize', sizeRot);
  document.fonts?.ready.then(sizeRot);
  sizeRot();
  if (rot.length && !reduce) setInterval(() => {
    const prev = rot[ri];
    ri = (ri + 1) % rot.length;
    prev.classList.toggle('on', false);
    prev.classList.toggle('out', true);
    rot[ri].classList.toggle('out', false);
    rot[ri].classList.toggle('on', true);
    sizeRot();
    setTimeout(() => prev.classList.toggle('out', false), 900);
  }, 2600);


  const fc = $('#finalCard');
  if (fc) fc.addEventListener('pointermove', (e) => {
    const r = fc.getBoundingClientRect();
    fc.style.setProperty('--fx', `${e.clientX - r.left}px`);
    fc.style.setProperty('--fy2', `${e.clientY - r.top}px`);
  });

  const rail = $('#galRail');
  const items = $$('.gal-item', rail);
  const galFx = () => {
    const mid = innerWidth / 2;
    items.forEach((it) => {
      const r = it.getBoundingClientRect();
      const d = clamp(Math.abs(r.left + r.width / 2 - mid) / innerWidth);
      it.style.transform = `scale(${1 - d * .12}) rotateY(${(r.left + r.width / 2 > mid ? -1 : 1) * d * 10}deg)`;
      it.style.opacity = (1 - d * .7).toFixed(3);
    });
  };
  rail.style.perspective = '1400px';
  rail.addEventListener('scroll', galFx, { passive: true });
  addEventListener('resize', galFx);
  galFx();
})();

(() => {
  const MANIFEST = 'https://download.officellm.vn/version.json';
  const en = document.documentElement.lang === 'en';
  const isWin = /Win/i.test(navigator.userAgentData?.platform || navigator.platform || '') || /Windows/i.test(navigator.userAgent);
  const L = (vi, enText) => (en ? enText : vi);
  if (isWin) {
    const store = document.querySelector('[data-store]')?.href;
    if (store) document.querySelectorAll('[data-dl]').forEach((a) => { a.href = store; });
    document.querySelectorAll('.cta [data-store]').forEach((w) => { w.parentElement.prepend(w); });
    document.querySelectorAll('[data-cmd]').forEach((b) => { b.dataset.copy = 'irm https://officellm.vn/install.ps1 | iex'; });
    document.querySelectorAll('[data-cmd-text]').forEach((c) => { c.textContent = 'irm https://officellm.vn/install.ps1 | iex'; });
    document.querySelectorAll('[data-cmd-p]').forEach((c) => { c.textContent = '>'; });
    document.querySelectorAll('[data-cmd-cap]').forEach((c) => { c.textContent = L('hoặc cài bằng PowerShell', 'or install from PowerShell'); });
  }
  document.querySelectorAll('[data-copy]').forEach((b) => {
    b.addEventListener('click', async () => {
      const label = b.querySelector('[data-copy-label]');
      try {
        await navigator.clipboard.writeText(b.dataset.copy);
        if (label) label.textContent = L('Đã chép', 'Copied');
      } catch {
        const range = document.createRange();
        range.selectNodeContents(b.querySelector('code'));
        getSelection().removeAllRanges();
        getSelection().addRange(range);
      }
      setTimeout(() => { if (label) label.textContent = L('Sao chép', 'Copy'); }, 1800);
    });
  });
  fetch(MANIFEST, { cache: 'no-cache' })
    .then((r) => (r.ok ? r.json() : null))
    .then((m) => { if (m?.latest) document.querySelectorAll('[data-ver]').forEach((b) => { b.textContent = `v${m.latest}`; }); })
    .catch(() => {});
})();
