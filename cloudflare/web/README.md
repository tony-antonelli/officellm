# OfficeLLM web

Runs at `/app` on officellm.vn. The worker keeps the session in an HttpOnly cookie and proxies `/app/api/v1/*` to the API through the `API` service binding.

## Local development

Run each in its own terminal:

```bash
cd ../backend && npm run db:migrate:local && npm run dev -- --port 8787 --inspector-port 9330
npm run dev:worker
npm run dev
```

Then sign in without OAuth:

```bash
npm run dev:login
```

Open the printed link. It creates a `Dev User` session in the local D1 database. The dev sign-in route only works when `.dev.vars` sets `DEV_LOGIN=1`, which is never deployed.
