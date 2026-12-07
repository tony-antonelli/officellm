const MAX_RUNS_TIME = 2600;
const MAX_DIFF_D = 4000;

export async function extractTokens(doc, Util) {
  const tokens = [];
  for (let p = 1; p <= doc.numPages; p++) {
    const page = await doc.getPage(p);
    const vp = page.getViewport({ scale: 1 });
    const tc = await page.getTextContent();
    for (const it of tc.items) {
      if (!it.str || !it.str.trim()) continue;
      const tx = Util.transform(vp.transform, it.transform);
      if (Math.abs(tx[1]) > 0.01 || Math.abs(tx[2]) > 0.01) {
        for (const m of it.str.matchAll(/\S+/g)) tokens.push({ w: m[0], p, box: null });
        continue;
      }
      const fh = Math.hypot(tx[2], tx[3]) || Math.abs(tx[3]);
      const len = it.str.length;
      for (const m of it.str.matchAll(/\S+/g)) {
        const x0 = tx[4] + (it.width * m.index) / len;
        const x1 = tx[4] + (it.width * (m.index + m[0].length)) / len;
        const top = tx[5] - fh * 0.9;
        tokens.push({ w: m[0], p, box: [x0 / vp.width, top / vp.height, (x1 - x0) / vp.width, (fh * 1.15) / vp.height] });
      }
    }
    page.cleanup();
  }
  return tokens;
}

export function insertedIndices(a, b) {
  let s = 0;
  while (s < a.length && s < b.length && a[s].w === b[s].w) s++;
  let ea = a.length, eb = b.length;
  while (ea > s && eb > s && a[ea - 1].w === b[eb - 1].w) { ea--; eb--; }
  const A = a.slice(s, ea).map((t) => t.w), B = b.slice(s, eb).map((t) => t.w);
  if (!B.length) return [];
  if (!A.length) return B.map((_, i) => s + i);
  const ins = myersInserted(A, B);
  return ins ? ins.map((i) => s + i) : null;
}

function myersInserted(a, b) {
  const N = a.length, M = b.length, max = N + M, off = max + 1;
  const v = new Int32Array(2 * max + 3);
  const trace = [];
  for (let d = 0; d <= max; d++) {
    if (d > MAX_DIFF_D) return null;
    trace.push(v.slice(off - d, off + d + 1));
    for (let k = -d; k <= d; k += 2) {
      let x = (k === -d || (k !== d && v[off + k - 1] < v[off + k + 1])) ? v[off + k + 1] : v[off + k - 1] + 1;
      let y = x - k;
      while (x < N && y < M && a[x] === b[y]) { x++; y++; }
      v[off + k] = x;
      if (x >= N && y >= M) return backtrack(trace, d, N, M);
    }
  }
  return null;
}

function backtrack(trace, D, N, M) {
  const ins = [];
  let x = N, y = M;
  for (let d = D; d > 0; d--) {
    const row = trace[d];
    const get = (k) => row[k + d];
    const k = x - y;
    const prevK = (k === -d || (k !== d && get(k - 1) < get(k + 1))) ? k + 1 : k - 1;
    const prevX = get(prevK), prevY = prevX - prevK;
    while (x > prevX && y > prevY) { x--; y--; }
    if (prevK === k + 1) ins.push(prevY);
    x = prevX; y = prevY;
  }
  return ins.reverse();
}

export function buildRuns(tokens, indices) {
  const runs = [];
  let cur = null, prev = -2;
  for (const i of indices) {
    const t = tokens[i];
    if (!t.box) { prev = -2; continue; }
    const [x, y, w, h] = t.box;
    const sameLine = cur && i === prev + 1 && t.p === cur.p && Math.abs(y - cur.y) < h * 0.5 && x >= cur.x;
    if (sameLine) {
      cur.w = Math.max(cur.w, x + w - cur.x);
      cur.h = Math.max(cur.h, h);
      cur.n++;
      cur.words.push(t.w);
    } else {
      cur = { p: t.p, x, y, w, h, n: 1, words: [t.w] };
      runs.push(cur);
    }
    prev = i;
  }
  let t = 0;
  for (const r of runs) {
    r.dur = Math.min(900, Math.max(180, r.n * 55));
    r.delay = t;
    t += r.dur * 0.85;
  }
  const total = t;
  if (total > MAX_RUNS_TIME) {
    const s = MAX_RUNS_TIME / total;
    for (const r of runs) { r.delay *= s; r.dur = Math.max(140, r.dur * s); }
  }
  return runs;
}

const squash = (w) => w.normalize('NFC').toLowerCase().replace(/[^\p{L}\p{N}]+/gu, '');
const NUMERIC = /^[\p{N}ivxlcdm]+$/iu;

export function hintWords(text) {
  const words = new Set();
  const plain = text.replace(/\\[a-zA-Z@]+\*?/g, ' ').replace(/[{}$~\\%&_^#\[\]]/g, ' ');
  for (const w of plain.split(/\s+/)) {
    const k = squash(w);
    if (k.length >= 3 && !NUMERIC.test(k)) words.add(k);
  }
  return words;
}

export function focusRun(runs, hints) {
  const score = (r) => {
    let hit = 0, weight = 0;
    for (const w of r.words) {
      const k = squash(w);
      if (!k || NUMERIC.test(k)) continue;
      weight++;
      if (hints?.has(k)) hit++;
    }
    return { hit, weight };
  };
  const pages = new Map();
  const scored = runs.map((r) => {
    const s = score(r);
    const pg = pages.get(r.p) || { hit: 0, weight: 0 };
    pg.hit += s.hit;
    pg.weight += s.weight;
    pages.set(r.p, pg);
    return { r, ...s };
  });
  const better = (a, b) => a.hit > b.hit || (a.hit === b.hit && a.weight > b.weight);
  let page = null;
  for (const [p, s] of pages) if (!page || better(s, page)) page = { p, ...s };
  if (!page) return null;
  let best = null;
  for (const s of scored) if (s.r.p === page.p && (!best || better(s, best))) best = s;
  return best?.r ?? null;
}

export class ChangeFx {
  constructor(viewer, eventBus) {
    this.viewer = viewer;
    this.pending = new Map();
    eventBus.on('pagerendered', (e) => this.flush(e.pageNumber));
  }

  show(runs) {
    this.pending.clear();
    const now = performance.now();
    for (const r of runs) {
      if (!this.pending.has(r.p)) this.pending.set(r.p, { runs: [], created: now });
      this.pending.get(r.p).runs.push(r);
    }
    for (const p of [...this.pending.keys()]) {
      const pv = this.viewer.getPageView(p - 1);
      if (pv && pv.renderingState === 3) this.flush(p);
    }
  }

  flush(pageNumber) {
    const item = this.pending.get(pageNumber);
    if (!item) return;
    this.pending.delete(pageNumber);
    const age = performance.now() - item.created;
    if (age > 90_000) return;
    const pv = this.viewer.getPageView(pageNumber - 1);
    if (!pv || !pv.div) return;
    const shift = age > 250 ? Math.min(...item.runs.map((r) => r.delay)) : 0;
    pv.div.querySelector('.change-layer')?.remove();
    const layer = document.createElement('div');
    layer.className = 'change-layer';
    let end = 0;
    for (const r of item.runs) {
      const el = document.createElement('span');
      el.className = 'chg';
      el.style.left = `${r.x * 100}%`;
      el.style.top = `${r.y * 100}%`;
      el.style.width = `${r.w * 100}%`;
      el.style.height = `${r.h * 100}%`;
      const d = r.delay - shift;
      el.style.setProperty('--d', `${d}ms`);
      el.style.setProperty('--dur', `${r.dur}ms`);
      layer.append(el);
      end = Math.max(end, d + r.dur);
    }
    pv.div.append(layer);
    setTimeout(() => layer.remove(), end + 3200);
  }

  static first(runs) {
    return runs.length ? { page: runs[0].p, y: runs[0].y } : null;
  }
}

export function snapshotVisible(container, host) {
  const hostRect = host.getBoundingClientRect();
  const cRect = container.getBoundingClientRect();
  const overlay = document.createElement('div');
  overlay.className = 'pdf-snapshot';
  for (const canvas of container.querySelectorAll('.page canvas')) {
    const r = canvas.getBoundingClientRect();
    if (r.bottom < cRect.top || r.top > cRect.bottom || !canvas.width) continue;
    const copy = document.createElement('canvas');
    copy.width = canvas.width;
    copy.height = canvas.height;
    try { copy.getContext('2d').drawImage(canvas, 0, 0); } catch { continue; }
    Object.assign(copy.style, {
      left: `${r.left - hostRect.left}px`, top: `${r.top - hostRect.top}px`,
      width: `${r.width}px`, height: `${r.height}px`,
    });
    overlay.append(copy);
  }
  if (!overlay.childElementCount) return null;
  host.append(overlay);
  return {
    fade() {
      overlay.classList.add('out');
      setTimeout(() => overlay.remove(), 450);
    },
  };
}
