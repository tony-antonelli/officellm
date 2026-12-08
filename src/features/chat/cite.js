const CITE = /^\[\[cite\|([^|\]\n]+)\|([^|\]\n]*)\|([^\]\n]+?)\]\]/;
const OPEN_TAIL = /\[\[cite\|[^\]\n]*\]?$/;

const esc = (s) => String(s ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
const baseName = (p) => String(p).trim().replace(/[`"']/g, '').split(/[\\/]/).pop() || p;
const stem = (n) => n.replace(/\.[a-z0-9]{1,5}$/i, '');

export const citeLabel = (src, loc) => {
  const name = stem(baseName(src));
  const short = name.length > 22 ? `${name.slice(0, 21)}…` : name;
  const at = String(loc || '').trim();
  return at ? `${short} · ${at}` : short;
};

const IN_ROW = /\[\[cite\|[^\]\n]*\]\]/g;
const tableSafe = (s) => s.replace(/^[ \t]*\|.*$/gm, (row) => row.replace(IN_ROW, (c) => c.replace(/(?<!\\)\|/g, '\\|')));

export const hideOpenCite = (s) => tableSafe(String(s || '').replace(OPEN_TAIL, ''));

export const citeExtension = {
  extensions: [
    {
      name: 'cite',
      level: 'inline',
      start(src) {
        const i = src.indexOf('[[cite|');
        return i < 0 ? undefined : i;
      },
      tokenizer(src) {
        const m = CITE.exec(src);
        if (!m) return undefined;
        return { type: 'cite', raw: m[0], src: m[1].trim(), loc: m[2].trim(), quote: m[3].trim() };
      },
      renderer(t) {
        return `<button type="button" class="cite" data-src="${esc(t.src)}" data-loc="${esc(t.loc)}" data-quote="${esc(t.quote)}" title="${esc(t.quote)}">${esc(citeLabel(t.src, t.loc))}</button>`;
      },
    },
  ],
};
