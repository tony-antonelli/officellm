import katex from 'katex';
import 'katex/dist/katex.min.css';

const render = (tex, display) => {
  try {
    return katex.renderToString(tex, { displayMode: display, throwOnError: false, strict: 'ignore', output: 'htmlAndMathml' });
  } catch {
    return `<code>${tex.replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]))}</code>`;
  }
};

const BLOCK = /^(?:\$\$([\s\S]+?)\$\$|\\\[([\s\S]+?)\\\])[ \t]*(?:\n|$)/;
const INLINE = /^(?:\$\$([\s\S]+?)\$\$|\\\[([\s\S]+?)\\\]|\\\(([\s\S]+?)\\\)|\$(?![\s$])((?:\\.|[^\\$\n])+?)(?<!\s)\$(?!\d))/;

export const mathExtension = {
  extensions: [
    {
      name: 'mathBlock',
      level: 'block',
      start(src) {
        const i = src.search(/\$\$|\\\[/);
        return i < 0 ? undefined : i;
      },
      tokenizer(src) {
        const m = BLOCK.exec(src);
        if (!m) return undefined;
        return { type: 'mathBlock', raw: m[0], text: (m[1] ?? m[2]).trim() };
      },
      renderer(token) {
        return `<div class="math-block">${render(token.text, true)}</div>`;
      },
    },
    {
      name: 'mathInline',
      level: 'inline',
      start(src) {
        const i = src.search(/\$|\\[([]/);
        return i < 0 ? undefined : i;
      },
      tokenizer(src) {
        const m = INLINE.exec(src);
        if (!m) return undefined;
        const display = m[1] !== undefined || m[2] !== undefined;
        return { type: 'mathInline', raw: m[0], text: (m[1] ?? m[2] ?? m[3] ?? m[4]).trim(), display };
      },
      renderer(token) {
        return token.display ? `<span class="math-display">${render(token.text, true)}</span>` : render(token.text, false);
      },
    },
  ],
};
