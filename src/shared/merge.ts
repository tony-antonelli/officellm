type Hunk = { start: number; end: number; lines: string[] };
type Clash = (base: string[], mine: string[], theirs: string[]) => string;
type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

function matches(a: string[], b: string[]): Array<[number, number]> {
  let head = 0;
  while (head < a.length && head < b.length && a[head] === b[head]) head++;
  let tail = 0;
  while (tail < a.length - head && tail < b.length - head && a[a.length - 1 - tail] === b[b.length - 1 - tail]) tail++;
  const n = a.length - head - tail;
  const m = b.length - head - tail;
  const out: Array<[number, number]> = [];
  for (let i = 0; i < head; i++) out.push([i, i]);
  const max = n + m;
  const trace: Int32Array[] = [];
  let v = new Int32Array(2 * max + 2);
  let found = n === 0 || m === 0 ? -1 : -2;
  for (let d = 0; found === -2 && d <= max; d++) {
    trace.push(v.slice());
    for (let k = -d; k <= d; k += 2) {
      let x = k === -d || (k !== d && v[max + k - 1] < v[max + k + 1]) ? v[max + k + 1] : v[max + k - 1] + 1;
      let y = x - k;
      while (x < n && y < m && a[head + x] === b[head + y]) { x++; y++; }
      v[max + k] = x;
      if (x >= n && y >= m) { found = d; break; }
    }
  }
  const middle: Array<[number, number]> = [];
  let x = n;
  let y = m;
  for (let d = found; d > 0; d--) {
    const was = trace[d];
    const k = x - y;
    const prev = k === -d || (k !== d && was[max + k - 1] < was[max + k + 1]) ? k + 1 : k - 1;
    const px = was[max + prev];
    const py = px - prev;
    while (x > px && y > py) { x--; y--; middle.push([head + x, head + y]); }
    x = px;
    y = py;
  }
  if (found >= 0) while (x > 0 && y > 0) { x--; y--; middle.push([head + x, head + y]); }
  out.push(...middle.reverse());
  for (let i = tail; i > 0; i--) out.push([a.length - i, b.length - i]);
  return out;
}

function hunks(base: string[], other: string[]): Hunk[] {
  const out: Hunk[] = [];
  let i = 0;
  let j = 0;
  for (const [x, y] of [...matches(base, other), [base.length, other.length] as [number, number]]) {
    if (x > i || y > j) out.push({ start: i, end: x, lines: other.slice(j, y) });
    i = x + 1;
    j = y + 1;
  }
  return out;
}

function side(base: string[], from: number, to: number, own: Hunk[]) {
  const out: string[] = [];
  let pos = from;
  for (const h of own) {
    out.push(...base.slice(pos, h.start), ...h.lines);
    pos = h.end;
  }
  out.push(...base.slice(pos, to));
  return out;
}

const same = (a: string[], b: string[]) => a.length === b.length && a.every((x, i) => x === b[i]);

function mergeSeq(base: string[], mine: string[], theirs: string[], clash: Clash) {
  const all = [
    ...hunks(base, mine).map((h) => ({ own: true, h })),
    ...hunks(base, theirs).map((h) => ({ own: false, h })),
  ].sort((p, q) => p.h.start - q.h.start || p.h.end - q.h.end);
  let text = '';
  let pos = 0;
  for (let i = 0; i < all.length;) {
    const start = all[i].h.start;
    let end = all[i].h.end;
    let j = i + 1;
    while (j < all.length && all[j].h.start <= end) { end = Math.max(end, all[j].h.end); j++; }
    const group = all.slice(i, j);
    const ours = group.filter((g) => g.own).map((g) => g.h);
    const others = group.filter((g) => !g.own).map((g) => g.h);
    const a = side(base, start, end, ours);
    const c = side(base, start, end, others);
    text += base.slice(pos, start).join('');
    if (!others.length || same(a, c)) text += a.join('');
    else if (!ours.length) text += c.join('');
    else text += clash(base.slice(start, end), a, c);
    pos = end;
    i = j;
  }
  return text + base.slice(pos).join('');
}

const lines = (text: string) => text.match(/[^\n]*\n|[^\n]+$/g) ?? [];
const words = (text: string) => text.match(/[\p{L}\p{N}_]+|\s+|[^\p{L}\p{N}_\s]/gu) ?? [];

export function mergeText(base: string, mine: string, theirs: string): { text: string; overlapped: boolean } {
  let overlapped = false;
  const text = mergeSeq(lines(base), lines(mine), lines(theirs), (region, a, c) => {
    if (!region.length) {
      const first = a.join('');
      return first + (first && !first.endsWith('\n') ? '\n' : '') + c.join('');
    }
    return mergeSeq(words(region.join('')), words(a.join('')), words(c.join('')), (wr, wa, wc) => {
      if (!wr.length) return wa.join('') + wc.join('');
      overlapped = true;
      return wa.join('');
    });
  });
  return { text, overlapped };
}

const isList = Array.isArray;
const isMap = (v: Json | undefined): v is { [key: string]: Json } => typeof v === 'object' && v !== null && !isList(v);
const eq = (a: Json | undefined, b: Json | undefined) => JSON.stringify(a) === JSON.stringify(b);
const scalars = (v: Json[]) => v.every((x) => typeof x !== 'object' || x === null);

function idsOf(v: Json[]) {
  const out = v.map((x) => (isMap(x) && typeof x.id === 'string' ? x.id : null));
  return out.every((x) => x !== null) && new Set(out).size === out.length ? (out as string[]) : null;
}

function mergeOrder(base: string[], mine: string[], theirs: string[]) {
  const nl = (v: string[]) => v.map((x) => `${x}\n`);
  const merged = mergeSeq(nl(base), nl(mine), nl(theirs), (old, a, c) =>
    [...a.filter((x) => c.includes(x) || !old.includes(x)), ...c.filter((x) => !a.includes(x) && !old.includes(x))].join(''));
  return [...new Set(merged.split('\n').filter(Boolean))];
}

function mergeValue(base: Json | undefined, mine: Json, theirs: Json, lost: { any: boolean }): Json {
  if (eq(mine, theirs) || eq(theirs, base)) return mine;
  if (eq(mine, base)) return theirs;
  if (isMap(mine) && isMap(theirs)) {
    const old = isMap(base) ? base : {};
    const out: { [key: string]: Json } = {};
    for (const [k, v] of Object.entries(mine)) {
      if (k in theirs) out[k] = mergeValue(old[k], v, theirs[k], lost);
      else if (!(k in old) || !eq(old[k], v)) out[k] = v;
    }
    for (const [k, v] of Object.entries(theirs)) {
      if (!(k in mine) && (!(k in old) || !eq(old[k], v))) out[k] = v;
    }
    return out;
  }
  if (isList(mine) && isList(theirs)) {
    const old = isList(base) ? base : [];
    if (scalars(mine) && scalars(theirs) && scalars(old)) {
      const keys = (v: Json[]) => v.map((x) => JSON.stringify(x));
      return mergeOrder(keys(old), keys(mine), keys(theirs)).map((k) => JSON.parse(k) as Json);
    }
    const [bi, li, ri] = [idsOf(old), idsOf(mine), idsOf(theirs)];
    if (bi && li && ri) {
      const order = mergeOrder(bi, li, ri);
      for (const [list, at] of [[mine, li], [theirs, ri]] as const) {
        at.forEach((k, i) => {
          if (order.includes(k) || eq(old[bi.indexOf(k)], list[i])) return;
          const after = at.slice(0, i).reverse().map((p) => order.indexOf(p)).find((p) => p >= 0);
          order.splice(after === undefined ? 0 : after + 1, 0, k);
        });
      }
      const out: Json[] = [];
      for (const k of order) {
        const b = bi.includes(k) ? old[bi.indexOf(k)] : undefined;
        const l = li.includes(k) ? mine[li.indexOf(k)] : undefined;
        const r = ri.includes(k) ? theirs[ri.indexOf(k)] : undefined;
        if (l !== undefined && r !== undefined) out.push(mergeValue(b, l, r, lost));
        else if (l !== undefined && !eq(b, l)) out.push(l);
        else if (r !== undefined && !eq(b, r)) out.push(r);
      }
      return out;
    }
  }
  lost.any = true;
  return mine;
}

export function mergeFile(file: string, base: string, mine: string, theirs: string): { text: string; overlapped: boolean } {
  if (file.endsWith('.json')) {
    try {
      let old: Json | undefined;
      try { old = JSON.parse(base) as Json; } catch { old = undefined; }
      const lost = { any: false };
      const merged = mergeValue(old, JSON.parse(mine) as Json, JSON.parse(theirs) as Json, lost);
      return { text: `${JSON.stringify(merged, null, 2)}\n`, overlapped: lost.any };
    } catch {
      return mergeText(base, mine, theirs);
    }
  }
  return mergeText(base, mine, theirs);
}
