import { withBridge } from './bridge';

interface Env {
  ASSETS: Fetcher;
  API_URL: string;
}

type Info = { name: string; kind: string; updatedAt: number; build: { kind: string } | null };

const TOKEN = /^shr_[A-Za-z0-9_-]{16,64}$/;
const STATIC = /^\/s\/(assets\/|favicon\.ico$|icon\.png$)/;
const OG_IMAGE = 'https://officellm.vn/assets/og-vi.png';

const escape = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

async function proxy(env: Env, req: Request, path: string) {
  const headers = new Headers();
  const etag = req.headers.get('if-none-match');
  if (etag) headers.set('if-none-match', etag);
  headers.set('sec-fetch-dest', 'iframe');
  const res = await fetch(`${env.API_URL}${path}`, { headers, cf: { cacheTtl: 0 } });
  const out = new Headers(res.headers);
  out.delete('set-cookie');
  out.delete('x-frame-options');
  out.delete('cross-origin-resource-policy');
  out.append('content-security-policy', "frame-ancestors 'self'");
  return new Response(res.body, { status: res.status, headers: out });
}

async function openRemote(env: Env, req: Request, token: string) {
  if (req.headers.get('origin') !== new URL(req.url).origin) return Response.json({ error: 'forbidden' }, { status: 403 });
  const res = await fetch(`${env.API_URL}/v1/shared/${token}/remote`, { method: 'POST' });
  return new Response(res.body, { status: res.status, headers: { 'content-type': 'application/json', 'cache-control': 'no-store' } });
}

async function page(env: Env, req: Request, token: string) {
  const shell = await env.ASSETS.fetch(new URL('/s/', req.url));
  const info = await fetch(`${env.API_URL}/v1/shared/${token}`)
    .then((r) => (r.ok ? (r.json() as Promise<Info>) : null))
    .catch(() => null);
  const title = info ? `${info.name} · OfficeLLM` : 'OfficeLLM';
  const description = !info
    ? 'Liên kết không còn tồn tại.'
    : info.kind === 'slides'
      ? 'Bộ slide chia sẻ từ OfficeLLM. Xem và trình chiếu ngay trên trình duyệt.'
      : 'Tài liệu chia sẻ từ OfficeLLM. Xem ngay trên trình duyệt.';
  const meta = [
    ['og:type', 'website'],
    ['og:site_name', 'OfficeLLM'],
    ['og:title', title],
    ['og:description', description],
    ['og:url', new URL(req.url).origin + new URL(req.url).pathname],
    ['og:image', OG_IMAGE],
    ['twitter:card', 'summary_large_image'],
  ].map(([k, v]) => `<meta ${k.startsWith('twitter') ? 'name' : 'property'}="${k}" content="${escape(v)}">`).join('');
  const res = new HTMLRewriter()
    .on('title', { element: (e) => { e.setInnerContent(title); } })
    .on('head', { element: (e) => { e.append(`<meta name="description" content="${escape(description)}">${meta}`, { html: true }); } })
    .transform(shell);
  const headers = new Headers(res.headers);
  headers.set('cache-control', 'no-store');
  headers.set('referrer-policy', 'no-referrer');
  return new Response(res.body, { status: info ? 200 : 404, headers });
}

async function route(req: Request, env: Env): Promise<Response> {
    const url = new URL(req.url);
    const remote = url.pathname.match(/^\/s\/([^/]+)\/remote$/)?.[1];
    if (req.method === 'POST' && remote && TOKEN.test(remote)) return openRemote(env, req, remote);
    if (req.method !== 'GET' && req.method !== 'HEAD') return new Response('Method not allowed', { status: 405 });
    if (STATIC.test(url.pathname)) return env.ASSETS.fetch(req);
    const parts = url.pathname.split('/').filter(Boolean);
    if (parts[0] !== 's' || !parts[1] || !TOKEN.test(parts[1])) return env.ASSETS.fetch(new URL('/s/', req.url));
    const token = parts[1];
    if (parts.length === 2) return page(env, req, token);
    if (parts.length === 3 && parts[2] === 'api') return proxy(env, req, `/v1/shared/${token}`);
    if (parts.length === 3 && parts[2] === 'file') {
      const res = await proxy(env, req, `/v1/shared/${token}/file`);
      const dest = req.headers.get('sec-fetch-dest');
      const html = (res.headers.get('content-type') ?? '').startsWith('text/html');
      if (html && dest !== 'iframe' && dest !== 'empty') {
        await res.body?.cancel();
        return Response.redirect(new URL(`/s/${token}`, req.url).toString(), 302);
      }
      return html && url.searchParams.has('present') ? withBridge(res) : res;
    }
    return new Response('Not found', { status: 404 });
}

export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    const res = await route(req, env);
    const out = new Response(res.body, res);
    out.headers.set('x-robots-tag', 'noindex, nofollow, noarchive');
    return out;
  },
} satisfies ExportedHandler<Env>;
