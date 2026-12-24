import { closeBrackets, closeBracketsKeymap, completionKeymap } from '@codemirror/autocomplete';
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import { bracketMatching, indentOnInput } from '@codemirror/language';
import { highlightSelectionMatches, search, searchKeymap } from '@codemirror/search';
import { Compartment, EditorSelection, EditorState } from '@codemirror/state';
import {
  drawSelection, EditorView, highlightActiveLine, highlightActiveLineGutter, keymap, lineNumbers,
} from '@codemirror/view';
import { useEffect, useMemo, useRef, useState } from 'react';
import { filesApi, syncApi } from '../../shared/api/client';
import { useT } from '../../shared/i18n';
import { useFaces } from '../../shared/people';
import type { BlameRange, BuildState, Manifest, SourceFile } from '../../shared/types';
import { ICheck, ICode, IRefresh } from '../../shared/ui/Icons';
import { blameTooltip, type BlameSource } from './blame';
import { commentMarks, markComments, scrollToLine } from './commentMarks';
import { SelectionBubble, type Picked } from './selectionBubble';
import { buildIndex, type Heading, type ProjectIndex } from './latex';
import Select from '../../shared/ui/Select';
import { useTabHold } from '../../shared/tabHold';
import { languageFor, outlineFor } from './languages';

type Status = 'saved' | 'saving' | 'unsaved' | 'error';
export type SourceTarget = { file?: string; line?: number; nonce?: number };
export type SourceState = { loaded: boolean; files: string[]; file: string | null; main: string; heads: Heading[]; line: number };
export const EMPTY_SOURCE: SourceState = { loaded: false, files: [], file: null, main: 'main.tex', heads: [], line: 1 };
export const isEditable = (f: string) => /\.(tex|bib|sty|cls|bst|html|css|json)$/i.test(f);

const SAVE_DELAY = 700;

const theme = EditorView.theme({
  '&': { height: '100%', fontSize: '13.5px', backgroundColor: 'var(--card)', color: 'var(--text)' },
  '.cm-scroller': { fontFamily: 'ui-monospace, "SF Mono", Menlo, monospace', lineHeight: '1.65' },
  '.cm-content': { padding: '12px 0 40vh', caretColor: 'var(--text)' },
  '.cm-gutters': { backgroundColor: 'var(--card)', border: 'none', color: 'var(--faint)', paddingLeft: '6px' },
  '.cm-activeLineGutter': { backgroundColor: 'transparent', color: 'var(--text-2)' },
  '.cm-activeLine': { backgroundColor: 'rgba(24,24,27,.03)' },
  '.cm-line.cm-commented': { backgroundColor: 'var(--accent-soft)', boxShadow: 'inset 2px 0 0 var(--accent)' },
  '.cm-selectionBackground, &.cm-focused .cm-selectionBackground, ::selection': { backgroundColor: 'color-mix(in srgb, var(--accent) 24%, transparent) !important' },
  '.cm-line': { padding: '0 16px 0 8px' },
  '.cm-tooltip': { border: '1px solid var(--line)', backgroundColor: 'var(--card)', borderRadius: '10px', boxShadow: '0 8px 24px rgba(0,0,0,.14)', overflow: 'hidden' },
  '.cm-tooltip-autocomplete > ul': { fontFamily: 'ui-monospace, "SF Mono", Menlo, monospace', fontSize: '12.5px', maxHeight: '16em' },
  '.cm-tooltip-autocomplete > ul > li': { padding: '3px 10px !important' },
  '.cm-tooltip-autocomplete > ul > li[aria-selected]': { backgroundColor: 'var(--row-active)', color: 'var(--text)' },
  '.cm-completionDetail': { color: 'var(--faint)', fontStyle: 'normal', marginLeft: '10px', fontFamily: 'inherit' },
  '.cm-panels': { backgroundColor: 'var(--bg-2)', borderColor: 'var(--line)', color: 'var(--text)' },
  '.cm-searchMatch': { backgroundColor: 'var(--warn-soft)' },
  '.cm-matchingBracket': { backgroundColor: 'var(--accent-soft)', outline: 'none' },
});

const errText = (e: unknown) => String((e as { message?: string })?.message ?? e);

export default function SourceView({ path, m, build, target, showSwitcher, shared = false, syncedAt = 0, readOnly = false, comments = 0, onPick, onState }: {
  path: string; m: Manifest; build: BuildState | null; target: SourceTarget; showSwitcher: boolean;
  shared?: boolean; syncedAt?: number; readOnly?: boolean; comments?: number;
  onPick?: (p: { line: number; quote: string }) => void; onState: (s: SourceState) => void;
}) {
  const lock = useRef(new Compartment());
  const lockedRef = useRef(readOnly);
  lockedRef.current = readOnly;
  const t = useT();
  const e = t.editor;
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const [files, setFiles] = useState<SourceFile[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [file, setFile] = useState<string | null>(null);
  const [status, setStatus] = useState<Status>('saved');
  const [error, setError] = useState('');
  const [note, setNote] = useState('');
  useTabHold(status !== 'saved');
  const [pos, setPos] = useState({ line: 1, col: 1 });
  const [text, setText] = useState('');
  const [ready, setReady] = useState(0);
  const index = useRef<ProjectIndex>({ labels: [], cites: [], files: [] });
  const fileRef = useRef<string | null>(null);
  const lastSaved = useRef('');
  const saving = useRef<Promise<void> | null>(null);
  const timer = useRef<number>(0);
  const mainFile = m.main || 'main.tex';
  const blameRanges = useRef<BlameRange[]>([]);
  const faces = useFaces(path, shared);
  const facesRef = useRef(faces);
  facesRef.current = faces;
  const commentLines = useRef<number[]>([]);
  const blameSrc = useRef<BlameSource>({
    ranges: () => blameRanges.current,
    faces: () => facesRef.current,
    fresh: () => view.current?.state.doc.toString() === lastSaved.current,
  });

  const placeKey = `officellm.src.place.${path}`;
  const places = (): Record<string, { head: number; top: number }> => {
    try { return JSON.parse(localStorage.getItem(placeKey) || '{}'); } catch { return {}; }
  };
  const remember = () => {
    const v = view.current;
    const f = fileRef.current;
    if (!v || !f) return;
    const top = v.state.doc.lineAt(v.lineBlockAtHeight(v.scrollDOM.scrollTop).from).number;
    const all = places();
    all[f] = { head: v.state.selection.main.head, top };
    localStorage.setItem(placeKey, JSON.stringify(all));
  };
  const rememberRef = useRef(remember);
  rememberRef.current = remember;
  const recall = (f: string) => {
    const v = view.current;
    const p = places()[f];
    if (!v || !p) return false;
    const doc = v.state.doc;
    const head = Math.min(p.head, doc.length);
    const top = doc.line(Math.max(1, Math.min(p.top, doc.lines))).from;
    v.dispatch({ selection: { anchor: head }, effects: EditorView.scrollIntoView(top, { y: 'start' }) });
    return true;
  };

  const editable = useMemo(() => files.filter((f) => isEditable(f.file)), [files]);

  const refreshFiles = () => filesApi.sources(path)
    .then((fs) => { setFiles(fs); index.current = buildIndex(fs); setLoaded(true); return fs; })
    .catch(() => { setLoaded(true); return [] as SourceFile[]; });

  const adopt = async (f: string, base: string, theirs: string) => {
    const v = view.current;
    if (!v || fileRef.current !== f) return;
    const mine = v.state.doc.toString();
    if (mine === theirs) return;
    let next = theirs;
    if (mine !== base) {
      try { next = await filesApi.mergeSource(f, base, mine, theirs); } catch { return; }
      if (fileRef.current !== f || view.current?.state.doc.toString() !== mine) return adopt(f, base, theirs);
    }
    replaceDoc(next);
  };

  const save = async () => {
    window.clearTimeout(timer.current);
    const v = view.current;
    const f = fileRef.current;
    if (!v || !f) return;
    const snapshot = v.state.doc.toString();
    if (saving.current) await saving.current;
    if (fileRef.current !== f) return;
    if (snapshot === lastSaved.current) { setStatus('saved'); return; }
    setStatus('saving');
    const run = filesApi.writeSource(path, f, snapshot, lastSaved.current)
      .then(async (saved) => {
        if (fileRef.current !== f) return;
        lastSaved.current = saved.text;
        setError('');
        if (saved.merged) await adopt(f, snapshot, saved.text);
        const now = view.current?.state.doc.toString();
        setStatus(now === saved.text ? 'saved' : 'unsaved');
        if (now !== saved.text) { window.clearTimeout(timer.current); timer.current = window.setTimeout(() => void saveRef.current(), SAVE_DELAY); }
      })
      .catch((err) => { setStatus('error'); setError(e.saveFailed(errText(err))); });
    saving.current = run;
    await run;
    saving.current = null;
  };
  const saveRef = useRef(save);
  saveRef.current = save;

  const goTo = (line: number) => {
    const v = view.current;
    if (!v) return;
    markComments(v, commentLines.current);
    scrollToLine(v, line);
  };

  const replaceDoc = (next: string) => {
    const v = view.current;
    if (!v) return;
    const was = v.state.doc.toString();
    if (was === next) return;
    let from = 0;
    const max = Math.min(was.length, next.length);
    while (from < max && was.charCodeAt(from) === next.charCodeAt(from)) from++;
    let end = 0;
    while (end < max - from && was.charCodeAt(was.length - 1 - end) === next.charCodeAt(next.length - 1 - end)) end++;
    v.dispatch({ changes: { from, to: was.length - end, insert: next.slice(from, next.length - end) } });
  };

  useEffect(() => {
    view.current?.dispatch({ effects: lock.current.reconfigure(EditorState.readOnly.of(readOnly)) });
  }, [readOnly]);

  useEffect(() => {
    const v = new EditorView({
      parent: host.current!,
      state: EditorState.create({ doc: '' }),
    });
    view.current = v;
    setReady((n) => n + 1);
    let keep = 0;
    const onScroll = () => { window.clearTimeout(keep); keep = window.setTimeout(() => rememberRef.current(), 200); };
    v.scrollDOM.addEventListener('scroll', onScroll, { passive: true });
    const reopen = fileRef.current;
    if (reopen) { fileRef.current = null; void openRef.current(reopen); }
    return () => {
      window.clearTimeout(keep);
      rememberRef.current();
      v.scrollDOM.removeEventListener('scroll', onScroll);
      void saveRef.current();
      v.destroy();
      view.current = null;
    };
  }, []);

  const makeState = (doc: string, f: string | null) => EditorState.create({
    doc,
    extensions: [
      lineNumbers(), highlightActiveLineGutter(), highlightActiveLine(), drawSelection(), history(),
      indentOnInput(), bracketMatching(), closeBrackets(), highlightSelectionMatches(), search({ top: true }),
      ...languageFor(f, () => index.current), EditorView.lineWrapping, theme, blameTooltip(blameSrc.current), commentMarks,
      lock.current.of(EditorState.readOnly.of(lockedRef.current)),
      keymap.of([
        { key: 'Mod-s', preventDefault: true, run: () => { void saveRef.current(); return true; } },
        ...closeBracketsKeymap, ...defaultKeymap, ...searchKeymap, ...historyKeymap, ...completionKeymap, indentWithTab,
      ]),
      EditorView.updateListener.of((u) => {
        if (u.docChanged) {
          const doc = u.state.doc.toString();
          setText(doc);
          if (doc !== lastSaved.current) {
            setStatus('unsaved');
            window.clearTimeout(timer.current);
            timer.current = window.setTimeout(() => void saveRef.current(), SAVE_DELAY);
          }
        }
        if (u.selectionSet && !u.docChanged && u.transactions.some((t) => t.isUserEvent('select'))) rememberRef.current();
        if (u.selectionSet || u.docChanged) {
          const h = u.state.selection.main.head;
          const l = u.state.doc.lineAt(h);
          setPos({ line: l.number, col: h - l.from + 1 });
        }
      }),
    ],
  });

  // Lines that carry a comment in the cloud, so the editor shows where the discussion is.
  useEffect(() => {
    const v = view.current;
    if (!v) return;
    if (!shared || !file) { commentLines.current = []; markComments(v, []); return; }
    let live = true;
    syncApi.comments(path, file)
      .then((list) => {
        if (!live || fileRef.current !== file) return;
        commentLines.current = list.map((c) => c.line);
        markComments(v, commentLines.current);
      })
      .catch(() => markComments(v, []));
    return () => { live = false; };
  }, [path, file, shared, syncedAt, status, comments]);

  useEffect(() => {
    blameRanges.current = [];
    if (!shared || !file || status !== 'saved') return;
    let live = true;
    syncApi.blame(path, file).then((r) => { if (live && fileRef.current === file) blameRanges.current = r; }).catch(() => {});
    return () => { live = false; };
  }, [path, file, shared, syncedAt, status]);

  const open = async (f: string, line?: number) => {
    if (fileRef.current === f) { if (line) goTo(line); return; }
    if (fileRef.current) { remember(); await saveRef.current(); }
    try {
      const doc = await filesApi.readSource(path, f);
      fileRef.current = f;
      lastSaved.current = doc;
      setFile(f);
      setStatus('saved');
      setError('');
      setText(doc);
      view.current?.setState(makeState(doc, f));
      if (line) requestAnimationFrame(() => goTo(line));
      else { requestAnimationFrame(() => recall(f)); view.current?.focus(); }
    } catch (err) { setError(errText(err)); }
  };

  const openRef = useRef(open);
  openRef.current = open;

  useEffect(() => {
    let live = true;
    refreshFiles().then((fs) => {
      if (!live || fileRef.current || target.nonce) return;
      const want = target.file || (fs.some((x) => x.file === mainFile) ? mainFile : fs.find((x) => x.file.endsWith('.tex'))?.file);
      if (want) void open(want, target.line);
    });
    return () => { live = false; };
  }, [path]);

  useEffect(() => {
    if (!target.nonce || !target.file) return;
    void open(target.file, target.line);
  }, [target.nonce]);

  const checkOutside = async () => {
    const f = fileRef.current;
    const v = view.current;
    if (!f || !v || saving.current) return;
    let disk: string;
    try { disk = await filesApi.readSource(path, f); } catch { return; }
    if (fileRef.current !== f || saving.current || disk === lastSaved.current) return;
    const base = lastSaved.current;
    const clean = v.state.doc.toString() === base;
    lastSaved.current = disk;
    await adopt(f, base, disk);
    if (fileRef.current !== f) return;
    setNote(e.reloaded);
    window.setTimeout(() => setNote(''), 3000);
    if (clean && view.current?.state.doc.toString() === disk) { setStatus('saved'); return; }
    setStatus('unsaved');
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => void saveRef.current(), SAVE_DELAY);
  };
  const checkRef = useRef(checkOutside);
  checkRef.current = checkOutside;

  useEffect(() => {
    if (!build) return;
    void checkRef.current();
    if (build.status !== 'building') void refreshFiles();
  }, [build?.status, build?.startedAt, build?.version]);

  useEffect(() => {
    const f = () => void checkRef.current();
    window.addEventListener('focus', f);
    return () => window.removeEventListener('focus', f);
  }, []);

  useEffect(() => { if (syncedAt) void checkRef.current(); }, [syncedAt]);

  const heads = useMemo(() => outlineFor(file, text), [file, text]);
  const stateRef = useRef(onState);
  stateRef.current = onState;
  useEffect(() => {
    stateRef.current({ loaded, files: editable.map((f) => f.file), file, main: mainFile, heads, line: pos.line });
  }, [loaded, editable, file, mainFile, heads, pos.line]);

  return (
    <div className="src">
      <div className="src-col">
        <div className="src-bar">
          <ICode size={14} />
          {!(showSwitcher && editable.length > 0) && <span className="src-bar-file ellipsis" title={file || ''}>{file || e.title}</span>}
          {showSwitcher && editable.length > 0 && (
            <Select className="src-switch" ariaLabel={e.files} value={file || ''} placeholder={e.files} onChange={(v) => void open(v)}
              options={editable.map((f) => ({ value: f.file, label: f.file }))} />
          )}
          <span className="grow" />
          {note && <span className="src-note"><IRefresh size={12} /> {note}</span>}
          {file && <span className="src-pos">{e.position(pos.line, pos.col)}</span>}
          {file && (
            <span className={`src-status ${status}`}>
              {status === 'saving' ? <span className="spinner sm" /> : status === 'saved' ? <ICheck size={12} /> : <span className="src-dot" />}
              {status === 'saving' ? e.saving : status === 'saved' ? e.saved : e.unsaved}
            </span>
          )}
        </div>
        {error && <div className="banner err" onClick={() => setError('')}>{error}</div>}
        <div className="src-editor-wrap">
          <div className="src-editor" ref={host} hidden={!file} />
          <SelectionBubble
            view={view.current} host={host.current} file={file} version={ready + (loaded ? 1 : 0)}
            onComment={(p) => { markComments(view.current!, [...commentLines.current, p.line]); onPick?.({ line: p.line, quote: p.text }); }}
          />
        </div>
        {!file && loaded && <div className="src-pick"><ICode size={26} /><div>{editable.length ? e.pick : e.noFiles}</div><div className="muted">{e.jumpHint}</div></div>}
      </div>
    </div>
  );
}
