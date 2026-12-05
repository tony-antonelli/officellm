import { autocompletion, type Completion, type CompletionContext, type CompletionResult } from '@codemirror/autocomplete';
import { HighlightStyle, StreamLanguage, syntaxHighlighting } from '@codemirror/language';
import { stex } from '@codemirror/legacy-modes/mode/stex';
import { tags } from '@lezer/highlight';
import type { SourceFile } from '../../shared/types';

export type ProjectIndex = { labels: string[]; cites: { key: string; info: string }[]; files: string[] };

export type Heading = { level: number; title: string; line: number };

const SECTION_LEVEL: Record<string, number> = { part: 0, chapter: 1, section: 2, subsection: 3, subsubsection: 4 };

export const latexLanguage = StreamLanguage.define(stex);

export const latexBrackets = latexLanguage.data.of({ closeBrackets: { brackets: ['(', '[', '{'] } });

export const latexHighlight = syntaxHighlighting(HighlightStyle.define([
  { tag: tags.tagName, color: 'var(--accent)' },
  { tag: tags.keyword, color: 'var(--syn-keyword)', fontWeight: '500' },
  { tag: tags.atom, color: 'var(--ok)' },
  { tag: tags.string, color: 'var(--ok)' },
  { tag: tags.number, color: 'var(--warn)' },
  { tag: tags.standard(tags.variableName), color: 'var(--warn)' },
  { tag: tags.comment, color: 'var(--faint)', fontStyle: 'italic' },
  { tag: tags.bracket, color: 'var(--muted)' },
  { tag: tags.invalid, color: 'var(--err)' },
]));

export function buildIndex(files: SourceFile[]): ProjectIndex {
  const labels = new Set<string>();
  const cites = new Map<string, string>();
  for (const f of files) {
    if (f.file.endsWith('.bib')) {
      for (const m of f.text.matchAll(/@(\w+)\s*\{\s*([^,\s]+)\s*,([\s\S]*?)(?=\n\s*@|$)/g)) {
        if (m[1].toLowerCase() === 'comment' || m[1].toLowerCase() === 'string') continue;
        const title = m[3].match(/title\s*=\s*[{"]+([^}"]+)/i)?.[1] || '';
        const author = m[3].match(/author\s*=\s*[{"]+([^}"]+)/i)?.[1]?.split(/\s+and\s+/)[0] || '';
        const year = m[3].match(/year\s*=\s*[{"]?(\d{4})/i)?.[1] || '';
        cites.set(m[2], [author, year, title].filter(Boolean).join(' · '));
      }
    } else {
      for (const m of f.text.matchAll(/\\label\{([^}]+)\}/g)) labels.add(m[1]);
      for (const m of f.text.matchAll(/\\bibitem(?:\[[^\]]*\])?\{([^}]+)\}/g)) if (!cites.has(m[1])) cites.set(m[1], '');
    }
  }
  return {
    labels: [...labels].sort(),
    cites: [...cites].map(([key, info]) => ({ key, info })).sort((a, b) => a.key.localeCompare(b.key)),
    files: files.map((f) => f.file).sort(),
  };
}

export function outline(text: string): Heading[] {
  const out: Heading[] = [];
  text.split('\n').forEach((l, i) => {
    const m = l.replace(/(^|[^\\])%.*$/, '$1').match(/\\(part|chapter|section|subsection|subsubsection)\*?\s*(?:\[[^\]]*\])?\s*\{((?:[^{}]|\{[^{}]*\})*)\}?/);
    if (m) out.push({ level: SECTION_LEVEL[m[1]], title: m[2].replace(/\\[a-zA-Z]+\s*/g, '').replace(/[{}]/g, '').trim(), line: i + 1 });
  });
  return out;
}

const ENVS = ['figure', 'table', 'tabular', 'itemize', 'enumerate', 'description', 'equation', 'align', 'center', 'minipage', 'lstlisting', 'verbatim', 'abstract', 'quote', 'proof', 'theorem'];

const COMMANDS: Completion[] = [
  ...['chapter', 'section', 'subsection', 'subsubsection', 'paragraph'].map((c) => ({ label: `\\${c}`, apply: `\\${c}{}`, type: 'keyword', detail: 'heading' })),
  ...['textbf', 'textit', 'emph', 'underline', 'texttt', 'footnote', 'label', 'ref', 'eqref', 'cite', 'caption', 'input', 'include', 'includegraphics', 'url', 'href'].map((c) => ({ label: `\\${c}`, apply: `\\${c}{}`, type: 'function' })),
  ...['item', 'centering', 'newpage', 'clearpage', 'noindent', 'hline', 'maketitle', 'tableofcontents', 'listoffigures', 'listoftables'].map((c) => ({ label: `\\${c}`, type: 'function' })),
  ...ENVS.map((e) => ({ label: `\\begin{${e}}`, type: 'class', detail: 'env', apply: (view: import('@codemirror/view').EditorView, _c: Completion, from: number, to: number) => {
    const line = view.state.doc.lineAt(from);
    const indent = line.text.match(/^\s*/)?.[0] || '';
    const body = e === 'itemize' || e === 'enumerate' ? `${indent}  \\item ` : `${indent}  `;
    const insert = `\\begin{${e}}\n${body}\n${indent}\\end{${e}}`;
    view.dispatch({ changes: { from, to, insert }, selection: { anchor: from + `\\begin{${e}}\n`.length + body.length } });
  } })),
];

const stripExt = (f: string) => f.replace(/\.tex$/, '');

export function latexCompletion(index: () => ProjectIndex) {
  const source = (ctx: CompletionContext): CompletionResult | null => {
    const before = ctx.state.doc.sliceString(Math.max(0, ctx.pos - 200), ctx.pos);
    const arg = before.match(/\\([a-zA-Z]+)\*?(?:\[[^\]]*\])?\{([^{}]*)$/);
    if (arg) {
      const cmd = arg[1];
      const typed = arg[2].split(',').pop() || '';
      const from = ctx.pos - typed.trimStart().length;
      const ix = index();
      const close = ctx.state.sliceDoc(ctx.pos, ctx.pos + 1) === '}' ? '' : '}';
      const done = (o: Completion): Completion => ({ ...o, apply: o.label + close });
      let options: Completion[] = [];
      if (/^(ref|eqref|autoref|cref|Cref|pageref|nameref|vref)$/.test(cmd)) options = ix.labels.map((l) => ({ label: l, type: 'variable' }));
      else if (/^(no)?cite[a-zA-Z]*$|^(paren|text|auto|foot)cite$/.test(cmd)) options = ix.cites.map((c) => ({ label: c.key, detail: c.info, type: 'text' }));
      else if (/^(input|include|subfile)$/.test(cmd)) options = ix.files.filter((f) => f.endsWith('.tex')).map((f) => ({ label: stripExt(f), type: 'namespace' }));
      else if (cmd === 'begin' || cmd === 'end') options = ENVS.map((e) => ({ label: e, type: 'class' }));
      else return null;
      return { from, options: options.map(done), validFor: /^[^},]*$/ };
    }
    const word = ctx.matchBefore(/\\[a-zA-Z]*/);
    if (!word || (word.from === word.to && !ctx.explicit)) return null;
    return { from: word.from, options: COMMANDS, validFor: /^\\[a-zA-Z]*$/ };
  };
  return autocompletion({ override: [source], icons: false });
}
