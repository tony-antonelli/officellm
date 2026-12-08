import { useEffect, useState } from 'react';
import { buildUrl, getBuild, type Build, type ProjectInfo } from '../api';
import { t, when } from '../i18n';
import { DocView } from './DocView';
import { SlidesView } from './SlidesView';
import { button } from './TopBar';

export function PreviewTab({ project }: { project: ProjectInfo }) {
  const [build, setBuild] = useState<Build | null | undefined>(undefined);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let live = true;
    getBuild(project.id).then((b) => { if (live) setBuild(b); }).catch(() => { if (live) setFailed(true); });
    return () => { live = false; };
  }, [project.id]);

  if (failed) return <Center>{t.error}</Center>;
  if (build === undefined) return <Center>{t.loading}</Center>;
  if (!build) return <Center>{t.noBuild}</Center>;
  const src = buildUrl(project.id, build.hash);
  return (
    <div className="flex h-full flex-col">
      <div className="flex items-center gap-3 border-b border-line bg-white px-6 py-2 text-xs text-muted">
        <span>{t.builtAt(when(build.builtAt))}</span>
        <span className="flex-1" />
        {build.kind === 'pdf' && <a href={src} download={`${project.name}.pdf`} className={button}>{t.download}</a>}
      </div>
      <div className="min-h-0 flex-1">
        {build.kind === 'pdf' ? <DocView src={src} /> : <SlidesView src={src} />}
      </div>
    </div>
  );
}

export function Center({ children }: { children: React.ReactNode }) {
  return <div className="grid h-full place-items-center px-6 text-center text-sm text-muted">{children}</div>;
}
