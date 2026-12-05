import { hoverTooltip } from '@codemirror/view';
import { timeAgo } from '../../shared/format';
import { getT } from '../../shared/i18n';
import { tint, type Face } from '../../shared/people';
import type { BlameRange } from '../../shared/types';

export type BlameSource = {
  ranges: () => BlameRange[];
  faces: () => Record<string, Face>;
  fresh: () => boolean;
};

const el = (tag: string, cls: string, text?: string) => {
  const e = document.createElement(tag);
  e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
};

function card(r: BlameRange, faces: Record<string, Face>) {
  const t = getT().collab;
  const local = r.version === null;
  const face = r.author ? faces[r.author.id] : undefined;
  const name = local ? t.you : r.author?.name || t.someone;
  const root = el('div', 'blame-tip');
  const avatar = face?.avatarUrl ? document.createElement('img') : el('span', 'blame-face', (name[0] || '?').toUpperCase());
  avatar.classList.add('blame-face');
  if (avatar instanceof HTMLImageElement) avatar.src = face!.avatarUrl!;
  else avatar.style.background = tint(r.author?.id || name);
  const body = el('div', 'blame-body');
  body.append(el('b', '', name));
  const when = el('span', 'blame-when', local ? `${t.unsynced} · ${timeAgo(r.at)}` : timeAgo(r.at));
  when.title = new Date(r.at).toLocaleString(getT().locale);
  body.append(when, el('span', 'blame-lines', t.lines(r.start, r.end)));
  root.append(avatar, body);
  return root;
}

export function blameTooltip(src: BlameSource) {
  return hoverTooltip((view, pos) => {
    if (!src.fresh()) return null;
    const line = view.state.doc.lineAt(pos);
    const r = src.ranges().find((x) => x.start <= line.number && line.number <= x.end);
    if (!r) return null;
    return { pos: line.from, end: line.to, above: true, create: () => ({ dom: card(r, src.faces()) }) };
  }, { hoverTime: 450 });
}
