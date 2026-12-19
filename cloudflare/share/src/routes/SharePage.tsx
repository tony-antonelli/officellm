import { getRouteApi } from '@tanstack/react-router';
import type { ReactNode } from 'react';
import { appLink, fileUrl } from '../api';
import { t, when } from '../i18n';
import { Gone } from './Gone';
import { DocView } from './DocView';
import { SlidesView } from './SlidesView';

const route = getRouteApi('/s/$token');

export function SharePage() {
  const info = route.useLoaderData();
  const { token } = route.useParams();
  if (!info) return <Gone />;
  const build = info.build;
  const pdf = build?.kind === 'pdf';
  const actions: ReactNode[] = [];
  if (pdf) actions.push(
    <a key="dl" href={fileUrl(token, build.hash)} download className="hidden rounded-lg border border-line bg-white px-3 py-1.5 text-sm font-medium hover:bg-sunken sm:inline-block">{t.download}</a>,
  );
  actions.push(
    <a key="app" href={appLink(token)} className="rounded-lg bg-accent px-3 py-1.5 text-sm font-semibold text-white hover:bg-accent-hover">{t.openApp}</a>,
  );
  return (
    <div data-kind={info.kind} className="flex h-full flex-col">
      <header className="flex items-center gap-3 border-b border-line bg-white px-4 py-2.5 sm:px-6">
        <a href="https://officellm.vn" className="shrink-0"><img src="/s/icon.png" width={28} height={28} alt="OfficeLLM" className="rounded-lg" /></a>
        <div className="min-w-0 flex-1">
          <h1 className="truncate text-[15px] font-semibold">{info.name}</h1>
          {build && <p className="truncate text-xs text-muted">{t.updated(when(build.builtAt))}</p>}
        </div>
        <div className="flex shrink-0 items-center gap-2">{actions}</div>
      </header>
      <main className="min-h-0 flex-1">
        {!build ? (
          <div className="grid h-full place-items-center px-6 text-center text-sm text-muted">{t.notBuilt}</div>
        ) : pdf ? (
          <DocView src={fileUrl(token, build.hash)} />
        ) : (
          <SlidesView token={token} src={fileUrl(token, build.hash)} />
        )}
      </main>
      <footer className="border-t border-line bg-white px-4 py-2 text-center text-xs text-muted">
        OfficeLLM · <a href="https://officellm.vn/download" className="text-accent hover:underline">{t.getApp}</a>
      </footer>
    </div>
  );
}
