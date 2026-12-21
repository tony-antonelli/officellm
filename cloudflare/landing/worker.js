const ORIGIN = 'https://download.officellm.vn/';
const FALLBACK = 'https://github.com/tony-antonelli/officellm/releases/latest';
const FILES = { mac: 'macos-aarch64', 'mac-intel': 'macos-x86_64', windows: 'windows-x86_64' };

export function latestFile(manifest, key) {
  const versions = Array.isArray(manifest?.versions) ? manifest.versions : [];
  const at = versions.findIndex((v) => v.version === manifest.latest);
  const url = at < 0 ? null : versions.slice(at).find((v) => v.files?.[key]?.url)?.files[key].url;
  return typeof url === 'string' && url.startsWith(ORIGIN) ? url : null;
}

async function download(key, env) {
  let url = null;
  try {
    url = latestFile(await (await env.DOWNLOADS.get('version.json'))?.json(), key);
  } catch (e) {
    console.error('download manifest', e);
  }
  return new Response(null, { status: 302, headers: { location: url ?? FALLBACK, 'cache-control': 'no-store' } });
}

export default {
  async fetch(request, env) {
    const { pathname } = new URL(request.url);
    if (pathname === '/s' || pathname.startsWith('/s/')) return env.SHARE.fetch(request);
    if (pathname === '/app' || pathname.startsWith('/app/')) return env.WEB.fetch(request);
    const name = pathname.match(/^\/dl\/([a-z-]+)$/)?.[1];
    if (name && Object.hasOwn(FILES, name)) return download(FILES[name], env);
    return env.ASSETS.fetch(request);
  },
};
