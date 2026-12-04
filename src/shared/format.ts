import { convertFileSrc } from '@tauri-apps/api/core';
import { getT } from './i18n';

export const baseName = (p: string) => p.replace(/\/+$/, '').split('/').pop() || p;

export const timeAgo = (t: number) => {
  const tr = getT();
  const s = (Date.now() - t) / 1000;
  if (s < 60) return tr.time.justNow;
  if (s < 3600) return tr.time.minutes(Math.floor(s / 60));
  if (s < 86400) return tr.time.hours(Math.floor(s / 3600));
  if (s < 86400 * 7) return tr.time.days(Math.floor(s / 86400));
  return new Date(t).toLocaleDateString(tr.locale);
};

export const fmtSize = (n: number) => (n < 1024 ? `${n} B` : n < 1048576 ? `${(n / 1024).toFixed(0)} KB` : `${(n / 1048576).toFixed(1)} MB`);

export const toBase64 = async (blob: Blob) => {
  const buf = new Uint8Array(await blob.arrayBuffer());
  let s = '';
  for (let i = 0; i < buf.length; i += 0x8000) s += String.fromCharCode(...buf.subarray(i, i + 0x8000));
  return btoa(s);
};

export const isImagePath = (p: string) => /\.(png|jpe?g|gif|webp)$/i.test(p);

export const assetUrl = (p?: string | null) => (!p ? '' : p.startsWith('data:') || p.startsWith('http') ? p : convertFileSrc(p));

export const newLocalId = () => Math.random().toString(36).slice(2);
