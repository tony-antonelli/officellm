import { marked } from 'marked';
import { getT } from '../../shared/i18n';
import { TextStream } from './stream.js';
import { mathExtension } from './math.js';

const esc = (s) => String(s ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));

marked.use({
  gfm: true,
  breaks: false,
  renderer: {
    html({ text }) { return esc(text); },
    link({ href, text }) {
      const safe = /^(https?:|mailto:|#|\/)/i.test(href || '') ? href : '#';
      return `<a href="${esc(safe)}" target="_blank" rel="noreferrer">${text}</a>`;
    },
  },
});
marked.use(mathExtension);
export const md = (s) => marked.parse(String(s || ''));

let projectRoot = '';
export const setProjectRoot = (p) => { projectRoot = String(p || '').replace(/\/$/, '') + '/'; };
const short = (p) => { const s = String(p || ''); return projectRoot && s.startsWith(projectRoot) ? s.slice(projectRoot.length) : s.replace(/^.*\/(?=[^/]+\/[^/]+$)/, '…/'); };
const el = (tag, cls, text) => { const e = document.createElement(tag); if (cls) e.className = cls; if (text != null) e.textContent = text; return e; };

const HIDDEN_TOOLS = new Set(['mcp__ccd_turn__update_plan', 'TodoWrite', 'mcp__ccd_session__mark_chapter']);

function toolTitle(name, input = {}) {
  const n = name.replace(/^mcp__[^_]+(?:_[^_]+)*?__/, '');
  const t = getT().thread;
  switch (name) {
    case 'Read': return [t.read, short(input.file_path) + (input.offset ? t.fromLine(input.offset) : '')];
    case 'Edit': return [t.edit, input.changes ? (input.changes || []).map((c) => short(c.path)).join(', ') : short(input.file_path)];
    case 'MultiEdit': return [t.edit, short(input.file_path)];
    case 'Write': return [t.write, short(input.file_path)];
    case 'NotebookEdit': return [t.editNotebook, short(input.notebook_path)];
    case 'Bash': return [input.description || t.run, input.description ? '' : input.command];
    case 'Grep': return [t.search, `"${input.pattern}"${input.path ? t.inPath(short(input.path)) : ''}`];
    case 'Glob': return [t.findFiles, input.pattern];
    case 'Skill': return [t.useSkill, input.skill];
    case 'Agent': case 'Task': return [t.delegate, input.description || ''];
    case 'WebSearch': return [t.webSearch, input.query];
    case 'WebFetch': return [t.readPage, input.url];
    case 'AskUserQuestion': return [t.ask, (input.questions || []).map((q) => q.question).join(' · ')];
    case 'ToolSearch': return [t.loadTools, input.query];
  }
  if (name.startsWith('mcp__officellm__')) {
    const label = t.app[n] || n.replace(/_/g, ' ');
    const target = input.name || input.id || input.query || (input.path ? short(input.path).replace(/^.*\//, '') : '') || input.lang || '';
    return [label, String(target)];
  }
  if (name.startsWith('mcp__Claude_Browser__')) {
    const a = input.action ? ` ${input.action}` : '';
    if (n === 'navigate') return [t.browser, t.open(input.url)];
    if (n === 'browser_batch') return [t.browser, t.actions((input.actions || []).length)];
    if (n === 'javascript_tool') return [t.browser, t.runJs];
    return [t.browser, `${n}${a}`];
  }
  return [n.replace(/_/g, ' '), ''];
}

function diffBlock(oldS, newS) {
  const pre = el('pre', 'diff');
  for (const l of String(oldS || '').split('\n')) pre.append(el('div', 'del', '- ' + l));
  for (const l of String(newS || '').split('\n')) pre.append(el('div', 'add', '+ ' + l));
  return pre;
}

function toolDetail(name, input = {}) {
  const box = el('div', 'tool-detail');
  if (name === 'Bash') box.append(el('pre', 'cmd', '$ ' + (input.command || '')));
  else if (name === 'Edit' && input.changes) box.append(el('pre', 'code', (input.changes || []).map((c) => `${c.kind || 'update'}  ${short(c.path)}`).join('\n')));
  else if (name === 'Edit') box.append(diffBlock(input.old_string, input.new_string));
  else if (name === 'MultiEdit') (input.edits || []).forEach((e) => box.append(diffBlock(e.old_string, e.new_string)));
  else if (name === 'Write') box.append(el('pre', 'code', input.content || ''));
  else if (!['Read', 'Glob'].includes(name)) {
    const json = JSON.stringify(input, null, 2);
    if (json && json !== '{}') box.append(el('pre', 'code', json));
  }
  return box;
}

const PLAN_LABEL = { completed: '✓', in_progress: '', pending: '' };

export class Thread {
  constructor(root, scroller) {
    this.root = root;
    this.scroller = scroller;
    this.tools = new Map();
    this.plan = null;
    this.cur = null;
    this.curText = '';
    this.stream = null;
    this.streams = new Set();
    this.replaying = false;
    root.addEventListener('click', (e) => {
      const img = e.target.closest('img');
      if (!img || !root.contains(img)) return;
      const box = el('div', 'lightbox');
      const big = el('img');
      big.src = img.src;
      box.append(big);
      box.onclick = () => box.remove();
      document.body.append(box);
    });
  }

  reset() {
    for (const s of this.streams) s.stop();
    this.streams.clear(); this.stream = null;
    this.draft = null; this.steps = null; this.root.innerHTML = ''; this.tools.clear(); this.plan = null; this.cur = null; this.curText = ''; this.think = null; this.spark = null; }

  nearBottom() { const m = this.scroller; if (!m) return false; return m.scrollHeight - m.scrollTop - m.clientHeight < 160; }
  scroll(force = false) { if (!this.root.isConnected || !this.scroller) return; if (force || this.nearBottom()) this.scroller.scrollTop = this.scroller.scrollHeight; }
  group() {
    if (this.steps) return this.steps;
    const d = el('details', 'steps');
    d.open = !this.replaying;
    const sum = el('summary');
    const lbl = el('span', 'steps-lbl');
    const more = el('span', 'steps-more');
    sum.append(el('span', 'steps-ic'), lbl, more);
    const body = el('div', 'steps-body');
    d.append(sum, body);
    this.steps = { d, lbl, more, body, titles: [], live: !this.replaying, err: false };
    this.append(d);
    this.stepsLabel();
    return this.steps;
  }
  stepsLabel() {
    const g = this.steps;
    if (!g) return;
    const t = getT().thread;
    const n = g.titles.length;
    g.d.classList.toggle('live', g.live);
    g.d.classList.toggle('has-err', g.err);
    if (g.live) { g.lbl.textContent = t.working; g.more.textContent = n ? g.titles[n - 1] : ''; return; }
    g.lbl.textContent = n === 1 ? g.titles[0] : n ? t.steps(n) : t.thought;
    g.more.textContent = n > 1 ? g.titles.slice(-3).join(' · ') : '';
  }
  step(node, title) {
    const g = this.group();
    if (title != null) g.titles.push(title);
    g.body.append(node);
    if (!this.replaying && node.nodeType === 1) {
      node.classList.add('enter');
      node.addEventListener('animationend', () => node.classList.remove('enter'), { once: true });
    }
    this.stepsLabel();
    this.scroll();
    return node;
  }
  closeSteps() {
    const g = this.steps;
    if (!g) return;
    g.live = false;
    if (!g.err) g.d.open = false;
    this.stepsLabel();
    this.steps = null;
  }
  append(node) {
    if (!this.replaying && node.nodeType === 1) {
      node.classList.add('enter');
      node.addEventListener('animationend', () => node.classList.remove('enter'), { once: true });
    }
    if (this.spark && this.spark.parentNode) this.root.insertBefore(node, this.spark); else this.root.append(node);
    this.scroll();
    return node;
  }
  streamInto(host) {
    const s = new TextStream(host, md, () => this.scroll());
    this.streams.add(s);
    const finish = s.finish.bind(s);
    s.finish = () => { finish(); this.streams.delete(s); };
    return s;
  }

  system(text) { this.closeSteps(); return this.append(el('div', 'msg system', text)); }
  error(text) { this.closeSteps(); return this.append(el('div', 'msg error', text)); }
  divider(text) { const d = el('div', 'divider'); d.append(el('span', null, text)); return this.append(d); }

  context(info) {
    const box = el('div', 'ctx-card');
    const head = el('div', 'ctx-head');
    head.append(el('span', 'ctx-label', getT().thread.context), el('span', 'ctx-purpose', info.purpose || '—'));
    box.append(head);
    if (info.text) {
      const det = el('details', 'ctx-more');
      det.append(el('summary', null, getT().thread.contextShown));
      det.append(el('pre', null, info.text.split('\n').filter((l) => l.startsWith('- ')).join('\n')));
      box.append(det);
    }
    return this.append(box);
  }
  contextDraft(suggestions = []) {
    const box = el('div', 'ctx-card draft');
    const t = getT().thread;
    box.append(el('div', 'ctx-label', t.draftLabel));
    const input = el('input', 'ctx-input');
    input.placeholder = t.draftPlaceholder;
    input.maxLength = 300;
    input.onkeydown = (e) => { if (e.key === 'Enter' && !e.isComposing) { e.preventDefault(); document.getElementById('composer-input')?.focus(); } };
    const chips = el('div', 'ctx-chips');
    for (const sug of suggestions) {
      const b = el('button', 'ctx-chip', sug);
      b.type = 'button';
      b.onclick = () => { input.value = sug; input.focus(); };
      chips.append(b);
    }
    box.append(input, chips);
    box.append(el('div', 'ctx-note', t.draftNote));
    this.draft = { box, input };
    return this.append(box);
  }
  takeDraftPurpose(fallback) {
    if (!this.draft) return '';
    const purpose = this.draft.input.value.trim();
    const shown = purpose || fallback;
    const box = this.draft.box;
    box.className = 'ctx-card';
    box.replaceChildren();
    const head = el('div', 'ctx-head');
    head.append(el('span', 'ctx-label', getT().thread.context), el('span', 'ctx-purpose', shown));
    box.append(head);
    this.draft = null;
    return purpose;
  }

  user(text, attachments = [], images = []) {
    this.planFinish();
    const div = el('div', 'msg user');
    if (text) div.innerHTML = md(text);
    if (images.length) {
      const wrap = el('div', 'user-images');
      for (const u of images) { const img = el('img'); img.onerror = () => img.remove(); img.src = u; img.loading = 'lazy'; wrap.append(img); }
      div.append(wrap);
    }
    for (const a of attachments) {
      if (a.kind === 'file') {
        const fc = el(a.url ? 'a' : 'div', 'file-card');
        if (a.url) { fc.href = a.url; fc.target = '_blank'; fc.rel = 'noreferrer'; }
        const ic = el('span', 'file-ic', '');
        ic.innerHTML = '<svg class="ic"><use href="#i-file"/></svg>';
        fc.append(ic, el('span', null, a.name));
        div.append(fc);
        continue;
      }
      const card = el('div', 'quote-card');
      card.append(el('div', 'where', a.where));
      if (a.text) card.append(el('div', 'body', a.text));
      if (a.url) { const img = el('img'); img.onerror = () => img.remove(); img.src = a.url; img.loading = 'lazy'; card.append(img); }
      div.append(card);
    }
    this.endText();
    this.closeSteps();
    this.append(div);
    this.scroll(true);
    return div;
  }

  assistant(text) { this.endText(); this.closeSteps(); const d = el('div', 'msg assistant md'); d.innerHTML = md(text); return this.append(d); }
  textStart() {
    this.endText();
    this.closeSteps();
    this.cur = this.append(el('div', 'msg assistant md'));
    this.curText = '';
    this.stream = this.streamInto(this.cur);
  }
  textDelta(t) {
    if (!this.cur) this.textStart();
    this.curText += t;
    this.stream.push(t);
  }
  endText() {
    this.stream?.finish();
    this.stream = null;
    this.cur = null;
    this.curText = '';
  }

  thinking(text) {
    this.endText();
    const d = el('details', 'thinking' + (text && text.trim() ? '' : ' empty'));
    const sum = el('summary');
    sum.append(el('span', 'sp', '✻'), el('span', null, getT().thread.thought));
    d.append(sum);
    if (text && text.trim()) { const b = el('div', 'md'); b.innerHTML = md(text); d.append(b); }
    else sum.addEventListener('click', (e) => e.preventDefault());
    return this.step(d);
  }
  thinkingStart() {
    this.endText();
    const d = el('details', 'thinking live empty');
    const sum = el('summary');
    sum.append(el('span', 'sp', '✻'), el('span', 'lbl', getT().thread.thinking));
    sum.addEventListener('click', (e) => { if (d.classList.contains('empty')) e.preventDefault(); });
    d.append(sum);
    this.think = { d, text: '', body: null, stream: null };
    if (this.spark) { this.spark.remove(); this.spark = null; }
    return this.step(d);
  }
  thinkingDelta(t) {
    if (!this.think) this.thinkingStart();
    const th = this.think;
    th.text += t;
    if (!th.body) { th.body = el('div', 'md'); th.d.append(th.body); th.d.classList.remove('empty'); th.stream = this.streamInto(th.body); }
    th.stream.push(t);
  }
  thinkingEnd() {
    if (!this.think) return;
    this.think.stream?.finish();
    this.think.d.classList.remove('live');
    this.think.d.querySelector('.lbl').textContent = getT().thread.thought;
    this.think = null;
    if (this.busy) this.setBusy(true);
  }

  tool(id, name, input = {}) {
    if (this.tools.has(id)) return this.tools.get(id);
    this.endText();
    if (name === 'mcp__ccd_turn__update_plan') { this.planUpdate(input); this.tools.set(id, null); return null; }
    if (name === 'TodoWrite') { this.planSet((input.todos || []).map((t) => ({ content: t.content, status: t.status }))); this.tools.set(id, null); return null; }
    if (name === 'mcp__ccd_session__mark_chapter') { this.divider(input.title || ''); this.tools.set(id, null); return null; }
    const [verb, target] = toolTitle(name, input);
    const row = el('details', 'tool');
    const sum = el('summary');
    sum.append(el('span', 'dot'), el('span', 'verb', verb));
    if (target) sum.append(el('span', 'target', target));
    row.append(sum);
    const detail = toolDetail(name, input);
    row.append(detail);
    row._detail = detail;
    this.tools.set(id, row);
    return this.step(row, [verb, target].filter(Boolean).join(' '));
  }

  toolResult(id, text, isError, images = []) {
    const row = this.tools.get(id);
    if (!row) { if (isError && !this.tools.has(id)) this.error(text); return; }
    if (images.length) {
      const prev = el('div', 'tool-preview');
      for (const u of images) { const img = el('img'); img.src = u; img.loading = 'lazy'; prev.append(img); }
      row.after(prev);
    }
    row.classList.add(isError ? 'err' : 'done');
    const t = String(text || '').trim();
    if (t && !/has been (updated|created) successfully/.test(t)) {
      const out = el('pre', 'out' + (isError ? ' err' : ''), t.length > 6000 ? t.slice(0, 6000) + '\n…' : t);
      row._detail.append(out);
    }
    if (isError) {
      row.querySelector('summary').append(el('span', 'badge', getT().thread.error));
      const g = this.steps;
      if (g && g.body.contains(row)) { g.err = true; this.stepsLabel(); }
      else { const d = row.closest('details.steps'); if (d) d.classList.add('has-err'); }
    }
  }

  permission(info, decide) {
    this.endText();
    this.closeSteps();
    const card = el('div', 'perm');
    const [verb, target] = toolTitle(info.tool_name, info.input || {});
    const head = el('div', 'perm-head');
    const t = getT().thread;
    head.append(el('span', 'perm-icon', '⚠'), el('span', null, t.wantsTool(info.tool_name === 'Bash' ? t.shell : info.tool_name.replace(/^mcp__[^_]+(?:_[^_]+)*?__/, ''))));
    card.append(head);
    const desc = info.description || [verb, target].filter(Boolean).join(' ');
    if (desc) card.append(el('div', 'perm-desc', desc));
    card.append(toolDetail(info.tool_name, info.input || {}));
    const row = el('div', 'perm-actions');
    const deny = el('button', 'perm-deny', t.deny);
    const always = el('button', 'perm-always', info.tool_name === 'Bash' ? t.alwaysCommand : t.alwaysTool);
    const allow = el('button', 'perm-allow', t.allow);
    row.append(deny, always, allow);
    card.append(row);
    const done = (behavior, alwaysFlag) => {
      row.querySelectorAll('button').forEach((b) => { b.disabled = true; });
      decide(behavior, alwaysFlag);
    };
    allow.onclick = () => done('allow', false);
    always.onclick = () => done('allow', true);
    deny.onclick = () => done('deny', false);
    this.perms ??= new Map();
    this.perms.set(info.id, card);
    this.append(card);
    this.scroll(true);
    allow.focus();
    return card;
  }
  permissionResolved(id, behavior, always) {
    const card = this.perms?.get(id);
    if (!card) return;
    card.classList.add('resolved', behavior);
    const actions = card.querySelector('.perm-actions');
    actions.replaceChildren(el('span', 'perm-result', behavior === 'allow' ? (always ? getT().thread.allowedAlways : getT().thread.allowed) : getT().thread.denied));
    card.querySelector('.tool-detail')?.remove();
  }

  planSet(items) {
    const card = el('div', 'plan');
    this.plan = { items: items.map((i) => ({ content: i.content, status: i.status || 'pending' })), card };
    this.renderPlan();
    this.append(card);
  }
  planUpdate(input) {
    if (Array.isArray(input.items)) { this.planSet(input.items); return; }
    if (!this.plan) return;
    const items = this.plan.items;
    if (input.advance) {
      const i = items.findIndex((x) => x.status === 'in_progress');
      if (i >= 0) items[i].status = 'completed';
      const j = items.findIndex((x, k) => k > i && x.status === 'pending');
      if (j >= 0) items[j].status = 'in_progress';
    }
    for (const n of input.done || []) if (items[n - 1]) items[n - 1].status = 'completed';
    if (input.start && items[input.start - 1]) {
      items.forEach((x) => { if (x.status === 'in_progress') x.status = 'completed'; });
      items[input.start - 1].status = 'in_progress';
    }
    this.renderPlan();
  }
  planFinish() {
    if (!this.plan) return;
    this.plan.items.forEach((x) => { if (x.status === 'in_progress') x.status = 'completed'; });
    this.renderPlan();
  }
  renderPlan() {
    const { items, card } = this.plan;
    card.innerHTML = '';
    const done = items.filter((x) => x.status === 'completed').length;
    const head = el('div', 'plan-head');
    head.append(el('span', null, getT().thread.plan), el('span', 'plan-count', `${done}/${items.length}`));
    card.append(head);
    const ul = el('ul');
    for (const it of items) {
      const li = el('li', it.status);
      li.append(el('span', 'box', PLAN_LABEL[it.status] || ''), el('span', 'txt', it.content));
      ul.append(li);
    }
    card.append(ul);
  }

  setBusy(on) {
    this.busy = on;
    if (on && this.think) return;
    if (on && !this.spark) { this.spark = el('div', 'spark', '✻'); this.root.append(this.spark); this.scroll(); }
    else if (on && this.spark && this.spark !== this.root.lastElementChild) this.root.append(this.spark);
    if (!on && this.spark) { this.spark.remove(); this.spark = null; }
    if (!on) this.closeSteps();
  }

  meta(text) { this.closeSteps(); return this.append(el('div', 'meta', text)); }

  replay(events) {
    this.replaying = true;
    for (const e of events) {
      if (e.kind === 'context') this.context(e);
      else if (e.kind === 'user') this.user(e.text, e.attachments || [], e.images || []);
      else if (e.kind === 'assistant') this.assistant(e.text);
      else if (e.kind === 'thinking') this.thinking(e.text);
      else if (e.kind === 'tool') this.tool(e.id, e.name, e.input);
      else if (e.kind === 'tool_result') this.toolResult(e.id, e.text, e.isError, e.images || []);
      else if (e.kind === 'divider') this.divider(e.text);
      else if (e.kind === 'meta') { this.endText(); this.planFinish(); this.closeSteps(); if (e.text) this.meta(e.text); }
      else if (e.kind === 'error') this.error(e.text);
    }
    this.planFinish();
    this.closeSteps();
    this.replaying = false;
    this.scroll(true);
  }
}
