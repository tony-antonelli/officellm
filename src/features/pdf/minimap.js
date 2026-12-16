import { getT } from '../../shared/i18n';

const WIDTH = 60;
const PAD = 6;
const THUMB_W = (WIDTH - PAD * 2) * 2;
const MARK_TTL = 120_000;

export class Minimap {
  constructor(host, container, viewer, bus) {
    this.container = container;
    this.viewer = viewer;
    this.doc = null;
    this.thumbs = new Map();
    this.marks = [];
    this.cursor = null;
    this.raf = 0;
    this.job = 0;
    this.offset = 0;
    this.k = 0;
    host.classList.add('with-map');
    this.root = document.createElement('div');
    this.root.className = 'pdf-map';
    this.root.innerHTML = '<div class="pdf-map-track"><div class="pdf-map-pages"></div><div class="pdf-map-marks"></div><div class="pdf-map-view"></div></div>';
    this.track = this.root.querySelector('.pdf-map-track');
    this.pages = this.root.querySelector('.pdf-map-pages');
    this.layer = this.root.querySelector('.pdf-map-marks');
    this.view = this.root.querySelector('.pdf-map-view');
    this.ruler = document.createElement('div');
    this.ruler.className = 'pdf-map-ruler';
    this.root.append(this.ruler);
    this.ruler.addEventListener('pointerdown', (e) => {
      e.stopPropagation();
      const r = this.ruler.getBoundingClientRect();
      const c = this.container;
      const y = ((e.clientY - r.top) / r.height) * c.scrollHeight;
      c.scrollTo({ top: Math.max(0, y - c.clientHeight / 2), behavior: 'smooth' });
    });
    this.chip = document.createElement('button');
    this.chip.className = 'pdf-ai-chip';
    this.chip.hidden = true;
    this.chip.addEventListener('click', () => this.cursor && this.reveal(this.cursor));
    host.append(this.root, this.chip);
    this.root.hidden = true;
    const draw = () => this.schedule();
    container.addEventListener('scroll', draw, { passive: true });
    bus.on('pagesloaded', draw);
    bus.on('scalechanging', draw);
    bus.on('updateviewarea', draw);
    this.resize = new ResizeObserver(draw);
    this.resize.observe(this.root);
    this.bindDrag();
  }

  destroy() {
    this.resize.disconnect();
    cancelAnimationFrame(this.raf);
    this.setDocument(null);
  }

  setDocument(doc) {
    this.doc = doc;
    this.job++;
    this.root.hidden = !doc;
    this.marks = this.marks.filter((m) => m.at > performance.now() - MARK_TTL);
    if (!doc) {
      this.chip.hidden = true;
      this.thumbs.clear();
      this.pages.replaceChildren();
      return;
    }
    const old = this.thumbs;
    this.thumbs = new Map();
    this.pages.replaceChildren();
    for (let p = 1; p <= doc.numPages; p++) {
      const el = document.createElement('div');
      el.className = 'pdf-map-page';
      const prev = old.get(p);
      if (prev) el.append(prev);
      this.pages.append(el);
    }
    this.schedule();
    void this.paint(doc, this.job);
  }

  async paint(doc, job) {
    for (let p = 1; p <= doc.numPages; p++) {
      if (job !== this.job) return;
      try {
        const page = await doc.getPage(p);
        const vp1 = page.getViewport({ scale: 1 });
        const vp = page.getViewport({ scale: THUMB_W / vp1.width });
        const canvas = document.createElement('canvas');
        canvas.width = Math.ceil(vp.width);
        canvas.height = Math.ceil(vp.height);
        await page.render({ canvasContext: canvas.getContext('2d'), viewport: vp }).promise;
        if (job !== this.job) return;
        this.thumbs.set(p, canvas);
        this.pages.children[p - 1]?.replaceChildren(canvas);
      } catch {  }
      await new Promise((r) => setTimeout(r, 0));
    }
  }

  edited(runs, focus) {
    if (!runs.length) return;
    const at = performance.now();
    this.marks = this.marks.filter((m) => m.at > at - MARK_TTL);
    for (const r of runs) this.marks.push({ p: r.p, y: r.y, h: r.h, at });
    const f = focus || runs[0];
    this.cursor = { p: f.p, y: f.y, h: f.h };
    this.schedule();
  }

  schedule() {
    if (this.raf) return;
    this.raf = requestAnimationFrame(() => { this.raf = 0; this.draw(); });
  }

  geometry() {
    const views = [];
    for (let i = 0; i < (this.doc?.numPages || 0); i++) {
      const pv = this.viewer.getPageView(i);
      if (!pv?.div) return null;
      views.push({ top: pv.div.offsetTop, h: pv.div.offsetHeight, w: pv.div.offsetWidth });
    }
    return views;
  }

  yOf(spot, views) {
    const v = views[spot.p - 1];
    return v ? v.top + spot.y * v.h : null;
  }

  draw() {
    if (!this.doc || this.root.hidden) return;
    const views = this.geometry();
    if (!views || !views.length) return;
    const c = this.container;
    const inner = WIDTH - PAD * 2;
    const widest = Math.max(...views.map((v) => v.w));
    const k = inner / widest;
    const total = c.scrollHeight * k;
    const room = this.root.clientHeight - PAD * 2;
    const span = Math.max(1, c.scrollHeight - c.clientHeight);
    const offset = total > room ? (total - room) * (c.scrollTop / span) : 0;
    this.k = k;
    this.offset = offset;
    this.track.style.transform = `translateY(${-offset}px)`;
    this.track.style.height = `${total}px`;
    views.forEach((v, i) => {
      const el = this.pages.children[i];
      if (!el) return;
      el.style.top = `${v.top * k}px`;
      el.style.height = `${v.h * k}px`;
      el.style.width = `${v.w * k}px`;
      el.style.left = `${(inner - v.w * k) / 2}px`;
    });
    this.view.style.top = `${c.scrollTop * k}px`;
    this.view.style.height = `${Math.max(8, c.clientHeight * k)}px`;
    const now = performance.now();
    this.marks = this.marks.filter((m) => m.at > now - MARK_TTL);
    const bars = this.marks.map((m) => {
      const y = this.yOf(m, views);
      if (y === null) return null;
      const el = document.createElement('span');
      el.className = 'pdf-map-mark';
      el.style.top = `${y * k}px`;
      el.style.height = `${Math.max(2, m.h * views[m.p - 1].h * k)}px`;
      el.style.opacity = String(Math.max(0.35, 1 - (now - m.at) / MARK_TTL));
      return el;
    }).filter(Boolean);
    const y = this.cursor ? this.yOf(this.cursor, views) : null;
    if (y !== null) {
      const caret = document.createElement('span');
      caret.className = 'pdf-map-cursor';
      caret.style.top = `${y * k}px`;
      caret.title = getT().pdf.aiHere(this.cursor.p);
      bars.push(caret);
      const above = y < c.scrollTop + 24;
      const below = y > c.scrollTop + c.clientHeight - 24;
      this.chip.hidden = !(above || below);
      this.chip.textContent = `${above ? '↑' : '↓'} ${getT().pdf.aiHere(this.cursor.p)}`;
    } else {
      this.chip.hidden = true;
    }
    this.layer.replaceChildren(...bars);
    const full = this.ruler.clientHeight / c.scrollHeight;
    const ticks = [];
    const thumb = document.createElement('span');
    thumb.className = 'pdf-ruler-view';
    thumb.style.top = `${c.scrollTop * full}px`;
    thumb.style.height = `${Math.max(4, c.clientHeight * full)}px`;
    ticks.push(thumb);
    for (const m of this.marks) {
      const my = this.yOf(m, views);
      if (my === null) continue;
      const el = document.createElement('span');
      el.className = 'pdf-ruler-mark';
      el.style.top = `${my * full}px`;
      ticks.push(el);
    }
    if (y !== null) {
      const dot = document.createElement('span');
      dot.className = 'pdf-ruler-cursor';
      dot.style.top = `${y * full}px`;
      ticks.push(dot);
    }
    this.ruler.replaceChildren(...ticks);
  }

  reveal(spot) {
    const views = this.geometry();
    const y = views && this.yOf(spot, views);
    if (y === null || y === undefined) return;
    const c = this.container;
    c.scrollTo({ top: Math.max(0, y - c.clientHeight / 3), behavior: 'smooth' });
  }

  bindDrag() {
    const go = (e, smooth) => {
      if (!this.k) return;
      const r = this.root.getBoundingClientRect();
      const y = (e.clientY - r.top - PAD + this.offset) / this.k;
      const c = this.container;
      c.scrollTo({ top: Math.max(0, y - c.clientHeight / 2), behavior: smooth ? 'smooth' : 'auto' });
    };
    this.root.addEventListener('pointerdown', (e) => {
      if (e.button !== 0) return;
      e.preventDefault();
      this.root.setPointerCapture(e.pointerId);
      this.root.classList.add('dragging');
      go(e, true);
      const move = (ev) => go(ev, false);
      const up = () => {
        this.root.classList.remove('dragging');
        this.root.removeEventListener('pointermove', move);
        this.root.removeEventListener('pointerup', up);
        this.root.removeEventListener('pointercancel', up);
      };
      this.root.addEventListener('pointermove', move);
      this.root.addEventListener('pointerup', up);
      this.root.addEventListener('pointercancel', up);
    });
    this.root.addEventListener('wheel', (e) => {
      if (e.ctrlKey || e.metaKey) return;
      this.container.scrollBy({ top: e.deltaY });
    }, { passive: true });
  }
}
