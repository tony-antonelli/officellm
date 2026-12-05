import { ask, open } from '@tauri-apps/plugin-dialog';
import { packagesApi } from '../../shared/api/client';
import type { Dict } from '../../shared/i18n';

export async function openPackage(source: string, t: Dict): Promise<string | null> {
  const first = await packagesApi.open(source);
  if (first.status === 'ready') return first.path;
  const go = await ask(t.packages.locked(first.holder), { title: 'OfficeLLM', kind: 'warning' });
  if (!go) return null;
  const again = await packagesApi.open(source, true);
  return again.status === 'ready' ? again.path : null;
}

export async function pickPackage(t: Dict): Promise<string | null> {
  const file = await open({ title: t.packages.openTitle, filters: [{ name: t.packages.fileType, extensions: ['oflm'] }] });
  if (!file || Array.isArray(file)) return null;
  return openPackage(file, t);
}

export const fileName = (p: string) => p.split(/[\\/]/).pop() || p;
