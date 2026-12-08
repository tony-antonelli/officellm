import type { Item, Line, Media, Para, Rect, RGBA, Scene, Shadow } from './scene';
import { buildTiming, type Plan } from './timing';

export type MediaFile = { name: string; data: Uint8Array };
export type SlidePart = { xml: string; rels: { id: string; target: string }[]; media: MediaFile[] };

const EMU = 6350;
const SVG_EXT = '{96DAC541-7B7A-43D3-8B79-37D633B846F1}';
const NS = 'xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"';

const emu = (v: number) => Math.round(v * EMU);
const esc = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
const hex = (c: RGBA) => c.slice(0, 3).map((v) => Math.max(0, Math.min(255, Math.round(v))).toString(16).padStart(2, '0')).join('').toUpperCase();

function color(c: RGBA) {
  const a = Math.max(0, Math.min(1, c[3]));
  return `<a:srgbClr val="${hex(c)}">${a < 0.999 ? `<a:alpha val="${Math.round(a * 100000)}"/>` : ''}</a:srgbClr>`;
}

const solid = (c: RGBA) => `<a:solidFill>${color(c)}</a:solidFill>`;

function xfrm(r: Rect, rot = 0) {
  return `<a:xfrm${rot ? ` rot="${Math.round(rot * 60000)}"` : ''}><a:off x="${emu(r.x)}" y="${emu(r.y)}"/><a:ext cx="${Math.max(1, emu(r.w))}" cy="${Math.max(1, emu(r.h))}"/></a:xfrm>`;
}

function geom(prst: string, adj: number) {
  return `<a:prstGeom prst="${prst}"><a:avLst>${prst === 'roundRect' ? `<a:gd name="adj" fmla="val ${adj}"/>` : ''}</a:avLst></a:prstGeom>`;
}

function line(l: Line | null) {
  if (!l) return '<a:ln><a:noFill/></a:ln>';
  return `<a:ln w="${emu(l.width)}">${solid(l.color)}<a:prstDash val="${l.dash}"/></a:ln>`;
}

function shadow(s: Shadow | null) {
  if (!s) return '';
  const dist = Math.hypot(s.x, s.y);
  const dir = ((Math.atan2(s.y, s.x) * 180) / Math.PI + 360) % 360;
  return `<a:effectLst><a:outerShdw blurRad="${emu(s.blur)}" dist="${emu(dist)}" dir="${Math.round(dir * 60000)}" algn="ctr" rotWithShape="0">${color(s.color)}</a:outerShdw></a:effectLst>`;
}

function paragraph(p: Para, lang: string) {
  const ppr = `<a:pPr algn="${p.align}" marL="0" indent="0">${p.line ? `<a:lnSpc><a:spcPts val="${Math.round(p.line * 50)}"/></a:lnSpc>` : ''}<a:spcBef><a:spcPts val="0"/></a:spcBef><a:spcAft><a:spcPts val="0"/></a:spcAft><a:buNone/></a:pPr>`;
  let last = 1800;
  const runs = p.runs.map((r) => {
    if (r.br) return `<a:br><a:rPr lang="${lang}" sz="${Math.round(r.size * 50)}" dirty="0"/></a:br>`;
    last = Math.round(r.size * 50);
    const attrs = [`lang="${lang}"`, `sz="${last}"`, r.bold ? 'b="1"' : 'b="0"', r.italic ? 'i="1"' : 'i="0"', r.underline ? 'u="sng"' : '', r.strike ? 'strike="sngStrike"' : '', r.spacing ? `spc="${Math.round(r.spacing * 50)}"` : '', r.baseline ? `baseline="${r.baseline}"` : '', 'dirty="0"'].filter(Boolean).join(' ');
    const face = esc(r.font);
    return `<a:r><a:rPr ${attrs}>${solid(r.color)}<a:latin typeface="${face}"/><a:ea typeface="${face}"/><a:cs typeface="${face}"/></a:rPr><a:t>${esc(r.text)}</a:t></a:r>`;
  }).join('');
  return `<a:p>${ppr}${runs}<a:endParaRPr lang="${lang}" sz="${last}" dirty="0"/></a:p>`;
}

class Writer {
  id = 1;
  slide: number;
  lang: string;
  rels: { id: string; target: string }[] = [];
  media: MediaFile[] = [];

  constructor(slide: number, lang: string) {
    this.slide = slide;
    this.lang = lang;
  }

  next() { this.id += 1; return this.id; }

  addMedia(m: Media) {
    const n = this.media.length + 1;
    const put = (ext: string, data: Uint8Array) => {
      const name = `ol-${this.slide}-${n}-${this.rels.length + 1}.${ext}`;
      const id = `rIdOl${this.rels.length + 1}`;
      this.media.push({ name, data });
      this.rels.push({ id, target: `../media/${name}` });
      return id;
    };
    if (m.ext === 'svg') {
      const png = put('png', m.png ?? new Uint8Array());
      const svg = put('svg', m.data);
      return { embed: png, svg };
    }
    return { embed: put(m.ext, m.data), svg: '' };
  }

  blip(m: Media, alpha = 1) {
    const { embed, svg } = this.addMedia(m);
    const fix = alpha < 0.999 ? `<a:alphaModFix amt="${Math.round(alpha * 100000)}"/>` : '';
    const ext = svg ? `<a:extLst><a:ext uri="${SVG_EXT}"><asvg:svgBlip xmlns:asvg="http://schemas.microsoft.com/office/drawing/2016/SVG/main" r:embed="${svg}"/></a:ext></a:extLst>` : '';
    return `<a:blip r:embed="${embed}">${fix}${ext}</a:blip>`;
  }

  item(it: Item): { xml: string; id: number; rect: Rect; text: boolean } {
    const id = this.next();
    if (it.kind === 'shape') {
      const xml = `<p:sp><p:nvSpPr><p:cNvPr id="${id}" name="Shape ${id}"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr><p:spPr>${xfrm(it.rect, it.rot)}${geom(it.geom.prst, it.geom.adj)}${it.fill ? solid(it.fill) : '<a:noFill/>'}${line(it.line)}${shadow(it.shadow)}</p:spPr><p:txBody><a:bodyPr rtlCol="0" anchor="ctr"/><a:lstStyle/><a:p><a:endParaRPr lang="${this.lang}" dirty="0"/></a:p></p:txBody></p:sp>`;
      return { xml, id, rect: it.rect, text: false };
    }
    if (it.kind === 'text') {
      const body = `<p:txBody><a:bodyPr wrap="square" lIns="0" tIns="0" rIns="0" bIns="0" rtlCol="0" anchor="t"><a:noAutofit/></a:bodyPr><a:lstStyle/>${paragraph(it.para, this.lang)}</p:txBody>`;
      const xml = `<p:sp><p:nvSpPr><p:cNvPr id="${id}" name="Text ${id}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr>${xfrm(it.rect, it.rot)}${geom('rect', 0)}<a:noFill/></p:spPr>${body}</p:sp>`;
      return { xml, id, rect: it.rect, text: true };
    }
    const crop = it.crop ? `<a:srcRect l="${Math.round(it.crop.l * 100000)}" t="${Math.round(it.crop.t * 100000)}" r="${Math.round(it.crop.r * 100000)}" b="${Math.round(it.crop.b * 100000)}"/>` : '';
    const xml = `<p:pic><p:nvPicPr><p:cNvPr id="${id}" name="Picture ${id}"/><p:cNvPicPr><a:picLocks noChangeAspect="1"/></p:cNvPicPr><p:nvPr/></p:nvPicPr><p:blipFill>${this.blip(it.media, it.alpha)}${crop}<a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr>${xfrm(it.rect, it.rot)}${geom(it.geom.prst, it.geom.adj)}${shadow(it.shadow)}</p:spPr></p:pic>`;
    return { xml, id, rect: it.rect, text: false };
  }

  group(parts: { xml: string; rect: Rect }[]) {
    const id = this.next();
    const l = Math.min(...parts.map((p) => p.rect.x));
    const t = Math.min(...parts.map((p) => p.rect.y));
    const r = Math.max(...parts.map((p) => p.rect.x + p.rect.w));
    const b = Math.max(...parts.map((p) => p.rect.y + p.rect.h));
    const box = `<a:off x="${emu(l)}" y="${emu(t)}"/><a:ext cx="${Math.max(1, emu(r - l))}" cy="${Math.max(1, emu(b - t))}"/>`;
    const xml = `<p:grpSp><p:nvGrpSpPr><p:cNvPr id="${id}" name="Group ${id}"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm>${box}<a:chOff x="${emu(l)}" y="${emu(t)}"/><a:chExt cx="${Math.max(1, emu(r - l))}" cy="${Math.max(1, emu(b - t))}"/></a:xfrm></p:grpSpPr>${parts.map((p) => p.xml).join('')}</p:grpSp>`;
    return { xml, id };
  }
}

const TRANSITION: Record<string, string> = {
  fade: '<p:transition spd="med"><p:fade/></p:transition>',
  slide: '<p:transition spd="med"><p:push dir="u"/></p:transition>',
  push: '<p:transition spd="med"><p:push dir="u"/></p:transition>',
  zoom: '<p:transition spd="med"><p:zoom/></p:transition>',
  wipe: '<p:transition spd="med"><p:wipe/></p:transition>',
  none: '',
};

export type OwnerCue = { owner: number; cue: Omit<Plan['auto'][number], 'target' | 'text'> };
export type OwnerPlan = { auto: OwnerCue[]; steps: OwnerCue[][] };

export function slidePart(scene: Scene, plan: OwnerPlan, transition: string, index: number, lang: string): SlidePart {
  const w = new Writer(index, lang);
  let bg = '';
  if (scene.backgroundMedia) bg = `<p:bg><p:bgPr><a:blipFill dpi="0" rotWithShape="1">${w.blip(scene.backgroundMedia)}<a:srcRect/><a:stretch><a:fillRect/></a:stretch></a:blipFill><a:effectLst/></p:bgPr></p:bg>`;
  else if (scene.background) bg = `<p:bg><p:bgPr>${solid([...scene.background.slice(0, 3), 1] as RGBA)}<a:effectLst/></p:bgPr></p:bg>`;

  const order: (number | Item)[] = [];
  const byOwner = new Map<number, Item[]>();
  for (const it of scene.items) {
    if (it.owner < 0) { order.push(it); continue; }
    if (!byOwner.has(it.owner)) { byOwner.set(it.owner, []); order.push(it.owner); }
    byOwner.get(it.owner)!.push(it);
  }
  const targets = new Map<number, { id: number; text: boolean }>();
  const tree = order.map((u) => {
    if (typeof u !== 'number') return w.item(u).xml;
    const parts = byOwner.get(u)!.map((it) => w.item(it));
    if (parts.length === 1) { targets.set(u, { id: parts[0].id, text: parts[0].text }); return parts[0].xml; }
    const g = w.group(parts);
    targets.set(u, { id: g.id, text: false });
    return g.xml;
  }).join('');

  const cue = (c: OwnerCue) => {
    const t = targets.get(c.owner);
    return t ? [{ ...c.cue, target: t.id, text: t.text }] : [];
  };
  const timing = buildTiming({ auto: plan.auto.flatMap(cue), steps: plan.steps.map((s) => s.flatMap(cue)) });
  const spTree = `<p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>${tree}</p:spTree>`;
  const xml = `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>\n<p:sld ${NS}><p:cSld>${bg}${spTree}</p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>${TRANSITION[transition] ?? TRANSITION.fade}${timing}</p:sld>`;
  return { xml, rels: w.rels, media: w.media };
}
