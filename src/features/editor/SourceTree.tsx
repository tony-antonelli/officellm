import { useEffect, useMemo, useState } from 'react';
import { useT } from '../../shared/i18n';
import { IChevron, IClose, IFolder, IList, ISearch } from '../../shared/ui/Icons';
import { PanelSection } from '../../shared/ui/Panel';
import { FileIcon, FolderIcon } from './FileIcon';
import type { SourceState } from './SourceView';

type Dir = { name: string; path: string; dirs: Dir[]; files: string[] };

const byName = (a: string, b: string) => a.localeCompare(b, undefined, { numeric: true, sensitivity: 'base' });
const leaf = (f: string) => f.slice(f.lastIndexOf('/') + 1);
const opened = new Set<string>();
const LAYOUT_KEY = 'officellm.src.layout';
type Layout = 'tree' | 'flat';
const fold = (x: string) => x.normalize('NFD').replace(/[\u0300-\u036f]/g, '').replace(/đ/g, 'd').replace(/Đ/g, 'D').toLowerCase();

function FlatRows({ files, active, main, mainLabel, onOpen }: {
  files: string[]; active: string | null; main: string; mainLabel: string; onOpen: (file: string) => void;
}) {
  return (
    <>
      {files.map((f) => {
        const dir = f.includes('/') ? f.slice(0, f.lastIndexOf('/') + 1) : '';
        return (
          <li key={f}>
            <button className={`prow src-prow tree-file ${f === active ? 'active' : ''}`} title={f} onClick={() => onOpen(f)}>
              <span className="prow-ic"><FileIcon name={f} /></span>
              <span className="prow-label grow ellipsis">{dir && <span className="src-file-dir">{dir}</span>}{leaf(f)}</span>
              {f === main && <span className="src-mainmark" title={mainLabel}>main</span>}
            </button>
          </li>
        );
      })}
    </>
  );
}

export function buildTree(files: string[]): Dir {
  const root: Dir = { name: '', path: '', dirs: [], files: [] };
  for (const f of files) {
    const parts = f.split('/');
    let at = root;
    for (const part of parts.slice(0, -1)) {
      const path = at.path ? `${at.path}/${part}` : part;
      let next = at.dirs.find((d) => d.path === path);
      if (!next) { next = { name: part, path, dirs: [], files: [] }; at.dirs.push(next); }
      at = next;
    }
    at.files.push(f);
  }
  const tidy = (d: Dir): Dir => {
    d.dirs = d.dirs.map((c) => {
      let x = c;
      while (x.dirs.length === 1 && !x.files.length) {
        const only = x.dirs[0];
        x = { ...only, name: `${x.name}/${only.name}` };
      }
      return tidy(x);
    }).sort((a, b) => byName(a.name, b.name));
    d.files.sort((a, b) => byName(leaf(a), leaf(b)));
    return d;
  };
  return tidy(root);
}

const ancestors = (file: string) => {
  const parts = file.split('/');
  return parts.slice(0, -1).map((_, i) => parts.slice(0, i + 1).join('/'));
};

function TreeRows({ node, depth, open, toggle, active, main, mainLabel, onOpen }: {
  node: Dir; depth: number; open: Set<string>; toggle: (path: string) => void; active: string | null;
  main: string; mainLabel: string; onOpen: (file: string) => void;
}) {
  const pad = 6 + depth * 12;
  return (
    <>
      {node.dirs.map((d) => {
        const on = open.has(d.path);
        return (
          <li key={`d:${d.path}`}>
            <button className="prow src-prow tree-dir" style={{ paddingLeft: pad }} title={d.path} aria-expanded={on} onClick={() => toggle(d.path)}>
              <span className={`tree-chev ${on ? 'on' : ''}`}><IChevron size={12} /></span>
              <span className="prow-ic"><FolderIcon open={on} /></span>
              <span className="prow-label grow ellipsis">{d.name}</span>
            </button>
            {on && (
              <ul className="panel-list">
                <TreeRows node={d} depth={depth + 1} open={open} toggle={toggle} active={active} main={main} mainLabel={mainLabel} onOpen={onOpen} />
              </ul>
            )}
          </li>
        );
      })}
      {node.files.map((f) => (
        <li key={f}>
          <button className={`prow src-prow tree-file ${f === active ? 'active' : ''}`} style={{ paddingLeft: pad + 16 }} title={f} onClick={() => onOpen(f)}>
            <span className="prow-ic"><FileIcon name={f} /></span>
            <span className="prow-label grow ellipsis">{leaf(f)}</span>
            {f === main && <span className="src-mainmark" title={mainLabel}>main</span>}
          </button>
        </li>
      ))}
    </>
  );
}

export default function SourceTree({ s, active, onOpen }: {
  s: SourceState; active: boolean; onOpen: (file: string, line?: number) => void;
}) {
  const e = useT().editor;
  const minLevel = s.heads.reduce((a, h) => Math.min(a, h.level), 9);
  const current = s.heads.reduce<number | null>((cur, h) => (h.line <= s.line ? h.line : cur), null);
  const tree = useMemo(() => buildTree(s.files), [s.files]);
  const [layout, setLayoutRaw] = useState<Layout>(() => (localStorage.getItem(LAYOUT_KEY) === 'flat' ? 'flat' : 'tree'));
  const setLayout = (v: Layout) => { setLayoutRaw(v); localStorage.setItem(LAYOUT_KEY, v); };
  const [q, setQ] = useState('');
  const hits = useMemo(() => {
    const terms = fold(q).split(/\s+/).filter(Boolean);
    if (!terms.length) return null;
    return s.files
      .filter((f) => { const p = fold(f); return terms.every((t) => p.includes(t)); })
      .sort((a, b) => Number(!fold(leaf(b)).includes(terms[0])) - Number(!fold(leaf(a)).includes(terms[0])) || byName(a, b));
  }, [q, s.files]);
  const [open, setOpen] = useState<Set<string>>(() => new Set(opened));
  useEffect(() => {
    if (!s.file) return;
    const want = ancestors(s.file);
    const all = new Set<string>();
    const walk = (d: Dir) => d.dirs.forEach((c) => { all.add(c.path); walk(c); });
    walk(tree);
    const hit = [...all].filter((p) => want.includes(p));
    if (hit.every((p) => opened.has(p))) return;
    hit.forEach((p) => opened.add(p));
    setOpen(new Set(opened));
  }, [s.file, tree]);
  const toggle = (path: string) => {
    if (opened.has(path)) opened.delete(path); else opened.add(path);
    setOpen(new Set(opened));
  };
  return (
    <>
      <PanelSection
        label={e.files} count={s.files.length}
        action={(
          <button className="icon-btn xs" title={layout === 'tree' ? e.layoutFlat : e.layoutTree} onClick={() => setLayout(layout === 'tree' ? 'flat' : 'tree')}>
            {layout === 'tree' ? <IList size={13} /> : <IFolder size={13} />}
          </button>
        )}
      >
        {s.files.length > 0 && (
          <li className="src-find">
            <ISearch size={13} />
            <input
              value={q} placeholder={e.findFile} aria-label={e.findFile}
              onChange={(ev) => setQ(ev.target.value)}
              onKeyDown={(ev) => {
                if (ev.key === 'Escape') setQ('');
                if (ev.key === 'Enter' && hits?.length) onOpen(hits[0]);
              }}
            />
            {q && <button className="icon-btn xs" title={e.clearFind} onClick={() => setQ('')}><IClose size={12} /></button>}
          </li>
        )}
        {s.loaded && !s.files.length && <li className="panel-empty">{e.noFiles}</li>}
        {hits
          ? hits.length
            ? <FlatRows files={hits} active={active ? s.file : null} main={s.main} mainLabel={e.main} onOpen={onOpen} />
            : <li className="panel-empty">{e.noFileMatch}</li>
          : layout === 'flat'
            ? <FlatRows files={[...s.files].sort(byName)} active={active ? s.file : null} main={s.main} mainLabel={e.main} onOpen={onOpen} />
            : <TreeRows node={tree} depth={0} open={open} toggle={toggle} active={active ? s.file : null} main={s.main} mainLabel={e.main} onOpen={onOpen} />}
      </PanelSection>
      {s.file && (
        <PanelSection label={e.outline} count={s.heads.length}>
          {!s.heads.length && <li className="panel-empty">{e.noOutline}</li>}
          {s.heads.map((h) => (
            <li key={`${h.line}-${h.title}`}>
              <button
                className={`src-head lvl-${Math.min(h.level - minLevel, 3)} ${active && h.line === current ? 'current' : ''}`}
                style={{ paddingLeft: 12 + Math.min(h.level - minLevel, 3) * 14 }}
                title={h.title} onClick={() => onOpen(s.file!, h.line)}
              >
                <span className="ellipsis">{h.title || '…'}</span>
              </button>
            </li>
          ))}
        </PanelSection>
      )}
    </>
  );
}
