import type { ReactNode } from 'react';
import { IDoc, ISheet, ISlides } from '../../shared/ui/Icons';

export type DocKind = { id: 'docs' | 'slides' | 'sheets'; name: string; art: string; icon: ReactNode; ready: boolean };

export const DOC_KINDS: DocKind[] = [
  { id: 'docs', name: 'Docs', art: 'docs', icon: <IDoc size={30} />, ready: true },
  { id: 'slides', name: 'Slides', art: 'slides', icon: <ISlides size={30} />, ready: true },
  { id: 'sheets', name: 'Sheets', art: 'sheet', icon: <ISheet size={30} />, ready: false },
];
