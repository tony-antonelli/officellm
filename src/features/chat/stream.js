const FADE_MS = 280;
const TAIL = 64;
const STEPS = 8;

const calm = () => window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;

function lastTextNodes(root) {
  const out = [];
  const walk = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let n = walk.nextNode(); n; n = walk.nextNode()) if (n.nodeValue) out.push(n);
  return out.reverse();
}

export class TextStream {
  constructor(host, render, onFrame) {
    this.host = host;
    this.render = render;
    this.onFrame = onFrame;
    this.target = '';
    this.shown = 0;
    this.times = [];
    this.done = false;
    this.raf = 0;
    this.blocks = [];
    this.tick = this.tick.bind(this);
  }

  push(text) {
    this.target += text;
    this.kick();
  }

  finish() {
    this.done = true;
    this.kick();
  }

  stop() {
    cancelAnimationFrame(this.raf);
    this.raf = 0;
  }

  kick() {
    if (calm()) {
      this.shown = this.target.length;
      this.times = [];
      this.paint(0);
      this.onFrame?.();
      return;
    }
    if (!this.raf) this.raf = requestAnimationFrame(this.tick);
  }

  tick(now) {
    this.raf = 0;
    const backlog = this.target.length - this.shown;
    if (backlog > 0) {
      let step = Math.max(1, Math.ceil(backlog / (this.done ? 5 : 12)));
      const end = this.shown + step;
      if (end < this.target.length && /[\uD800-\uDBFF]/.test(this.target[end - 1])) step += 1;
      for (let i = 0; i < step; i++) this.times.push(now);
      if (this.times.length > TAIL) this.times.splice(0, this.times.length - TAIL);
      this.shown += step;
    }
    const caught = this.shown >= this.target.length;
    const last = this.times[this.times.length - 1] ?? -Infinity;
    const settled = caught && now - last >= FADE_MS;
    if (settled) this.times = [];
    this.paint(now);
    this.onFrame?.();
    if (!settled) this.raf = requestAnimationFrame(this.tick);
  }

  paint(now) {
    const tpl = document.createElement('template');
    tpl.innerHTML = this.render(this.target.slice(0, this.shown));
    const next = [...tpl.content.children];
    const html = next.map((n) => n.outerHTML);
    let same = 0;
    const keep = Math.min(html.length, this.blocks.length) - 1;
    while (same < keep && html[same] === this.blocks[same]) same++;
    const kids = [...this.host.children];
    for (let i = kids.length - 1; i >= same; i--) kids[i].remove();
    for (let i = same; i < next.length; i++) this.host.append(next[i]);
    this.blocks = html;
    if (this.times.length) this.fadeTail(now);
  }

  fadeTail(now) {
    const last = this.host.lastElementChild;
    if (!last) return;
    let rank = 0;
    for (const node of lastTextNodes(last)) {
      if (rank >= this.times.length) break;
      const text = node.nodeValue;
      const chars = [...text];
      const frag = document.createDocumentFragment();
      let run = '';
      let level = STEPS;
      const flush = () => {
        if (!run) return;
        if (level >= STEPS) frag.prepend(document.createTextNode(run));
        else {
          const s = document.createElement('span');
          s.className = 'fresh';
          s.style.opacity = String(level / STEPS);
          s.textContent = run;
          frag.prepend(s);
        }
        run = '';
      };
      for (let i = chars.length - 1; i >= 0; i--) {
        const t = this.times[this.times.length - 1 - rank];
        const age = t === undefined ? FADE_MS : now - t;
        const lv = Math.min(STEPS, Math.floor((age / FADE_MS) * STEPS) + 1);
        if (lv !== level) { flush(); level = lv; }
        run = chars[i] + run;
        if (!/\s/.test(chars[i])) rank++;
      }
      flush();
      node.replaceWith(frag);
    }
  }
}
