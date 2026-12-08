import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { addComment, can, listComments, readBlob, type Comment, type Head, type Me, type ProjectInfo } from '../api';
import { bytes, t, when } from '../i18n';
import { Center } from './PreviewTab';
import { Composer, Thread, threads } from './Thread';
import { useLoaderData } from '@tanstack/react-router';

const MAX_TEXT = 2 * 1024 * 1024;

type Loaded = { kind: 'text'; lines: string[] } | { kind: 'binary'; size: number } | { kind: 'big' };

function decode(data: Uint8Array): Loaded {
  if (data.byteLength > MAX_TEXT) return { kind: 'big' };
  if (data.subarray(0, 8000).includes(0)) return { kind: 'binary', size: data.byteLength };
  try {
    return { kind: 'text', lines: new TextDecoder('utf-8', { fatal: true }).decode(data).split('\n') };
  } catch {
    return { kind: 'binary', size: data.byteLength };
  }
}

export function FilesTab({ project, head, file, line, onOpen }: { project: ProjectInfo; head: Head['head']; file?: string; line?: number; onOpen: (path: string, line?: number) => void }) {
  const { me } = useLoaderData({ from: '/p/$id' });
  const paths = useMemo(() => Object.keys(head?.files ?? {}).sort(), [head]);
  if (!head || paths.length === 0) return <Center>{t.noFiles}</Center>;
  return (
    <div className="flex h-full">
      <aside className="w-64 shrink-0 overflow-auto border-r border-line bg-white py-2">
        {paths.map((p) => {
          const depth = p.split('/').length - 1;
          return (
            <button
              key={p}
              onClick={() => onOpen(p)}
              style={{ paddingLeft: 16 + depth * 12 }}
              className={`block w-full truncate py-1 pr-3 text-left text-sm ${p === file ? 'bg-sunken font-medium text-ink' : 'text-ink-2 hover:bg-sunken'}`}
              title={p}
            >
              {p.split('/').pop()}
              {depth > 0 && <span className="ml-1 text-xs text-muted">{p.split('/').slice(0, -1).join('/')}</span>}
            </button>
          );
        })}
        <p className="px-4 pt-4 text-xs text-muted">{t.lastSync(head.author?.name ?? '—', when(head.createdAt))}</p>
      </aside>
      <section className="min-w-0 flex-1">
        {file && head.files[file] ? (
          <FileView key={`${file}:${head.files[file]}`} project={project} me={me} path={file} hash={head.files[file]} line={line} />
        ) : (
          <Center>{t.pickFile}</Center>
        )}
      </section>
    </div>
  );
}

function FileView({ project, me, path, hash, line }: { project: ProjectInfo; me: Me; path: string; hash: string; line?: number }) {
  const [data, setData] = useState<Loaded | null>(null);
  const [failed, setFailed] = useState(false);
  const [comments, setComments] = useState<Comment[]>([]);
  const [open, setOpen] = useState<number | null>(line ?? null);
  const [drafting, setDrafting] = useState<number | null>(null);
  const target = useRef<HTMLDivElement>(null);
  const commenter = can(project.role, 'commenter');

  useEffect(() => {
    readBlob(project.id, hash).then((d) => setData(decode(d))).catch(() => setFailed(true));
  }, [project.id, hash]);

  const loadComments = useCallback(() => {
    listComments(project.id).then((all) => setComments(all.filter((c) => c.path === path))).catch(() => {});
  }, [project.id, path]);
  useEffect(loadComments, [loadComments]);

  useEffect(() => {
    if (data && line) target.current?.scrollIntoView({ block: 'center' });
  }, [data, line]);

  if (failed) return <Center>{t.error}</Center>;
  if (!data) return <Center>{t.loading}</Center>;
  if (data.kind === 'big') return <Center>{t.tooBig}</Center>;
  if (data.kind === 'binary') return <Center>{t.binary(bytes(data.size))}</Center>;

  const byLine = new Map<number, ReturnType<typeof threads>>();
  for (const x of threads(comments)) byLine.set(x.root.line, [...(byLine.get(x.root.line) ?? []), x]);

  return (
    <div className="h-full overflow-auto bg-white font-mono text-[13px] leading-6">
      {data.lines.map((text, i) => {
        const n = i + 1;
        const here = byLine.get(n) ?? [];
        const unresolved = here.filter((x) => !x.root.resolved).length;
        return (
          <div key={n} ref={n === line ? target : undefined}>
            <div className={`group flex ${n === line ? 'bg-amber-50' : 'hover:bg-sunken'}`}>
              <button
                onClick={() => (here.length ? setOpen(open === n ? null : n) : commenter && setDrafting(n))}
                title={commenter ? t.commentOnLine(n) : undefined}
                className="w-14 shrink-0 select-none pr-3 text-right text-muted hover:text-accent"
              >
                {n}
              </button>
              <span className="w-5 shrink-0 text-center">
                {here.length > 0 ? (
                  <button onClick={() => setOpen(open === n ? null : n)} className={`text-xs ${unresolved ? 'text-accent' : 'text-muted'}`}>●</button>
                ) : commenter ? (
                  <button onClick={() => setDrafting(n)} className="text-xs text-muted opacity-0 group-hover:opacity-100">+</button>
                ) : null}
              </span>
              <pre className="min-w-0 flex-1 whitespace-pre-wrap break-words pr-6">{text || ' '}</pre>
            </div>
            {(open === n || drafting === n) && (
              <div className="grid gap-3 border-y border-line bg-sunken px-6 py-4 font-sans">
                {open === n && here.map((x) => <Thread key={x.root.id} root={x.root} replies={x.replies} project={project} me={me} onChange={loadComments} />)}
                {drafting === n && (
                  <Composer
                    onCancel={() => setDrafting(null)}
                    onSend={async (body) => {
                      await addComment(project.id, { path, line: n, quote: text.trim().slice(0, 400), body });
                      setDrafting(null);
                      setOpen(n);
                      loadComments();
                    }}
                  />
                )}
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
}
