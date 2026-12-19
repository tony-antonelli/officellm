export type Assets = Record<string, string>;

const REFS = [/(\s(?:src|href|poster)=")([^"]*)(")/gi, /(url\(\s*["']?)([^"')]+)(["']?\s*\))/gi];
const FILE = /\.[a-z0-9]{1,5}$/i;

const isRelative = (u: string) => !!u && !/^(#|\/|data:|[a-z][a-z0-9+.-]*:)/i.test(u);

export const assetFile = (ref: string) => {
  const clean = ref.trim().replace(/^(\.\/)+/, '');
  return isRelative(clean) ? clean.replace(/[?#].*$/, '') : '';
};

export function assetRefs(texts: string[]): string[] {
  const found = new Set<string>();
  for (const text of texts) {
    for (const re of REFS) {
      for (const m of text.matchAll(re)) {
        const file = assetFile(m[2]);
        if (FILE.test(file)) found.add(file);
      }
    }
  }
  return [...found].sort();
}

export function rewriteRefs(text: string, to: (file: string, ref: string) => string) {
  return REFS.reduce((out, re) => out.replace(re, (_, a, ref, b) => {
    const file = assetFile(ref);
    return a + (file ? to(file, ref) : ref) + b;
  }), text);
}

const origins = new Map<string, string>();

export function rememberOrigin(url: string, file: string) {
  if (url.startsWith('blob:')) origins.set(url, file);
}

export const restoreOrigins = (html: string) =>
  origins.size ? html.replace(/blob:[^"')\s&]+/g, (url) => origins.get(url) ?? url) : html;

export const sameAssets = (a: Assets, b: Assets) => {
  const keys = Object.keys(a);
  return keys.length === Object.keys(b).length && keys.every((k) => a[k] === b[k]);
};
