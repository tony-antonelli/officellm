export type Kind = 'fade' | 'rise' | 'zoom' | 'pop' | 'slide-left' | 'slide-right' | 'draw' | 'none';
export type Item = { tag: number; kind: Kind; dur: number; delay: number };
export type Plan = { auto: Item[]; steps: Item[][] };

const KINDS = new Set<Kind>(['fade', 'rise', 'zoom', 'pop', 'slide-left', 'slide-right', 'draw', 'none']);
export const TAG_BASE = 90000;
const RISE = (48 / 1080).toFixed(4);
const SHIFT = (120 / 1920).toFixed(4);

export const kindOf = (v: string | null): Kind => (v && KINDS.has(v as Kind) ? (v as Kind) : 'fade');

const PRESETS: Record<Kind, [number, number]> = {
  fade: [10, 0],
  rise: [42, 0],
  zoom: [53, 16],
  pop: [53, 16],
  'slide-left': [2, 2],
  'slide-right': [2, 8],
  draw: [22, 8],
  none: [1, 0],
};

export function targetsOf(xml: string): Map<number, number[]> {
  const out = new Map<number, number[]>();
  const chunks = xml.split('presetID="').slice(1);
  for (const c of chunks) {
    const spid = Number(c.match(/spid="(\d+)"/)?.[1]);
    const tag = [...c.matchAll(/dur="(\d+)"/g)].map((m) => Number(m[1])).find((d) => d >= TAG_BASE);
    if (!spid || tag === undefined) continue;
    const list = out.get(tag - TAG_BASE) ?? [];
    if (!list.includes(spid)) list.push(spid);
    out.set(tag - TAG_BASE, list);
  }
  return out;
}

class Ids {
  n = 0;
  next() { this.n += 1; return this.n; }
}

const target = (spid: number) => `<p:tgtEl><p:spTgt spid="${spid}"/></p:tgtEl>`;

function behaviors(ids: Ids, spid: number, kind: Kind, dur: number) {
  const tg = target(spid);
  const show = `<p:set><p:cBhvr><p:cTn id="${ids.next()}" dur="1" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst></p:cTn>${tg}<p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val="visible"/></p:to></p:set>`;
  if (kind === 'none') return show;
  const fade = (filter = 'fade') => `<p:animEffect transition="in" filter="${filter}"><p:cBhvr><p:cTn id="${ids.next()}" dur="${dur}"/>${tg}</p:cBhvr></p:animEffect>`;
  const move = (attr: string, from: string, to: string) =>
    `<p:anim calcMode="lin" valueType="num"><p:cBhvr additive="base"><p:cTn id="${ids.next()}" dur="${dur}" decel="100000" fill="hold"/>${tg}<p:attrNameLst><p:attrName>${attr}</p:attrName></p:attrNameLst></p:cBhvr><p:tavLst><p:tav tm="0"><p:val><p:strVal val="${from}"/></p:val></p:tav><p:tav tm="100000"><p:val><p:strVal val="${to}"/></p:val></p:tav></p:tavLst></p:anim>`;
  const scale = (attr: string, from: number, over?: number) => {
    const keys = over
      ? `<p:tav tm="0"><p:val><p:strVal val="#${attr}*${from}"/></p:val></p:tav><p:tav tm="70000"><p:val><p:strVal val="#${attr}*${over}"/></p:val></p:tav><p:tav tm="100000"><p:val><p:strVal val="#${attr}"/></p:val></p:tav>`
      : `<p:tav tm="0"><p:val><p:strVal val="#${attr}*${from}"/></p:val></p:tav><p:tav tm="100000"><p:val><p:strVal val="#${attr}"/></p:val></p:tav>`;
    return `<p:anim calcMode="lin" valueType="num"><p:cBhvr><p:cTn id="${ids.next()}" dur="${dur}"${over ? '' : ' decel="100000"'} fill="hold"/>${tg}<p:attrNameLst><p:attrName>${attr}</p:attrName></p:attrNameLst></p:cBhvr><p:tavLst>${keys}</p:tavLst></p:anim>`;
  };
  switch (kind) {
    case 'rise': return show + fade() + move('ppt_y', `#ppt_y+${RISE}`, '#ppt_y');
    case 'zoom': return show + fade() + scale('ppt_w', 0.86) + scale('ppt_h', 0.86);
    case 'pop': return show + fade() + scale('ppt_w', 0.6, 1.06) + scale('ppt_h', 0.6, 1.06);
    case 'slide-left': return show + fade() + move('ppt_x', `#ppt_x+${SHIFT}`, '#ppt_x');
    case 'slide-right': return show + fade() + move('ppt_x', `#ppt_x-${SHIFT}`, '#ppt_x');
    case 'draw': return show + fade('wipe(left)');
    default: return show + fade();
  }
}

function effect(ids: Ids, spid: number, item: Item, node: 'clickEffect' | 'withEffect') {
  const [preset, sub] = PRESETS[item.kind];
  const id = ids.next();
  return `<p:par><p:cTn id="${id}" presetID="${preset}" presetClass="entr" presetSubtype="${sub}" fill="hold" grpId="0" nodeType="${node}"><p:stCondLst><p:cond delay="${item.delay}"/></p:stCondLst><p:childTnLst>${behaviors(ids, spid, item.kind, item.dur)}</p:childTnLst></p:cTn></p:par>`;
}

function group(ids: Ids, items: Item[], spids: Map<number, number[]>, onBegin: boolean) {
  const shapes = items.flatMap((it) => (spids.get(it.tag) ?? []).map((spid) => ({ it, spid })));
  if (!shapes.length) return '';
  const outer = ids.next();
  const inner = ids.next();
  const effects = shapes.map(({ it, spid }, i) => effect(ids, spid, it, i === 0 && !onBegin ? 'clickEffect' : 'withEffect')).join('');
  const start = onBegin ? '<p:cond delay="indefinite"/><p:cond evt="onBegin" delay="0"><p:tn val="2"/></p:cond>' : '<p:cond delay="indefinite"/>';
  return `<p:par><p:cTn id="${outer}" fill="hold"><p:stCondLst>${start}</p:stCondLst><p:childTnLst><p:par><p:cTn id="${inner}" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst>${effects}</p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par>`;
}

export function buildTiming(plan: Plan, spids: Map<number, number[]>, textShapes: Set<number>) {
  const ids = new Ids();
  const root = ids.next();
  const seq = ids.next();
  const groups = [group(ids, plan.auto, spids, true), ...plan.steps.map((s) => group(ids, s, spids, false))].join('');
  if (!groups) return '';
  const used = [...new Set([...plan.auto, ...plan.steps.flat()].flatMap((it) => spids.get(it.tag) ?? []))];
  const bld = used.filter((s) => textShapes.has(s)).map((s) => `<p:bldP spid="${s}" grpId="0" animBg="1"/>`).join('');
  return `<p:timing><p:tnLst><p:par><p:cTn id="${root}" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst><p:seq concurrent="1" nextAc="seek"><p:cTn id="${seq}" dur="indefinite" nodeType="mainSeq"><p:childTnLst>${groups}</p:childTnLst></p:cTn><p:prevCondLst><p:cond evt="onPrev" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:prevCondLst><p:nextCondLst><p:cond evt="onNext" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:nextCondLst></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst>${bld ? `<p:bldLst>${bld}</p:bldLst>` : ''}</p:timing>`;
}

export function textShapesOf(xml: string) {
  return new Set([...xml.matchAll(/<p:sp>[\s\S]*?<\/p:sp>/g)]
    .filter((m) => m[0].includes('<p:txBody>') && /<a:t>[^<]/.test(m[0]))
    .map((m) => Number(m[0].match(/cNvPr id="(\d+)"/)?.[1]))
    .filter(Boolean));
}

export function retime(xml: string, plan: Plan) {
  const spids = targetsOf(xml);
  const timing = buildTiming(plan, spids, textShapesOf(xml));
  const start = xml.indexOf('<p:timing');
  const end = xml.indexOf('</p:timing>');
  if (start < 0 || end < 0) return xml;
  return xml.slice(0, start) + timing + xml.slice(end + '</p:timing>'.length);
}
