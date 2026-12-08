import { Link, useLoaderData, useNavigate, useSearch } from '@tanstack/react-router';
import { useEffect } from 'react';
import { markSeen } from '../api';
import { t } from '../i18n';
import { TopBar } from './TopBar';
import { PreviewTab } from './PreviewTab';
import { FilesTab } from './FilesTab';
import { CommentsTab } from './CommentsTab';
import { PeopleTab } from './PeopleTab';

export type Tab = 'preview' | 'files' | 'comments' | 'people';
export const TABS: Tab[] = ['preview', 'files', 'comments', 'people'];

export function Project() {
  const { me, head } = useLoaderData({ from: '/p/$id' });
  const { tab, file, line } = useSearch({ from: '/p/$id' });
  const navigate = useNavigate({ from: '/p/$id' });
  const p = head.project;

  useEffect(() => { void markSeen(p.id); }, [p.id]);

  const openFile = (path: string, at?: number) => navigate({ search: { tab: 'files', file: path, line: at } });

  return (
    <div className="flex h-full flex-col" data-kind={p.kind}>
      <TopBar me={me}>
        <span className="text-line">/</span>
        <Link to="/" className="text-sm text-muted hover:text-ink">{t.back}</Link>
        <span className="text-line">/</span>
        <span className="truncate text-sm font-medium">{p.name}</span>
        <span className="rounded-full bg-sunken px-2 py-0.5 text-xs text-muted">{t.roles[p.role]}</span>
      </TopBar>
      <nav className="flex gap-1 border-b border-line bg-white px-6">
        {TABS.map((k) => (
          <Link
            key={k}
            to="/p/$id"
            params={{ id: p.id }}
            search={{ tab: k }}
            className={`border-b-2 px-3 py-2.5 text-sm ${tab === k ? 'border-accent font-medium text-ink' : 'border-transparent text-muted hover:text-ink'}`}
          >
            {t.tabs[k]}
          </Link>
        ))}
      </nav>
      <div className="min-h-0 flex-1">
        {tab === 'preview' && <PreviewTab project={p} />}
        {tab === 'files' && <FilesTab project={p} head={head.head} file={file} line={line} onOpen={openFile} />}
        {tab === 'comments' && <CommentsTab project={p} me={me} onOpen={openFile} />}
        {tab === 'people' && <PeopleTab project={p} me={me} />}
      </div>
    </div>
  );
}
