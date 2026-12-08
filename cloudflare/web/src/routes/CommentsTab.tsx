import { useCallback, useEffect, useState } from 'react';
import { listComments, type Comment, type Me, type ProjectInfo } from '../api';
import { t } from '../i18n';
import { Center } from './PreviewTab';
import { Thread, threads } from './Thread';

export function CommentsTab({ project, me, onOpen }: { project: ProjectInfo; me: Me; onOpen: (path: string, line: number) => void }) {
  const [comments, setComments] = useState<Comment[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [showResolved, setShowResolved] = useState(false);

  const load = useCallback(() => {
    listComments(project.id).then(setComments).catch(() => setFailed(true));
  }, [project.id]);
  useEffect(load, [load]);

  if (failed) return <Center>{t.error}</Center>;
  if (!comments) return <Center>{t.loading}</Center>;
  const all = threads(comments).sort((a, b) => b.root.createdAt - a.root.createdAt);
  const shown = all.filter((x) => showResolved || !x.root.resolved);
  return (
    <div className="h-full overflow-auto">
      <div className="mx-auto grid max-w-3xl gap-4 px-6 py-6">
        <label className="flex items-center gap-2 justify-self-end text-xs text-muted">
          <input type="checkbox" checked={showResolved} onChange={(e) => setShowResolved(e.target.checked)} />
          {t.showResolved}
        </label>
        {shown.length === 0 ? (
          <p className="rounded-xl border border-dashed border-line p-10 text-center text-sm text-muted">{t.noComments}</p>
        ) : (
          shown.map((x) => <Thread key={x.root.id} root={x.root} replies={x.replies} project={project} me={me} onChange={load} onOpen={onOpen} />)
        )}
      </div>
    </div>
  );
}
