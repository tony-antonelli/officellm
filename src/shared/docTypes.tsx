import { useEffect, useState, type ReactNode } from 'react';
import { projectsApi } from './api/client';
import type { Lang } from './settings';
import type { DocType, Manifest } from './types';
import { IDoc, IFiles, IPen, ISheet, ISlides, ITruth, IUsers } from './ui/Icons';

let cache: DocType[] | null = null;
let pending: Promise<DocType[]> | null = null;

export function loadDocTypes(): Promise<DocType[]> {
  if (cache) return Promise.resolve(cache);
  pending ??= projectsApi.docTypes().then((l) => { cache = l; return l; }).finally(() => { pending = null; });
  return pending;
}

export function useDocTypes(): DocType[] {
  const [list, setList] = useState<DocType[]>(cache ?? []);
  useEffect(() => { loadDocTypes().then(setList).catch(() => {}); }, []);
  return list;
}

export const docLabel = (d: DocType | undefined, lang: Lang, id = '') => (d ? d.label[lang] || d.label.en || d.id : id);
export const docHint = (d: DocType, lang: Lang) => d.hint[lang] || d.hint.en || '';

const ICONS: Record<string, (size: number) => ReactNode> = {
  thesis: (s) => <IDoc size={s} />,
  report: (s) => <IFiles size={s} />,
  paper: (s) => <ITruth size={s} />,
  essay: (s) => <IPen size={s} />,
  defense: (s) => <ISlides size={s} />,
  talk: (s) => <IUsers size={s} />,
};

export const docIcon = (d: DocType, size = 16) => (ICONS[d.id] ?? ((s: number) => (d.kind === 'slides' ? <ISlides size={s} /> : d.kind === 'sheets' ? <ISheet size={s} /> : <IDoc size={s} />)))(size);

export function projectDocTypes(m: Pick<Manifest, 'kind' | 'docTypes'>, all: DocType[]): string[] {
  if (m.docTypes?.length) return m.docTypes;
  const kind = m.kind === 'slides' || m.kind === 'sheets' ? m.kind : 'docs';
  return all.filter((d) => d.kind === kind).map((d) => d.id);
}

export const fitsDocTypes = (tags: string[] | undefined, wanted: string[]) =>
  !tags?.length || !wanted.length || tags.some((t) => wanted.includes(t));
