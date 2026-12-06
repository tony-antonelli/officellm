import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { RouterProvider, createRootRoute, createRoute, createRouter, Outlet } from '@tanstack/react-router';
import { SharePage } from './routes/SharePage';
import { Gone } from './routes/Gone';
import { loadShare } from './api';
import { lang, t } from './i18n';

document.documentElement.lang = lang;
import './index.css';


const root = createRootRoute({ component: Outlet, notFoundComponent: Gone });

const share = createRoute({
  getParentRoute: () => root,
  path: '/s/$token',
  loader: ({ params }) => loadShare(params.token),
  component: SharePage,
  pendingComponent: () => <div className="grid h-full place-items-center text-sm text-muted">{t.loading}</div>,
  errorComponent: Gone,
});

const router = createRouter({ routeTree: root.addChildren([share]) });

declare module '@tanstack/react-router' {
  interface Register { router: typeof router }
}

createRoot(document.getElementById('root')!).render(
  <StrictMode>
    <RouterProvider router={router} />
  </StrictMode>,
);
