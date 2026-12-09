import { Container, getContainer } from '@cloudflare/containers';

interface Env {
  BOX: DurableObjectNamespace<Box>;
}

export class Box extends Container<Env> {
  defaultPort = 8080;
  sleepAfter = '3m';
}

const PROJECT = /^\/(turn|build)\/([A-Za-z0-9-]{8,64})$/;

export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    const m = PROJECT.exec(new URL(req.url).pathname);
    if (!m || req.method !== 'POST') return new Response('Not found', { status: 404 });
    const box = getContainer(env.BOX, m[1] === "build" ? `build:${m[2]}` : m[2]);
    try {
      return await box.fetch(new Request(`http://box/${m[1]}`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: req.body }));
    } catch (e) {
      const full = /maximum number of running container instances/i.test(String((e as Error)?.message ?? e));
      return Response.json({ error: full ? 'capacity' : 'runtime_failed' }, { status: 503 });
    }
  },
} satisfies ExportedHandler<Env>;
