import { Hono } from 'hono';
import { secureHeaders } from 'hono/secure-headers';
import type { AppEnv } from './env';
import { CONSOLE_HTML } from './console';
import { auth } from './routes/auth';
import { appUpdates, bundlesAdmin } from './routes/bundles';
import { files } from './routes/files';
import { catalog, catalogAdmin } from './routes/catalog';
import { market, marketAdmin } from './routes/market';
import { me } from './routes/me';
import { plugins, pluginsAdmin } from './routes/plugins';
import { appReleases, releasesAdmin } from './routes/releases';
import { invites, projects } from './routes/projects';

const app = new Hono<AppEnv>();

app.use('*', secureHeaders());

app.get('/health', (c) => c.json({ ok: true }));

app.route('/auth', auth);
app.route('/v1/me', me);
app.route('/v1/files', files);
app.route('/v1/market', market);
app.route('/v1/market', catalog);
app.route('/v1/market', plugins);
app.route('/v1/projects', projects);
app.route('/v1/invites', invites);
app.route('/admin/market', marketAdmin);
app.route('/admin/market', catalogAdmin);
app.route('/admin/market', pluginsAdmin);
app.route('/v1/app', appUpdates);
app.route('/admin/app', bundlesAdmin);
app.route('/v1/app', appReleases);
app.route('/admin/app', releasesAdmin);
app.get('/admin/console', (c) => {
  c.header('cache-control', 'no-store');
  return c.html(CONSOLE_HTML);
});

app.notFound((c) => c.json({ error: 'not_found' }, 404));

app.onError((err, c) => {
  console.error('unhandled error', c.req.method, c.req.path, err.message);
  return c.json({ error: 'internal_error' }, 500);
});

export { ProjectRoom } from './room';

export default app;
