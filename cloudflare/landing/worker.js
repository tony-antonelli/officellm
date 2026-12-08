export default {
  async fetch(request, env) {
    const { pathname } = new URL(request.url);
    if (pathname === '/s' || pathname.startsWith('/s/')) return env.SHARE.fetch(request);
    if (pathname === '/app' || pathname.startsWith('/app/')) return env.WEB.fetch(request);
    return env.ASSETS.fetch(request);
  },
};
