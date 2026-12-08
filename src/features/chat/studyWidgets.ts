import { getT } from '../../shared/i18n';
import { mdInline } from './thread.js';
import { readStudy, type Card, type MapNode, type Moment, type Question, type StudyKind } from './study';

export type Ask = (question: string) => void;

const SWIPE_MS = 230;

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls?: string, text?: string) => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text != null) e.textContent = text;
  return e;
};
const rich = (cls: string, text: string) => {
  const e = el('div', cls);
  e.innerHTML = mdInline(text) as string;
  return e;
};
const button = (cls: string, text: string, on: () => void) => {
  const b = el('button', cls, text);
  b.type = 'button';
  b.addEventListener('click', on);
  return b;
};
const head = (kind: StudyKind, title: string) => {
  const h = el('div', 'study-head');
  h.append(el('span', 'study-tag', getT().study.kinds[kind]));
  if (title) h.append(el('b', 'study-title', title));
  return h;
};
const bar = () => {
  const track = el('div', 'study-bar');
  const fill = el('span');
  track.append(fill);
  return { track, set: (part: number) => { fill.style.width = `${Math.round(Math.min(1, Math.max(0, part)) * 100)}%`; } };
};
const ring = (part: number, label: string) => {
  const r = el('div', 'study-ring');
  r.style.setProperty('--p', String(part));
  r.append(el('b', '', label));
  return r;
};
const stagger = (items: HTMLElement[], step = 45) => items.forEach((e, i) => e.style.setProperty('--d', `${i * step}ms`));
const replay = (e: HTMLElement, cls: string) => {
  e.classList.remove(cls);
  void e.offsetWidth;
  e.classList.add(cls);
};

function cards(box: HTMLElement, title: string, list: Card[]) {
  const s = getT().study;
  const known = new Set<number>();
  let deck = list.map((_, i) => i);
  let at = 0;
  let busy = false;
  const count = el('span', 'study-count');
  const top = head('cards', title);
  top.append(count);
  const progress = bar();
  const body = el('div', 'study-body');
  box.append(top, progress.track, body);

  const summary = () => {
    body.replaceChildren();
    const left = list.map((_, i) => i).filter((i) => !known.has(i));
    count.textContent = '';
    progress.set(1);
    const end = el('div', 'fcard-end');
    end.append(ring(known.size / list.length, `${known.size}/${list.length}`), el('b', '', s.cardsKnown(known.size, list.length)));
    const row = el('div', 'study-actions');
    if (left.length) row.append(button('btn sm primary', s.reviewLeft(left.length), () => { deck = left; at = 0; show('in'); }));
    row.append(button('btn sm', s.restart, () => { known.clear(); deck = list.map((_, i) => i); at = 0; show('in'); }));
    end.append(row);
    body.append(end);
  };

  const show = (enter: 'in' | 'in-back' | '' = '') => {
    if (at >= deck.length) return summary();
    const i = deck[at];
    count.textContent = `${at + 1}/${deck.length}`;
    progress.set(at / deck.length);
    body.replaceChildren();
    const card = el('div', `flashcard ${enter}`);
    card.tabIndex = 0;
    card.title = s.flip;
    const inner = el('div', 'fcard-inner');
    inner.append(rich('fcard-face fcard-front', list[i].front), rich('fcard-face fcard-back', list[i].back));
    card.append(inner, el('span', 'fcard-hint', s.flip));
    const move = (dir: 'left' | 'right' | 'back', step: () => void) => {
      if (busy) return;
      busy = true;
      card.classList.add(`out-${dir}`);
      window.setTimeout(() => { busy = false; step(); show(dir === 'back' ? 'in-back' : 'in'); }, SWIPE_MS);
    };
    const got = () => move('right', () => { known.add(i); at += 1; });
    const again = () => move('left', () => { known.delete(i); at += 1; });
    const flip = () => card.classList.toggle('flipped');
    card.addEventListener('click', (e) => { if (!(e.target as HTMLElement).closest('button.cite')) flip(); });
    card.addEventListener('keydown', (e) => {
      if (e.key === ' ' || e.key === 'Enter') { e.preventDefault(); flip(); }
      if (e.key === 'ArrowRight') { e.preventDefault(); got(); }
      if (e.key === 'ArrowLeft') { e.preventDefault(); again(); }
    });
    const row = el('div', 'study-actions');
    const back = button('btn sm ghost', '←', () => move('back', () => { at = Math.max(0, at - 1); }));
    back.disabled = at === 0;
    row.append(back, button('btn sm', s.again, again), button('btn sm primary', s.got, got));
    body.append(card, row);
    if (enter) card.focus({ preventScroll: true });
  };
  show();
}

function quiz(box: HTMLElement, title: string, list: Question[]) {
  const s = getT().study;
  const score = el('span', 'study-count');
  const top = head('quiz', title);
  top.append(score);
  const progress = bar();
  const body = el('div', 'study-body');
  box.append(top, progress.track, body);

  const render = () => {
    body.replaceChildren();
    const picked = new Map<number, number>();
    const total = el('div', 'quiz-total');
    const update = () => {
      const right = [...picked].filter(([q, a]) => list[q].answer === a).length;
      score.textContent = `${right}/${list.length}`;
      progress.set(picked.size / list.length);
      if (picked.size < list.length) return;
      total.replaceChildren(ring(right / list.length, `${right}/${list.length}`), el('b', '', s.quizScore(right, list.length)), button('btn sm', s.retry, render));
      total.classList.add('show');
      window.setTimeout(() => total.scrollIntoView({ behavior: 'smooth', block: 'nearest' }), 400);
    };
    const items: HTMLElement[] = [];
    list.forEach((q, qi) => {
      const item = el('div', 'quiz-q');
      item.append(rich('quiz-ask', `${qi + 1}. ${q.q}`));
      const opts = el('div', 'quiz-opts');
      const explain = rich('quiz-explain', q.explain || '');
      explain.hidden = true;
      q.options.forEach((o, oi) => {
        const b = el('button', 'quiz-opt');
        b.type = 'button';
        b.innerHTML = `<span class="quiz-key">${String.fromCharCode(65 + oi)}</span><span>${mdInline(o) as string}</span>`;
        b.addEventListener('click', () => {
          if (picked.has(qi)) return;
          picked.set(qi, oi);
          item.classList.add('answered', oi === q.answer ? 'got' : 'missed');
          [...opts.children].forEach((c, ci) => {
            c.classList.toggle('right', ci === q.answer);
            c.classList.toggle('wrong', ci === oi && oi !== q.answer);
          });
          explain.hidden = !q.explain;
          explain.prepend(el('b', '', oi === q.answer ? s.correct : s.wrong));
          update();
        });
        opts.append(b);
      });
      item.append(opts, explain);
      items.push(item);
    });
    stagger(items, 60);
    body.append(...items, total);
    score.textContent = `0/${list.length}`;
    progress.set(0);
  };
  render();
}

function map(box: HTMLElement, title: string, list: MapNode[], ask: Ask) {
  const s = getT().study;
  const top = head('map', title);
  const tree = el('div', 'mind');
  const setAll = (open: boolean) => tree.querySelectorAll('details').forEach((d) => { d.open = open; });
  const tools = el('span', 'study-count');
  tools.append(button('btn xs ghost', s.expandAll, () => setAll(true)), button('btn xs ghost', s.collapseAll, () => setAll(false)));
  top.append(tools);

  const node = (n: MapNode, trail: string[], depth: number): HTMLElement => {
    const label = button(`mind-label depth-${Math.min(depth, 3)}`, n.label, () => ask(s.askNode(n.label, trail)));
    label.title = s.askNodeTip;
    if (!n.children.length) {
      const leaf = el('div', 'mind-leaf');
      leaf.append(label);
      return leaf;
    }
    const d = el('details', 'mind-node');
    d.open = depth < 2;
    const sum = el('summary');
    sum.append(label, el('span', 'mind-n', String(n.children.length)));
    const kids = el('div', 'mind-kids');
    const items = n.children.map((c) => node(c, [...trail, n.label], depth + 1));
    stagger(items, 35);
    kids.append(...items);
    d.append(sum, kids);
    d.addEventListener('toggle', () => { if (d.open) replay(kids, 'grow'); });
    return d;
  };
  const root = el('div', 'mind-root');
  if (title) root.append(el('div', 'mind-title', title));
  const kids = el('div', 'mind-kids');
  const items = list.map((n) => node(n, title ? [title] : [], 1));
  stagger(items, 50);
  kids.append(...items);
  root.append(kids);
  tree.append(root);
  box.append(top, tree);
}

function timeline(box: HTMLElement, title: string, list: Moment[], note: string, ask: Ask) {
  const s = getT().study;
  const top = head('timeline', title);
  top.append(el('span', 'study-count', String(list.length)));
  box.append(top);
  if (note) box.append(rich('tl-note', note));
  const line = el('ol', 'tl');
  const items = list.map((m) => {
    const li = el('li', 'tl-item');
    const card = el('div', 'tl-card');
    if (m.when) card.append(el('span', 'tl-when', m.when));
    card.append(rich('tl-what', m.what));
    if (m.why) card.append(rich('tl-why', m.why));
    const topic = m.what.replace(/\[\[cite[^\]]*\]\]/g, '').trim();
    card.append(button('tl-ask', s.askMore, () => ask(s.askNode(topic, m.when ? [m.when] : []))));
    li.append(el('span', 'tl-dot'), card);
    return li;
  });
  line.append(...items);
  box.append(line);
  const seen = new IntersectionObserver((entries) => entries.forEach((e) => {
    if (!e.isIntersecting) return;
    e.target.classList.add('in');
    seen.unobserve(e.target);
  }), { threshold: 0.1 });
  items.forEach((li) => seen.observe(li));
}

export function mountStudy(box: HTMLElement, kind: StudyKind, json: string, ask: Ask): boolean {
  const data = readStudy(json);
  if (!data) return false;
  box.replaceChildren();
  if (kind === 'cards' && 'cards' in data) cards(box, data.title, data.cards);
  else if (kind === 'quiz' && 'questions' in data) quiz(box, data.title, data.questions);
  else if (kind === 'map' && 'nodes' in data) map(box, data.title, data.nodes, ask);
  else if (kind === 'timeline' && 'events' in data) timeline(box, data.title, data.events, data.note, ask);
  else return false;
  box.classList.add('mounted');
  return true;
}

export function hydrateStudy(root: HTMLElement, ask: Ask) {
  root.querySelectorAll<HTMLElement>('div.study[data-json]:not([data-on])').forEach((box) => {
    box.dataset.on = '1';
    mountStudy(box, box.dataset.kind as StudyKind, box.dataset.json ?? '', ask);
  });
}
