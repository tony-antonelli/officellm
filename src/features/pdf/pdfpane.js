import * as pdfjsLib from 'pdfjs-dist';
import workerUrl from 'pdfjs-dist/build/pdf.worker.mjs?url';
import 'pdfjs-dist/web/pdf_viewer.css';
import { extractTokens, insertedIndices, buildRuns, focusRun, hintWords, ChangeFx, snapshotVisible } from './changes.js';
import { filesApi } from '../../shared/api/client';
import { toBase64 } from '../../shared/format';
import { getT } from '../../shared/i18n';
import { locate } from './locate';
import { Minimap } from './minimap.js';
import { farPages } from './pageBudget';
import { memoryPolicy } from '../../shared/memory';

globalThis.pdfjsLib = pdfjsLib;
pdfjsLib.GlobalWorkerOptions.workerSrc = workerUrl;
const squash = (t) => t.normalize('NFC').toLowerCase().replace(/[^\p{L}\p{N}]+/gu, '');
const viewerMod = import('pdfjs-dist/web/pdf_viewer.mjs');

const wait = (ms) => new Promise((r) => setTimeout(r, ms));
const MAX_CANVAS_PIXELS = 2 ** 24;
const RENDERED = 3;

export class PdfPane {
  constructor(host, opts) {
    this.opts = opts;
    this.project = opts.project;
    this.host = host;
    host.innerHTML = `
      <div class="pdf-wrap"><div class="pdf-container"><div class="pdfViewer"></div></div></div>
      <div class="add-selection" hidden><button class="sel-chat"><span></span> <kbd>⌘L</kbd></button><button class="sel-note"></button></div>
      <div class="pdf-empty" hidden></div>`;
    this.wrap = host.querySelector('.pdf-wrap');
    this.container = host.querySelector('.pdf-container');
    this.addSel = host.querySelector('.add-selection');
    this.selChat = host.querySelector('.sel-chat');
    this.selNote = host.querySelector('.sel-note');
    this.margin = document.createElement('div');
    this.margin.className = 'pdf-margin';
    this.container.append(this.margin);
    this.canComment = false;
    this.noteTarget = null;
    this.empty = host.querySelector('.pdf-empty');
    this.doc = null;
    this.life = new AbortController();
    this.version = -1;
    this.asleep = false;
    this.drowsy = false;
    this.wanted = -1;
    this.loading = null;
    this.tokens = null;
    this.pageLabels = null;
    this.outline = [];
    this.regionMode = false;
    this.aiEditPending = false;
    this.lastAiEdit = -Infinity;
    this.aiHints = new Set();
    this.ready = this.init();
  }

  async init() {
    const { EventBus, PDFLinkService, PDFViewer, PDFFindController } = await viewerMod;
    const { signal } = this.life;
    if (signal.aborted) return;
    this.bus = new EventBus();
    this.link = new PDFLinkService({ eventBus: this.bus });
    this.finder = new PDFFindController({ linkService: this.link, eventBus: this.bus });
    this.viewer = new PDFViewer({ container: this.container, viewer: this.container.firstElementChild, eventBus: this.bus, linkService: this.link, findController: this.finder, textLayerMode: 1, maxCanvasPixels: MAX_CANVAS_PIXELS, abortSignal: signal });
    const counted = (e) => this.opts.onFind?.({ current: e.matchesCount?.current ?? 0, total: e.matchesCount?.total ?? 0, state: e.state ?? null });
    this.bus.on('updatefindmatchescount', counted);
    this.bus.on('updatefindcontrolstate', counted);
    this.link.setViewer(this.viewer);
    this.fx = new ChangeFx(this.viewer, this.bus);
    this.map = new Minimap(this.host, this.container, this.viewer, this.bus);
    const key = `officellm.scale.${this.project}`;
    this.bus.on('pagesinit', () => { this.viewer.currentScaleValue = localStorage.getItem(key) || 'page-width'; });
    this.bus.on('scalechanging', (e) => {
      this.opts.onScale?.(Math.round(e.scale * 100));
      localStorage.setItem(key, e.presetValue || String(e.scale));
    });
    this.bus.on('pagechanging', () => this.pageInfo());
    const relayout = () => { clearTimeout(this.layoutTimer); this.layoutTimer = setTimeout(() => this.opts.onLayout?.(), 60); };
    this.bus.on('pagesinit', relayout);
    this.bus.on('scalechanging', relayout);
    this.bus.on('pagesloaded', relayout);
    this.bus.on('updateviewarea', () => this.trim());
    this.bus.on('pagerendered', () => this.trim());
    let shown = this.container.clientWidth > 0;
    const resize = new ResizeObserver(() => {
      const now = this.container.clientWidth > 0;
      if (now && !shown && this.doc) {
        const v = this.viewer.currentScaleValue;
        this.viewer.currentScaleValue = v && Number.isNaN(Number(v)) ? v : 'page-width';
        this.viewer.update();
      }
      shown = now;
      relayout();
    });
    resize.observe(this.container);
    signal.addEventListener('abort', () => resize.disconnect(), { once: true });
    this.bindZoom();
    this.bindSelection();
    this.bindRegion();
    this.container.addEventListener('scroll', () => {
      this.addSel.hidden = true;
      if (this.asleep || !this.doc || !this.settled) return;
      clearTimeout(this.keepTimer);
      this.keepTimer = setTimeout(() => this.keepPlace(), 120);
    }, { passive: true });
    window.addEventListener('pagehide', () => this.keepPlace(), { signal });
  }

  async find(query, { again = false, previous = false } = {}) {
    await this.ready;
    if (!this.doc) return;
    this.bus.dispatch('find', {
      source: this, type: again ? 'again' : '', query, caseSensitive: false, entireWord: false,
      highlightAll: true, findPrevious: previous, matchDiacritics: false,
    });
  }

  async locate(query) {
    await this.ready;
    if (!this.doc || !query) return false;
    const state = await new Promise((done) => {
      const timer = setTimeout(() => { this.bus.off('updatefindcontrolstate', got); done(1); }, 4000);
      const got = (e) => {
        if (e.state === 3 || e.source !== this.finder) return;
        clearTimeout(timer);
        this.bus.off('updatefindcontrolstate', got);
        done(e.state);
      };
      this.bus.on('updatefindcontrolstate', got);
      this.bus.dispatch('find', { source: this, type: '', query, caseSensitive: false, entireWord: false, highlightAll: false, findPrevious: false, matchDiacritics: false });
    });
    if (state !== 0 && state !== 2) return false;
    const spans = await this.selectedSpans();
    for (const span of spans) {
      const pageEl = span.closest('.page');
      if (!pageEl) continue;
      const r = span.getBoundingClientRect();
      const p = pageEl.getBoundingClientRect();
      const mark = document.createElement('div');
      mark.className = 'cite-flash';
      Object.assign(mark.style, { left: `${r.left - p.left - 2}px`, top: `${r.top - p.top - 1}px`, width: `${r.width + 4}px`, height: `${r.height + 2}px` });
      pageEl.append(mark);
      mark.addEventListener('animationend', () => mark.remove());
    }
    this.bus.dispatch('findbarclose', { source: this });
    return true;
  }

  async selectedSpans() {
    for (let i = 0; i < 40; i++) {
      const found = [...this.container.querySelectorAll('.textLayer .highlight.selected')];
      if (found.length) return found;
      await new Promise((r) => setTimeout(r, 50));
    }
    return [];
  }

  async clearFind() {
    await this.ready;
    this.bus.dispatch('findbarclose', { source: this });
  }

  placeKey() { return `officellm.scroll.${this.project}`; }

  keepPlace() {
    if (this.asleep || !this.doc || !this.settled) return;
    const c = this.container;
    const n = this.viewer.pagesCount || 0;
    for (let i = 0; i < n; i++) {
      const div = this.viewer.getPageView(i)?.div;
      if (!div) continue;
      if (div.offsetTop + div.offsetHeight > c.scrollTop) {
        const frac = Math.max(0, Math.min(1, (c.scrollTop - div.offsetTop) / (div.offsetHeight || 1)));
        localStorage.setItem(this.placeKey(), JSON.stringify({ page: i + 1, frac, left: c.scrollLeft }));
        return;
      }
    }
  }

  restorePlace() {
    const c = this.container;
    const raw = localStorage.getItem(this.placeKey());
    if (!raw) return;
    let place;
    try { place = JSON.parse(raw); } catch { return; }
    if (typeof place === 'number') { c.scrollTop = place; return; }
    const div = place && this.viewer.getPageView(Math.min(place.page, this.viewer.pagesCount) - 1)?.div;
    if (!div) return;
    c.scrollTop = div.offsetTop + (place.frac || 0) * div.offsetHeight;
    c.scrollLeft = place.left || 0;
  }

  destroy() {
    this.keepPlace();
    this.life.abort();
    for (const timer of [this.keepTimer, this.layoutTimer, this.glowTimer]) clearTimeout(timer);
    this.map?.destroy();
    const doc = this.doc;
    this.release();
    void doc?.destroy();
    this.host.innerHTML = '';
    this.host.classList.remove('with-map');
  }

  release() {
    this.viewer?.setDocument(null);
    this.link?.setDocument(null, null);
    this.doc = null;
    this.tokens = null;
    this.texts = null;
    this.textsJob = null;
    this.outline = [];
    this.pageLabels = null;
    this.version = -1;
  }

  trim(keep = memoryPolicy().pdfPages) {
    const views = this.viewer?._pages;
    if (!keep || !views?.length || !this.doc) return;
    const shown = [...(this.viewer._getVisiblePages().ids ?? [])];
    const drawn = views.filter((v) => v.renderingState === RENDERED).map((v) => v.id);
    for (const id of farPages(drawn, shown, keep)) views[id - 1].destroy();
  }

  async sleep() {
    await this.ready;
    this.drowsy = true;
    if (this.loading) await this.loading;
    if (!this.drowsy || this.asleep || !this.doc) return;
    this.keepPlace();
    this.asleep = true;
    this.wanted = this.version;
    const doc = this.doc;
    this.map.setDocument(null);
    this.release();
    await doc.destroy();
  }

  async wake() {
    this.drowsy = false;
    if (!this.asleep) return;
    this.asleep = false;
    const v = this.wanted;
    this.wanted = -1;
    if (v > 0) await this.load(v);
  }

  pageLabel(n) { return (this.pageLabels && this.pageLabels[n - 1]) || String(n); }
  pageInfo() {
    if (!this.doc) return;
    const n = this.viewer.currentPageNumber;
    this.opts.onPageNumber?.(n);
    this.opts.onPage?.(getT().pdf.pageOf(this.pageLabel(n), n, this.doc.numPages));
  }
  sectionOf(page) {
    let chapter = null, section = null;
    for (const o of this.outline) {
      if (o.page > page) break;
      if (o.depth === 0) { chapter = o.title; section = null; } else if (o.depth === 1) section = o.title;
    }
    return [chapter, section].filter(Boolean).join(' › ');
  }
  async buildOutline(doc) {
    const out = [];
    const walk = async (items, depth) => {
      for (const it of items || []) {
        try {
          let dest = it.dest;
          if (typeof dest === 'string') dest = await doc.getDestination(dest);
          if (Array.isArray(dest) && dest[0]) {
            const idx = typeof dest[0] === 'number' ? dest[0] : await doc.getPageIndex(dest[0]);
            out.push({ page: idx + 1, title: it.title.trim(), depth });
          }
        } catch {  }
        await walk(it.items, depth + 1);
      }
    };
    await walk(await doc.getOutline(), 0);
    return out;
  }

  showEmpty(text) {
    this.empty.hidden = !text;
    this.empty.textContent = text || '';
  }

  async load(version) {
    await this.ready;
    if (this.asleep) { this.wanted = version; return; }
    if (!version || version === this.version) return;
    if (this.loading) { await this.loading; if (version === this.version) return; }
    this.loading = this._load(version);
    await this.loading;
    this.loading = null;
  }

  async _load(version) {
    const c = this.container;
    const scrollTop = c.scrollTop, scrollLeft = c.scrollLeft;
    const first = !this.doc;
    const oldTokens = this.tokens;
    let data;
    try { data = new Uint8Array(await filesApi.readPdf(this.project)); } catch (e) { this.showEmpty(getT().pdf.empty); return; }
    this.showEmpty('');
    if (this.life.signal.aborted) return;
    const doc = await pdfjsLib.getDocument({ data }).promise;
    if (this.life.signal.aborted) { void doc.destroy(); return; }
    const old = this.doc;
    const snap = first ? null : snapshotVisible(c, this.wrap);
    this.doc = doc;
    this.version = version;
    const tokensP = extractTokens(doc, pdfjsLib.Util).catch(() => null);
    this.pageLabels = await doc.getPageLabels().catch(() => null);
    this.outline = await this.buildOutline(doc).catch(() => []);
    if (this.life.signal.aborted) return;
    const loaded = this.once('pagesloaded');
    if (!first) this.keepPlace();
    this.settled = false;
    this.viewer.setDocument(doc);
    this.link.setDocument(doc, null);
    old?.destroy();
    await loaded;
    if (first) this.restorePlace();
    else { c.scrollTop = scrollTop; c.scrollLeft = scrollLeft; }
    this.settled = true;
    this.map.setDocument(doc);
    this.pageInfo();
    if (first) { this.tokens = await tokensP; return; }
    const rendered = this.once('pagerendered', (e) => e.pageNumber === this.viewer.currentPageNumber);
    const [tokens] = await Promise.race([Promise.all([tokensP, rendered]), wait(1800).then(() => [null])]);
    const fromAi = this.aiEditPending || performance.now() - this.lastAiEdit < 15000;
    this.aiEditPending = false;
    if (tokens && oldTokens && fromAi) {
      const ins = insertedIndices(oldTokens, tokens);
      if (ins && ins.length) {
        const runs = buildRuns(tokens, ins);
        if (runs.length) { this.fx.show(runs); this.map.edited(runs, focusRun(runs, this.aiHints)); }
      }
    }
    if (fromAi) { this.aiHints = new Set(); clearTimeout(this.glowTimer); this.glowTimer = setTimeout(() => { if (!this.aiEditPending) this.setGlow(false); }, 2600); }
    snap?.fade();
    this.tokens = tokens || await tokensP;
  }

  once(name, pred = () => true) {
    return new Promise((resolve) => {
      const h = (e) => { if (pred(e)) { this.bus.off(name, h); resolve(e); } };
      this.bus.on(name, h);
    });
  }

  scrollTo(run) {
    const pv = this.viewer.getPageView(run.p - 1);
    if (!pv) return;
    const c = this.container;
    const y = pv.div.offsetTop + run.y * pv.div.clientHeight;
    if (y > c.scrollTop + 40 && y < c.scrollTop + c.clientHeight - 60) return;
    c.scrollTo({ top: Math.max(0, y - c.clientHeight / 3), behavior: 'smooth' });
  }

  noteAiEdit(text) {
    if (text) for (const w of hintWords(text)) this.aiHints.add(w);
    this.aiEditPending = true;
    this.lastAiEdit = performance.now();
    this.setGlow(true);
  }
  setGlow(on) { clearTimeout(this.glowTimer); this.host.classList.toggle('glow-ai', on); }
  buildFailed() { this.aiEditPending = false; this.setGlow(false); }

  bindZoom() {
    let factor = 1, origin = null, raf = 0;
    const flush = () => {
      raf = 0;
      if (Math.abs(factor - 1) < 0.01) return;
      this.viewer.updateScale({ scaleFactor: factor, origin, drawingDelay: 250 });
      factor = 1;
    };
    this.container.addEventListener('wheel', (e) => {
      if (!e.ctrlKey && !e.metaKey) return;
      e.preventDefault();
      const dy = e.deltaMode === 1 ? e.deltaY * 16 : e.deltaY;
      factor *= Math.exp(-dy * (e.ctrlKey && !e.metaKey && Math.abs(dy) < 50 ? 0.01 : 0.0025));
      origin = [e.clientX, e.clientY];
      if (!raf) raf = requestAnimationFrame(flush);
    }, { passive: false });
    let start = 1;
    this.container.addEventListener('gesturestart', (e) => { e.preventDefault(); start = this.viewer.currentScale; });
    this.container.addEventListener('gesturechange', (e) => {
      e.preventDefault();
      this.viewer.updateScale({ scaleFactor: (start * e.scale) / this.viewer.currentScale, origin: [e.clientX, e.clientY], drawingDelay: 250 });
    });
  }
  zoomIn() { this.viewer.currentScale = Math.min(this.viewer.currentScale * 1.15, 5); }
  zoomOut() { this.viewer.currentScale = Math.max(this.viewer.currentScale / 1.15, 0.25); }
  fitWidth() { this.viewer.currentScaleValue = 'page-width'; }
  setZoom(pct) { this.viewer.currentScale = Math.min(Math.max(pct / 100, 0.25), 5); }
  refit() {
    if (!this.viewer.pdfDocument) return;
    const v = this.viewer.currentScaleValue;
    if (v && isNaN(Number(v))) this.viewer.currentScaleValue = v;
    else this.viewer.update();
  }

  pageOf(node) {
    const el = node?.nodeType === 1 ? node : node?.parentElement;
    const page = el?.closest?.('.page');
    return page ? Number(page.dataset.pageNumber) : null;
  }
  selection() {
    const sel = window.getSelection();
    if (!sel || sel.isCollapsed) return null;
    const text = sel.toString().replace(/[ \t]+\n/g, '\n').trim();
    if (!text || !this.container.contains(sel.anchorNode)) return null;
    return { text, page: this.pageOf(sel.anchorNode), rect: sel.getRangeAt(0).getBoundingClientRect() };
  }
  addSelection() {
    const s = this.selection();
    if (!s) return false;
    this.emitAttach({ type: 'text', page: s.page, text: s.text });
    window.getSelection().removeAllRanges();
    this.addSel.hidden = true;
    return true;
  }
  bindSelection() {
    this.container.addEventListener('mouseup', () => {
      if (this.regionMode) return;
      setTimeout(() => {
        const s = this.selection();
        if (!s) { this.addSel.hidden = true; return; }
        const pane = this.host.getBoundingClientRect();
        this.addSel.style.left = `${Math.max(8, Math.min(s.rect.right - pane.left - 60, pane.width - 190))}px`;
        this.addSel.style.top = `${s.rect.bottom - pane.top + 8}px`;
        this.showBubble(true, { text: s.text, page: s.page, clientY: s.rect.top });
      }, 0);
    });
    this.container.addEventListener('dblclick', (e) => {
      if (this.regionMode || !this.opts.onSource) return;
      const span = e.target.closest?.('.textLayer span');
      if (!span) return;
      void this.jumpToSource(span);
    });
    this.addSel.addEventListener('mousedown', (e) => e.preventDefault());
    this.addSel.addEventListener('animationend', (e) => { if (e.animationName === 'note-auto') this.addSel.hidden = true; });
    this.selChat.onclick = () => this.addSelection();
    this.selNote.onclick = () => this.noteSelection();
  }

  showBubble(chat, target) {
    this.noteTarget = target;
    this.selChat.hidden = !chat;
    this.selChat.firstElementChild.textContent = getT().thread.addSelection;
    this.selNote.textContent = getT().pdf.comment;
    this.selNote.hidden = !this.canComment;
    this.addSel.hidden = !chat && this.selNote.hidden;
    this.addSel.classList.remove('auto');
    if (!chat && !this.addSel.hidden) {
      void this.addSel.offsetWidth;
      this.addSel.classList.add('auto');
    }
  }

  async noteSelection() {
    const target = this.noteTarget;
    this.addSel.hidden = true;
    window.getSelection()?.removeAllRanges();
    if (!target || !this.canComment) return;
    const quote = target.text.replace(/\s+/g, ' ').trim().slice(0, 300);
    let hit = null;
    if (quote.split(' ').length >= 3) {
      try { hit = locate(quote, await filesApi.sources(this.project)); } catch {  }
    }
    const y = target.page ? this.yIn(target.page, target.clientY) : 0;
    this.opts.onComment(hit ? { file: hit.file, line: hit.startLine, quote, page: target.page, y } : { file: null, line: 0, quote, page: target.page, y });
  }

  async pageTexts() {
    if (this.texts && this.texts.doc === this.doc) return this.texts.pages;
    if (this.textsJob && this.textsJob.doc === this.doc) return this.textsJob.run;
    const doc = this.doc;
    const run = (async () => {
      const pages = [];
      for (let i = 1; i <= doc.numPages; i++) {
        const page = await doc.getPage(i);
        const vp = page.getViewport({ scale: 1 });
        const tc = await page.getTextContent();
        let text = '';
        const marks = [];
        for (const it of tc.items) {
          const w = it.str ? squash(it.str) : '';
          if (!w) continue;
          const tx = pdfjsLib.Util.transform(vp.transform, it.transform);
          marks.push({ at: text.length, y: (tx[5] - Math.hypot(tx[2], tx[3])) / vp.height });
          text += w;
        }
        pages.push({ text, marks });
      }
      if (this.doc === doc) this.texts = { doc, pages };
      return pages;
    })();
    this.textsJob = { doc, run };
    return run;
  }

  frameOf() {
    const first = this.viewer?.getPageView(0)?.div;
    if (!first) return null;
    const left = first.offsetLeft + first.offsetWidth + 16;
    return { left, room: this.container.clientWidth - left - 16 };
  }

  at(n, frac) {
    const div = this.viewer.getPageView(n - 1)?.div;
    if (!div) return null;
    return div.offsetTop + div.clientTop + frac * div.clientHeight;
  }

  async anchors(list, quick) {
    if (!this.doc || !this.viewer) return null;
    const frame = this.frameOf();
    if (!frame) return null;
    const tops = {};
    for (const it of list) if (it.page && it.y != null) tops[it.id] = this.at(it.page, it.y);
    if (!quick) {
      const pages = await this.pageTexts().catch(() => []);
      for (const it of list) {
        if (it.page) continue;
        const key = squash(it.quote || '').slice(0, 40);
        if (key.length < 6) continue;
        for (let i = 0; i < pages.length; i++) {
          const c = pages[i].text.indexOf(key);
          if (c < 0) continue;
          let k = 0;
          while (k + 1 < pages[i].marks.length && pages[i].marks[k + 1].at <= c) k++;
          tops[it.id] = this.at(i + 1, pages[i].marks[k]?.y ?? 0);
          break;
        }
      }
    }
    return { tops, ...this.frameOf() };
  }

  yIn(page, clientY) {
    const div = this.viewer.getPageView(page - 1)?.div;
    if (!div || !div.clientHeight) return 0;
    return (clientY - div.getBoundingClientRect().top - div.clientTop) / div.clientHeight;
  }

  async jumpToSource(span) {
    const spans = [...span.closest('.textLayer').querySelectorAll('span')].filter((s) => !s.children.length && s.textContent.trim());
    const i = spans.indexOf(span);
    if (i < 0) return;
    let sources;
    try { sources = await filesApi.sources(this.project); } catch { return; }
    for (const reach of [2, 4, 8]) {
      const text = spans.slice(Math.max(0, i - reach), i + reach + 1).map((s) => s.textContent).join(' ');
      const hit = locate(text, sources);
      if (hit && hit.coverage >= 50) {
        window.getSelection()?.removeAllRanges();
        this.addSel.hidden = true;
        this.opts.onSource({ file: hit.file, line: Math.round((hit.startLine + hit.endLine) / 2) });
        return;
      }
    }
    this.opts.onSource(null);
  }

  async emitAttach(a) {
    a.label = this.pageLabel(a.page);
    a.section = this.sectionOf(a.page);
    a.id = Math.random().toString(36).slice(2);
    this.opts.onAttach?.(a);
    if (a.text && a.text.split(/\s+/).length >= 3) {
      try {
        a.source = locate(a.text, await filesApi.sources(this.project));
        this.opts.onAttach?.(a, true);
      } catch {  }
    }
  }

  setRegionMode(on) {
    this.regionMode = on;
    this.container.classList.toggle('region-mode', on);
    window.getSelection()?.removeAllRanges();
    this.addSel.hidden = true;
  }
  bindRegion() {
    let drag = null;
    this.container.addEventListener('mousedown', (e) => {
      if (!this.regionMode || e.button !== 0) return;
      const pageEl = e.target.closest('.page');
      if (!pageEl) return;
      e.preventDefault();
      const r = pageEl.getBoundingClientRect();
      const box = document.createElement('div');
      box.className = 'region-box';
      pageEl.append(box);
      drag = { pageEl, box, x0: e.clientX - r.left, y0: e.clientY - r.top };
      Object.assign(box.style, { left: `${drag.x0}px`, top: `${drag.y0}px`, width: '0px', height: '0px' });
    });
    window.addEventListener('mousemove', (e) => {
      if (!drag) return;
      const r = drag.pageEl.getBoundingClientRect();
      const x = Math.max(0, Math.min(e.clientX - r.left, r.width));
      const y = Math.max(0, Math.min(e.clientY - r.top, r.height));
      Object.assign(drag.box.style, { left: `${Math.min(x, drag.x0)}px`, top: `${Math.min(y, drag.y0)}px`, width: `${Math.abs(x - drag.x0)}px`, height: `${Math.abs(y - drag.y0)}px` });
    }, { signal: this.life.signal });
    window.addEventListener('mouseup', async () => {
      if (!drag) return;
      const { pageEl, box } = drag;
      drag = null;
      const sel = { x: box.offsetLeft, y: box.offsetTop, w: box.offsetWidth, h: box.offsetHeight };
      box.remove();
      if (sel.w < 8 || sel.h < 8) return;
      const flash = document.createElement('div');
      flash.className = 'flash';
      Object.assign(flash.style, { left: `${sel.x}px`, top: `${sel.y}px`, width: `${sel.w}px`, height: `${sel.h}px` });
      pageEl.append(flash);
      setTimeout(() => flash.remove(), 1300);
      const text = await this.capture(pageEl, sel);
      if (this.canComment) {
        const pane = this.host.getBoundingClientRect();
        const r = pageEl.getBoundingClientRect();
        this.addSel.style.left = `${Math.max(8, Math.min(r.left - pane.left + sel.x + sel.w - 60, pane.width - 190))}px`;
        this.addSel.style.top = `${r.top - pane.top + sel.y + sel.h + 8}px`;
        const page = Number(pageEl.dataset.pageNumber);
        this.showBubble(false, { text: text || getT().pdf.pageRef(this.pageLabel(page) || String(page)), page, clientY: r.top + sel.y });
      }
    }, { signal: this.life.signal });
  }

  async textInRegion(pageNum, rect) {
    const vp = this.viewer.getPageView(pageNum - 1).viewport;
    const page = await this.doc.getPage(pageNum);
    const tc = await page.getTextContent();
    const lines = [];
    for (const it of tc.items) {
      if (!it.str || !it.str.trim()) continue;
      const tx = pdfjsLib.Util.transform(vp.transform, it.transform);
      const h = Math.hypot(tx[2], tx[3]);
      const x = tx[4], yBase = tx[5];
      const w = it.width * vp.scale;
      const cx = x + w / 2, cy = yBase - h / 2;
      const inY = cy >= rect.y && cy <= rect.y + rect.h;
      const inX = (cx >= rect.x && cx <= rect.x + rect.w) || (x < rect.x + rect.w && x + w > rect.x && w > rect.w * 0.5);
      if (!inY || !inX) continue;
      const line = lines.find((l) => Math.abs(l.y - cy) < h * 0.6);
      if (line) line.parts.push({ x, t: it.str }); else lines.push({ y: cy, parts: [{ x, t: it.str }] });
    }
    return lines.sort((a, b) => a.y - b.y).map((l) => l.parts.sort((a, b) => a.x - b.x).map((p) => p.t).join(' ').replace(/\s+/g, ' ').trim()).filter(Boolean).join('\n');
  }

  async capture(pageEl, sel) {
    const page = Number(pageEl.dataset.pageNumber);
    const canvas = pageEl.querySelector('canvas');
    const pageRect = pageEl.getBoundingClientRect();
    const canvasRect = canvas ? canvas.getBoundingClientRect() : pageRect;
    const rect = { x: sel.x - (canvasRect.left - pageRect.left), y: sel.y - (canvasRect.top - pageRect.top), w: sel.w, h: sel.h };
    const text = await this.textInRegion(page, rect).catch(() => '');
    let url = null, path = null;
    if (canvas) {
      const k = canvas.width / canvasRect.width;
      const out = document.createElement('canvas');
      out.width = Math.round(rect.w * k);
      out.height = Math.round(rect.h * k);
      out.getContext('2d').drawImage(canvas, rect.x * k, rect.y * k, rect.w * k, rect.h * k, 0, 0, out.width, out.height);
      url = out.toDataURL('image/png');
      try {
        const blob = await new Promise((r) => out.toBlob(r, 'image/png'));
        path = await filesApi.saveAttachment(this.project, `vung-trang-${page}.png`, await toBase64(blob));
      } catch (e) { console.error(e); }
    }
    this.emitAttach({ type: 'region', page, text, url, path });
    return text;
  }
}
