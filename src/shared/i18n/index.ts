import { getSettings, useSettings, type Lang } from '../settings';
import { en } from './en';
import { vi, type Dict } from './vi';

const DICTS: Record<Lang, Dict> = { vi, en };

export const getT = (): Dict => DICTS[getSettings().lang];

export const useT = (): Dict => DICTS[useSettings().lang];

export type { Dict };
