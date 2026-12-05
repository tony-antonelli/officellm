import { emit } from '@tauri-apps/api/event';
import { ask, message, save } from '@tauri-apps/plugin-dialog';
import { packagesApi, projectsApi } from '../../shared/api/client';
import type { Dict } from '../../shared/i18n';
import { renderThumbnail } from '../pdf/thumbs';
import { fileName, openPackage } from './openPackage';

export async function saveAsPackage(path: string, name: string, t: Dict) {
  const p = t.packages;
  const parent = await projectsApi.defaultParentDir().catch(() => '');
  const dest = await save({
    title: p.saveTitle,
    defaultPath: parent ? `${parent}/${name}.oflm` : `${name}.oflm`,
    filters: [{ name: p.fileType, extensions: ['oflm'] }],
  });
  if (!dest) return;
  try {
    const url = await renderThumbnail(path, 480);
    await packagesApi.export(path, dest, url ? url.slice(url.indexOf(',') + 1) : null);
    const go = await ask(p.openSaved(fileName(dest)), { title: 'OfficeLLM', kind: 'info' });
    if (!go) return;
    const work = await openPackage(dest, t);
    if (work) await emit('app-action', { type: 'open', path: work });
  } catch (e) {
    await message(String(e), { title: p.errorTitle, kind: 'error' });
  }
}
