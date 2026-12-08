import type { Anim, Track } from './motion';

export type Cue = { target: number; anim: Anim; tracks: Track[]; text: boolean };
export type Plan = { auto: Cue[]; steps: Cue[][] };

const W = 1920;
const H = 1080;
const SIDE_SUB: Record<string, number> = { top: 1, right: 2, bottom: 4, left: 8 };
const WIPE: Record<string, string> = { left: 'left', right: 'right', top: 'up', bottom: 'down' };

function preset(a: Anim): [number, number] {
  switch (a.effect) {
    case 'appear': return [1, 0];
    case 'fade': return [10, 0];
    case 'float-in': return [42, 0];
    case 'fly-in': return [2, SIDE_SUB[a.from] ?? 4];
    case 'zoom': return [53, 16];
    case 'wipe': return [22, SIDE_SUB[a.from] ?? 8];
    default: return [1, 0];
  }
}

class Ids {
  n = 0;
  next() { this.n += 1; return this.n; }
}

const fmt = (v: number) => {
  const s = Math.abs(v).toFixed(5).replace(/0+$/, '').replace(/\.$/, '');
  return v < 0 ? `-${s}` : `+${s}`;
};

function behaviors(ids: Ids, spid: number, cue: Cue) {
  const tg = `<p:tgtEl><p:spTgt spid="${spid}"/></p:tgtEl>`;
  const dur = Math.max(1, Math.round(cue.anim.dur));
  const timing = (ease: string) => `dur="${dur}"${ease === 'decel' ? ' decel="100000"' : ''} fill="hold"`;
  const anim = (attr: string, from: string, to: string, ease: string) =>
    `<p:anim calcMode="lin" valueType="num"><p:cBhvr additive="base"><p:cTn id="${ids.next()}" ${timing(ease)}/>${tg}<p:attrNameLst><p:attrName>${attr}</p:attrName></p:attrNameLst></p:cBhvr><p:tavLst><p:tav tm="0"><p:val><p:strVal val="${from}"/></p:val></p:tav><p:tav tm="100000"><p:val><p:strVal val="${to}"/></p:val></p:tav></p:tavLst></p:anim>`;
  return cue.tracks.map((t) => {
    switch (t.prop) {
      case 'visible':
        return `<p:set><p:cBhvr><p:cTn id="${ids.next()}" dur="1" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst></p:cTn>${tg}<p:attrNameLst><p:attrName>style.visibility</p:attrName></p:attrNameLst></p:cBhvr><p:to><p:strVal val="visible"/></p:to></p:set>`;
      case 'opacity':
        return `<p:animEffect transition="in" filter="fade"><p:cBhvr><p:cTn id="${ids.next()}" ${timing(t.ease)}/>${tg}</p:cBhvr></p:animEffect>`;
      case 'wipe':
        return `<p:animEffect transition="in" filter="wipe(${WIPE[t.from] ?? 'left'})"><p:cBhvr><p:cTn id="${ids.next()}" ${timing(t.ease)}/>${tg}</p:cBhvr></p:animEffect>`;
      case 'x':
        return anim('ppt_x', `#ppt_x${fmt(t.from / W)}`, '#ppt_x', t.ease);
      case 'y':
        return anim('ppt_y', `#ppt_y${fmt(t.from / H)}`, '#ppt_y', t.ease);
      case 'scale': {
        const s = (a: string) => (t.from === 0 ? '0' : `#${a}*${t.from}`);
        return anim('ppt_w', s('ppt_w'), '#ppt_w', t.ease) + anim('ppt_h', s('ppt_h'), '#ppt_h', t.ease);
      }
      default:
        return '';
    }
  }).join('');
}

function effect(ids: Ids, cue: Cue, node: 'clickEffect' | 'withEffect') {
  const [id, sub] = preset(cue.anim);
  const own = ids.next();
  return `<p:par><p:cTn id="${own}" presetID="${id}" presetClass="entr" presetSubtype="${sub}" fill="hold"${cue.text ? ' grpId="0"' : ''} nodeType="${node}"><p:stCondLst><p:cond delay="${Math.round(cue.anim.delay)}"/></p:stCondLst><p:childTnLst>${behaviors(ids, cue.target, cue)}</p:childTnLst></p:cTn></p:par>`;
}

function group(ids: Ids, cues: Cue[], onBegin: boolean) {
  const live = cues.filter((c) => c.tracks.length);
  if (!live.length) return '';
  const outer = ids.next();
  const inner = ids.next();
  const effects = live.map((c, i) => effect(ids, c, i === 0 && !onBegin ? 'clickEffect' : 'withEffect')).join('');
  const start = onBegin ? '<p:cond delay="indefinite"/><p:cond evt="onBegin" delay="0"><p:tn val="2"/></p:cond>' : '<p:cond delay="indefinite"/>';
  return `<p:par><p:cTn id="${outer}" fill="hold"><p:stCondLst>${start}</p:stCondLst><p:childTnLst><p:par><p:cTn id="${inner}" fill="hold"><p:stCondLst><p:cond delay="0"/></p:stCondLst><p:childTnLst>${effects}</p:childTnLst></p:cTn></p:par></p:childTnLst></p:cTn></p:par>`;
}

export function buildTiming(plan: Plan) {
  const ids = new Ids();
  const root = ids.next();
  const seq = ids.next();
  const groups = [group(ids, plan.auto, true), ...plan.steps.map((s) => group(ids, s, false))].join('');
  if (!groups) return '';
  const all = [...plan.auto, ...plan.steps.flat()].filter((c) => c.tracks.length);
  const bld = [...new Map(all.filter((c) => c.text).map((c) => [c.target, c])).keys()].map((s) => `<p:bldP spid="${s}" grpId="0" animBg="1"/>`).join('');
  return `<p:timing><p:tnLst><p:par><p:cTn id="${root}" dur="indefinite" restart="never" nodeType="tmRoot"><p:childTnLst><p:seq concurrent="1" nextAc="seek"><p:cTn id="${seq}" dur="indefinite" nodeType="mainSeq"><p:childTnLst>${groups}</p:childTnLst></p:cTn><p:prevCondLst><p:cond evt="onPrev" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:prevCondLst><p:nextCondLst><p:cond evt="onNext" delay="0"><p:tgtEl><p:sldTgt/></p:tgtEl></p:cond></p:nextCondLst></p:seq></p:childTnLst></p:cTn></p:par></p:tnLst>${bld ? `<p:bldLst>${bld}</p:bldLst>` : ''}</p:timing>`;
}
