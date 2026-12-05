(() => {
  const MANIFEST = 'https://download.officellm.vn/version.json';
  const KEYS = { mac: 'macos-aarch64', win: 'windows-x86_64' };
  const NAMES = { mac: 'macOS', win: 'Windows' };
  const params = new URLSearchParams(location.search);
  const lang = params.get('lang') === 'en' ? 'en' : 'vi';
  const detected = /Win/i.test(navigator.userAgentData?.platform || navigator.platform || '') || /Windows/i.test(navigator.userAgent) ? 'win' : 'mac';
  const asked = params.get('os') === 'win' || params.get('os') === 'mac' ? params.get('os') : null;
  let os = asked || detected;
  const files = {};
  const T = (vi, en) => (lang === 'en' ? en : vi);

  document.documentElement.lang = lang;
  document.title = T('Tải OfficeLLM · Hướng dẫn cài đặt', 'Download OfficeLLM · Install guide');
  document.querySelectorAll('[data-home]').forEach((a) => { a.href = lang === 'en' ? '/en' : '/'; });
  document.querySelectorAll('[data-lang]').forEach((a) => {
    const on = a.dataset.lang === lang;
    a.classList.toggle('on', on);
    if (on) a.setAttribute('aria-current', 'true');
    const q = new URLSearchParams({ os, lang: a.dataset.lang });
    a.href = `?${q}`;
  });
  document.querySelectorAll('[data-file]').forEach((a) => { files[a.dataset.file] = { url: a.href, sha256: '' }; });

  const copyLabels = () => document.querySelectorAll('[data-copy-label]').forEach((s) => { if (!s.dataset.done) s.textContent = T('Sao chép', 'Copy'); });
  copyLabels();
  document.querySelectorAll('[data-copy]').forEach((b) => {
    b.addEventListener('click', async () => {
      const label = b.querySelector('[data-copy-label]');
      try {
        await navigator.clipboard.writeText(b.dataset.copy);
        if (label) { label.dataset.done = '1'; label.textContent = T('Đã chép', 'Copied'); }
      } catch {
        const range = document.createRange();
        range.selectNodeContents(b.querySelector('code'));
        getSelection().removeAllRanges();
        getSelection().addRange(range);
      }
      setTimeout(() => { if (label) { delete label.dataset.done; copyLabels(); } }, 1800);
    });
  });

  const render = () => {
    document.querySelectorAll('[data-tab]').forEach((b) => b.setAttribute('aria-selected', String(b.dataset.tab === os)));
    document.querySelectorAll('[data-panel]').forEach((p) => { p.hidden = p.dataset.panel !== os; });
    document.querySelectorAll('[data-fast-hint]').forEach((p) => { p.hidden = p.dataset.fastHint !== os; });
    document.querySelectorAll('[data-cmd-os]').forEach((b) => { b.hidden = b.dataset.cmdOs !== os; });
    document.querySelectorAll('[data-os-name]').forEach((s) => { s.textContent = NAMES[os]; });
    const f = files[KEYS[os]];
    if (f) document.querySelectorAll('[data-direct]').forEach((a) => { a.href = f.url; });
    document.querySelectorAll('[data-file]').forEach((a) => { if (files[a.dataset.file]) a.href = files[a.dataset.file].url; });
    document.querySelectorAll('[data-sha]').forEach((c) => { c.textContent = f?.sha256 || '—'; });
  };

  document.querySelectorAll('[data-tab]').forEach((b) => b.addEventListener('click', () => { os = b.dataset.tab; render(); }));
  render();

  const start = () => {
    if (!asked) return;
    const f = files[KEYS[asked]];
    if (!f?.url) return;
    const once = `officellm-dl:${f.url}`;
    if (sessionStorage.getItem(once)) return;
    sessionStorage.setItem(once, '1');
    const a = document.createElement('a');
    a.href = f.url;
    a.rel = 'noopener';
    document.body.appendChild(a);
    a.click();
    a.remove();
  };

  fetch(MANIFEST, { cache: 'no-cache' })
    .then((r) => (r.ok ? r.json() : null))
    .then((m) => {
      if (m && Array.isArray(m.versions)) {
        const at = Math.max(0, m.versions.findIndex((v) => v.version === m.latest));
        for (const key of Object.values(KEYS)) {
          const hit = m.versions.slice(at).find((v) => v.files?.[key]?.url);
          if (hit) files[key] = { url: hit.files[key].url, sha256: hit.files[key].sha256 || '', version: hit.version };
        }
        const v = files[KEYS[os]]?.version || m.latest;
        if (v) document.querySelectorAll('[data-ver]').forEach((b) => { b.textContent = `v${v}`; });
        render();
      }
    })
    .catch(() => {})
    .finally(start);
})();
