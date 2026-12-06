import { devApi } from './api/client';

const describe = (v: unknown) => {
  if (v instanceof Error) return { message: v.message || v.name, detail: v.stack ?? '' };
  if (typeof v === 'string') return { message: v, detail: '' };
  try { return { message: JSON.stringify(v), detail: '' }; } catch { return { message: String(v), detail: '' }; }
};

export function reportErrors() {
  window.addEventListener('error', (e) => {
    const d = describe(e.error ?? e.message);
    const where = e.filename ? `${e.filename}:${e.lineno}:${e.colno}` : '';
    void devApi.report('ui', d.message, [where, d.detail].filter(Boolean).join('\n')).catch(() => {});
  });
  window.addEventListener('unhandledrejection', (e) => {
    const d = describe(e.reason);
    void devApi.report('ui.promise', d.message, d.detail).catch(() => {});
  });
}
