import type { ReactNode } from 'react';
import { IDoc, IPlay, ISheet, ISlides } from '../../shared/ui/Icons';
import '../reels/reels.css';
import '../sheets/sheets.css';

export type DocKind = { id: 'docs' | 'slides' | 'reels' | 'sheets'; name: string; art: string; icon: ReactNode; ready: boolean };

export const DOC_KINDS: DocKind[] = [
  { id: 'docs', name: 'Docs', art: 'docs', icon: <IDoc size={30} />, ready: true },
  { id: 'slides', name: 'Slides', art: 'slides', icon: <ISlides size={30} />, ready: true },
  { id: 'reels', name: 'Reels', art: 'reels', icon: <IPlay size={30} />, ready: true },
  { id: 'sheets', name: 'Sheets', art: 'sheet', icon: <ISheet size={30} />, ready: true },
];
