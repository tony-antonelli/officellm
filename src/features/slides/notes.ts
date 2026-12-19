const ASIDE = /<aside\b[^>]*class="[^"]*\bnotes\b[^"]*"[^>]*>([\s\S]*?)<\/aside>/i;
const OPEN = '<aside class="notes">';

const decode = (s: string) => new DOMParser().parseFromString(s, 'text/html').documentElement.textContent ?? '';
const encode = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');

export function readNotes(html: string) {
  const inner = html.match(ASIDE)?.[1] ?? '';
  return inner
    .replace(/\s+/g, ' ')
    .replace(/<br\b[^>]*>|<\/(?:p|div|li|h[1-6])>/gi, '\n')
    .split('\n')
    .map((line) => decode(line.replace(/<[^>]+>/g, '')).replace(/\s+/g, ' ').trim())
    .join('\n')
    .trim();
}

export function writeNotes(html: string, text: string) {
  const lines = text.replace(/\r/g, '').split('\n').map((l) => l.trimEnd()).join('\n').trim().split('\n').map(encode);
  const body = lines.length > 1 ? `\n${lines.map((l) => `    <p>${l}</p>`).join('\n')}\n  ` : lines[0];
  if (ASIDE.test(html)) {
    if (!body) return html.replace(new RegExp(`[ \\t]*${ASIDE.source}[ \\t]*\\n?`, 'i'), '');
    return html.replace(ASIDE, (all, inner: string) => `${all.slice(0, all.indexOf('>') + 1)}${body}${all.slice(all.indexOf('>') + 1 + inner.length)}`);
  }
  if (!body) return html;
  const end = html.toLowerCase().lastIndexOf('</section>');
  const aside = `  ${OPEN}${body}</aside>\n`;
  if (end < 0) return `${html.replace(/\s*$/, '')}\n${aside}`;
  const before = html.slice(0, end);
  return `${before}${before.endsWith('\n') ? '' : '\n'}${aside}${html.slice(end)}`;
}

export const hideNotes = (html: string) =>
  html.replace(ASIDE, (all, inner: string) => all.slice(0, all.indexOf('>') + 1) + all.slice(all.indexOf('>') + 1 + inner.length));
