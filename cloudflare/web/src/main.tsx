import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { RouterProvider, createRootRoute, createRoute, createRouter, Outlet, redirect } from '@tanstack/react-router';
import { getMe, listProjects, listProviders, Unauthorized } from './api';
import { lang, t } from './i18n';
import { Login } from './routes/Login';
import { Projects } from './routes/Projects';
import { Failed } from './routes/Failed';
import './index.css';

document.documentElement.lang = lang;

const root = createRootRoute({ component: Outlet });

const pending = () => <div className="grid h-full place-items-center text-sm text-muted">{t.loading}</div>;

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
  loader: async () => {
    try {
      const [me, projects] = await Promise.all([getMe(), listProjects()]);
      return { me, projects };
    } catch (e) {
      if (e instanceof Unauthorized) throw redirect({ to: '/login', search: { error: undefined } });
      throw e;
    }
  },
  component: Projects,
  pendingComponent: pending,
  errorComponent: Failed,
});

const router = createRouter({ routeTree: root.addChildren([home, login]), basepath: '/app' });

declare module '@tanstack/react-router' {
  interface Register { router: typeof router }
}

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <RouterProvider router={router} />
  </StrictMode>,
);
