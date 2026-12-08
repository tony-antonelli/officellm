import { Container, getContainer } from '@cloudflare/containers';

interface Env {
  BOX: DurableObjectNamespace<Box>;
}

export class Box extends Container<Env> {
  defaultPort = 8080;
  sleepAfter = '10m';
}

const PROJECT = /^\/turn\/([A-Za-z0-9-]{8,64})$/;

export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    const m = PROJECT.exec(new URL(req.url).pathname);
    if (!m || req.method !== 'POST') return new Response('Not found', { status: 404 });
    const box = getContainer(env.BOX, m[1]);
    return box.fetch(new Request('http://box/turn', { method: 'POST', headers: { 'content-type': 'application/json' }, body: req.body }));
  },
} satisfies ExportedHandler<Env>;
