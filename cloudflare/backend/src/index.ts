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
import { shared } from './routes/shared';
import { notifications } from './routes/notifications';
import { agentProxy } from './routes/agent';
import { remote, remotePage } from './routes/remote';
import { devices } from './routes/devices';
import { free } from './routes/free';
import { LOGO_PNG } from './logo';

const app = new Hono<AppEnv>();

app.use('*', secureHeaders());

app.get('/health', (c) => c.json({ ok: true }));

const logo = Uint8Array.from(atob(LOGO_PNG), (ch) => ch.charCodeAt(0));
const ID = /^[A-Za-z0-9-]{1,64}$/;
const TOKEN = /^inv_[A-Za-z0-9_-]{8,128}$/;

const openPage = (link: string, heading: string) => `<!doctype html><html lang="vi"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="refresh" content="0;url=${link}"><title>Mở trong OfficeLLM</title></head>
<body style="margin:0;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Helvetica,Arial,sans-serif;color:#24292f;background:#fff">
<div style="max-width:420px;margin:18vh auto 0;padding:0 20px;text-align:center">
<img src="/assets/logo.png" width="44" height="44" alt="" style="border-radius:10px">
<p style="margin:18px 0 6px;font-size:16px;font-weight:600">${heading}</p>
<p style="margin:0 0 22px;font-size:13px;color:#57606a">Nếu ứng dụng không tự mở, bấm nút bên dưới.</p>
<a href="${link}" style="display:inline-block;padding:9px 18px;border-radius:8px;background:#24292f;color:#fff;font-size:14px;font-weight:600;text-decoration:none">Mở OfficeLLM</a>
<p style="margin:22px 0 0;font-size:12px;color:#8c959f">Chưa cài OfficeLLM? <a href="https://officellm.vn/download" style="color:#2f5bea">Tải về</a></p>
</div></body></html>`;

app.get('/open/comment', (c) => {
  const p = c.req.query('p') ?? '';
  const id = c.req.query('c') ?? '';
  if (!ID.test(p) || !ID.test(id)) return c.text('Liên kết không hợp lệ.', 400);
  c.header('cache-control', 'no-store');
  return c.html(openPage(`officellm://comment?project=${p}&comment=${id}`, 'Đang mở bình luận trong OfficeLLM…'));
});
app.get('/open/invite', (c) => {
  const t = c.req.query('t') ?? '';
  if (!TOKEN.test(t)) return c.text('Liên kết không hợp lệ.', 400);
  c.header('cache-control', 'no-store');
  c.header('referrer-policy', 'no-referrer');
  return c.html(openPage(`officellm://invite?token=${t}`, 'Đang mở lời mời trong OfficeLLM…'));
});
app.get('/assets/logo.png', (c) => c.body(logo, 200, { 'content-type': 'image/png', 'cache-control': 'public, max-age=86400' }));

app.route('/auth', auth);
app.route('/v1/me', me);
app.route('/v1/files', files);
app.route('/v1/market', market);
app.route('/v1/market', catalog);
app.route('/v1/market', plugins);
app.route('/v1/agent', agentProxy);
app.route('/v1/projects', projects);
app.route('/v1/invites', invites);
app.route('/v1/notifications', notifications);
app.route('/v1/free', free);
app.route('/v1/shared', shared);
app.route('/v1/remote', remote);
app.route('/r', remotePage);
app.route('/v1/devices', devices);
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
export { RemoteRoom } from './remote';
export { DeviceHub } from './devices';

export default app;
