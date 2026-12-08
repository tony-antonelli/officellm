import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { RouterProvider, createRootRoute, createRoute, createRouter, Outlet, redirect } from '@tanstack/react-router';
import { getHead, getMe, listProjects, listProviders, Unauthorized } from './api';
import { lang, t } from './i18n';
import { Login } from './routes/Login';
import { Projects } from './routes/Projects';
import { Project, TABS, type Tab } from './routes/Project';
import { InvitePage } from './routes/InvitePage';
import { Failed } from './routes/Failed';
import './index.css';

document.documentElement.lang = lang;

const root = createRootRoute({ component: Outlet });

const pending = () => <div className="grid h-full place-items-center text-sm text-muted">{t.loading}</div>;

const guard = async <T,>(load: () => Promise<T>) => {
  try {
    return await load();
  } catch (e) {
    if (e instanceof Unauthorized) throw redirect({ to: '/login', search: { error: undefined } });
    throw e;
  }
};

const login = createRoute({
  getParentRoute: () => root,
  path: '/login',
  validateSearch: (s: Record<string, unknown>) => ({ error: typeof s.error === 'string' ? s.error : undefined }),
  loader: listProviders,
  component: Login,
  pendingComponent: pending,
});

const home = createRoute({
  getParentRoute: () => root,
  path: '/',
  loader: () => guard(async () => {
    const invite = sessionStorage.getItem('olm_invite');
    if (invite) {
      sessionStorage.removeItem('olm_invite');
      throw redirect({ to: '/invite', search: { token: invite } });
    }
    const [me, projects] = await Promise.all([getMe(), listProjects()]);
    return { me, projects };
  }),
  component: Projects,
  pendingComponent: pending,
  errorComponent: Failed,
});

const project = createRoute({
  getParentRoute: () => root,
  path: '/p/$id',
  validateSearch: (s: Record<string, unknown>): { tab: Tab; file?: string; line?: number } => ({
    tab: (TABS.includes(s.tab as Tab) ? s.tab : 'preview') as Tab,
    file: typeof s.file === 'string' ? s.file : undefined,
    line: typeof s.line === 'number' ? s.line : undefined,
  }),
  loader: ({ params }) => guard(async () => {
    const [me, head] = await Promise.all([getMe(), getHead(params.id)]);
    return { me, head };
  }),
  component: Project,
  pendingComponent: pending,
  errorComponent: Failed,
});

const invite = createRoute({
  getParentRoute: () => root,
  path: '/invite',
  validateSearch: (s: Record<string, unknown>) => ({ token: typeof s.token === 'string' ? s.token : '' }),
  component: InvitePage,
});

const router = createRouter({ routeTree: root.addChildren([home, login, project, invite]), basepath: '/app' });

declare module '@tanstack/react-router' {
  interface Register { router: typeof router }
}

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <RouterProvider router={router} />
  </StrictMode>,
);
