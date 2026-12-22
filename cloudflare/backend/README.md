# OfficeLLM backend

Cloudflare Worker (Hono) for OfficeLLM sign-in and cloud data.

| Binding | Used for |
|---|---|
| D1 `DB` | users, Google/GitHub links, sessions, synced settings |
| KV `KV` | OAuth state (10 minutes), one-time session exchange codes (2 minutes), session cache (5 minutes) |
| R2 `BUCKET` | per-user files under `users/<id>/`; Market skill packages under `market/skills/<id>/<version>.zip`; plugin packages under `market/plugins/<id>/<platform>/<version>.zip` |

## Desktop app sign-in flow

1. The app opens a loopback port `127.0.0.1:<port>`, creates a `state` and a PKCE `verifier`, then opens the browser at
   `GET /auth/<google|github>/start?port=&state=&challenge=`.
2. The Worker stores the request in KV and redirects to Google/GitHub.
3. `GET /auth/<provider>/callback` exchanges the `code` for the profile, creates or links the user (accounts with the same
   verified email are merged), then redirects to `http://127.0.0.1:<port>/callback?code=&state=`.
4. The app calls `POST /auth/exchange {code, verifier, device}` and receives a `token` (`olm_…`). D1 stores only the
   SHA-256 of the token.

## API

- `GET /health`, `GET /auth/providers`
- `POST /auth/logout`
- `GET|PATCH|DELETE /v1/me` (deleting the account also deletes its sessions and R2 files)
- `GET|PUT /v1/me/settings` (JSON object, at most 64 KB)
- `GET /v1/files?prefix=&cursor=`, `PUT|GET|DELETE /v1/files/<path>` (limited by `MAX_UPLOAD_MB`, supports `If-Match`)

Project sync (migration `0003_projects.sql`). Each project has a `head`; each version is a map of
`path → sha256` plus `meta` (name, kind, main file, knowledge, resources). File contents live in R2 at
`projects/<id>/blobs/<sha256>`.

- `GET|POST /v1/projects`, `GET|PATCH|DELETE /v1/projects/<id>` (only the owner can delete)
- `POST /v1/projects/<id>/blobs/missing` `{hashes}` → `{missing}`; `PUT|GET /v1/projects/<id>/blobs/<sha256>`
  (the server checks the SHA-256 of the body)
- `GET /v1/projects/<id>/head` → `{project, head}`; `GET /v1/projects/<id>/versions[/<vid>]`
- `POST /v1/projects/<id>/versions` `{parent, message, meta, files}`: accepted only when `parent` equals the current
  `head`; otherwise returns 409 `{error: "conflict", head}` so the app can merge and push again. Every blob must already
  be uploaded.
- `GET /v1/projects/<id>/members`, `PATCH|DELETE /v1/projects/<id>/members/<uid>` (members can leave on their own; only
  the project owner sees other members' emails)
- `GET /v1/projects/<id>/events?before=&limit=&kind=&actor=`: the project's activity log, newest first, paginated by
  `id`. The server records entries when it receives a new version (compared with the parent version: Knowledge,
  Resources, skills and plugins added, changed or removed, renames, file edits) and on invites, joins, role changes,
  leaves and removals. The `project_events` table is append-only (a trigger blocks `UPDATE`); entries are removed only
  when the whole project is deleted.
- `POST /v1/projects/<id>/invites` `{role}` → `{id, token, role, expiresAt}` (an `inv_…` code, reusable for 7 days);
  `GET /v1/projects/<id>/invites` → the list with `uses` and `expired`; `DELETE /v1/projects/<id>/invites/<id>` revokes;
  `POST /v1/invites/accept` `{token}`
- `POST /v1/projects/<id>/seen` marks the project as seen; `GET /v1/projects` also returns `unread` for each project.
- Line comments (migration `0007_comments.sql`): `GET /v1/projects/<id>/comments?path=` (readable by `viewer`),
  `POST /v1/projects/<id>/comments` `{path, line, body}` and `PATCH|DELETE /v1/projects/<id>/comments/<cid>` (needs
  `commenter`). Authors can edit or delete their own comments; the project owner can delete anyone's comments.
- Roles: `owner` and `editor` can write; `commenter` can comment; `viewer` is read-only. Non-members get 404.
- A version's total content is limited to 200 MB, and each file to 100 MB (`MAX_UPLOAD_MB`). Blobs can be sent
  compressed with `x-blob-encoding: gzip`; the server decompresses them to check the SHA-256, stores the compressed
  copy and returns it with the same header.
- Cleanup: when a project has more than 90 versions, the server keeps the 50 newest plus the last version of each day
  for 30 days, and deletes the other versions and the blobs no version uses (only blobs uploaded more than 1 hour ago,
  so pushes in progress are not affected).
- `GET /v1/projects/<id>/live?device=` (WebSocket, viewer or above): each project is a `ProjectRoom` Durable Object.
  The server sends `{type:"presence", people}` when someone joins, leaves or switches the file they are viewing, and
  `{type:"head", head, author}` after each new version. The client sends `{type:"focus", file}`; `ping` is answered
  with `pong` without waking the DO. Removed members are disconnected with code 4003.

- `GET /v1/market/skills?q=`, `GET /v1/market/skills/<id>`, `GET /v1/market/skills/<id>/archive` (public; the archive
  comes with `x-skill-version` and `x-skill-sha256`, and the app checks the SHA-256 before installing)
- `PUT|DELETE /admin/market/skills/<id>` (needs `Authorization: Bearer <ADMIN_TOKEN>`; the body is a zip file, metadata
  goes in the `x-skill-meta` header; when `ADMIN_TOKEN` is not set, the route returns 404)
- `GET /v1/market/plugins?q=&platform=&lang=`, `GET /v1/market/plugins/<id>`,
  `GET /v1/market/plugins/<id>/archive?platform=<os-arch>` (public). A plugin can have several builds, one per
  platform (`darwin-aarch64`, `windows-x86_64`, …), or a single `any` build; the archive route returns the build for
  the requested platform, falls back to `any`, and otherwise returns 404 `no_build`. Headers: `x-plugin-version`,
  `x-plugin-platform`, `x-plugin-sha256`.
- `PUT /admin/market/plugins/<id>?platform=<os-arch|any>` (metadata in the `x-plugin-meta` header, at most 95 MB),
  `DELETE /admin/market/plugins/<id>/archive?platform=`, `DELETE /admin/market/plugins/<id>`. Publishing a new version
  deletes the builds of the previous version.

- `GET /v1/app/release/<os-arch>/<running version>?channel=stable` (public, migration `0009_app_releases.sql`):
  returns JSON in the Tauri updater format (`version`, `notes`, `pub_date`, `url`, `signature`) when a newer version
  exists for that platform, otherwise 204. `GET /v1/app/releases/<id>/<file name>` serves the update file.
- `GET|PUT /admin/app/releases` (the body is the update file, metadata in the `x-release-meta` header, at most 95 MB),
  `PATCH|DELETE /admin/app/releases/<id>` (`{enabled, notes}`).

All other `/v1/*` routes need `Authorization: Bearer <token>`.

## Market content

Skills, plugins, templates and the slide kit live in the private repo `officellm-plugins`, mounted as the `content/`
submodule. The publish scripts read their catalogs from `content/cloudflare/backend/scripts/` and resolve source folders
relative to that folder. Without the submodule the app still builds and the tests that need the content are skipped.

```bash
git submodule update --init content
```

## Market skills

`content/cloudflare/backend/scripts/market-skills.json` lists the skills published to the Market (title, summary, tags) and their source folders.
The version is `1.0.0-<first 8 characters of the content sha256>`, so only skills that changed get a new version.

```bash
npx wrangler secret put ADMIN_TOKEN --env staging
MARKET_API=https://officellm-api-staging.<subdomain>.workers.dev ADMIN_TOKEN=<token> npm run market:publish
npm run market:publish -- --dry-run
npm run market:publish -- --only=academic-prose
```

## Market plugins

`content/cloudflare/backend/scripts/market-plugins.json` lists the plugins (default source folder
`content/resources/plugins/<id>`, each with a
`plugin.json`). If the folder has `platforms/<os-arch>/`, each of those subfolders is merged with the common files into
a separate build (usually to ship a `bin/` per operating system); otherwise a single `any` build is published.

```bash
npm run db:migrate:staging
MARKET_API=https://officellm-api-staging.<subdomain>.workers.dev ADMIN_TOKEN=<token> npm run market:plugins
npm run market:plugins -- --dry-run --only=uml
```

## App updates

The app checks for a new version 20 seconds after launch and then every 6 hours, and shows an "Update and restart"
notice; Settings → About also has a check button. Update packages are signed with the private key at
`~/.tauri/officellm-updater.key` (not in the repo; if the key is lost, installed copies can no longer receive updates);
the public key is in `src-tauri/tauri.conf.json`. The `app:build*` commands use this key automatically and also produce
`.app.tar.gz`/`-setup.exe` files with their `.sig`.

One command runs the whole process: bump the version, build the installers (on macOS, the mac build and the Windows
build through `cargo-xwin`), then publish the update packages. If the build fails, the version is restored.
`ADMIN_TOKEN` is read from the environment or `cloudflare/backend/.env`; the API address comes from
`OFFICELLM_API_STAGING` or `PUBLIC_URL` in `wrangler.jsonc`.

```bash
npm run app:ship:stg -- --notes "Fix plugin sync"
npm run app:ship:stg -- minor --notes "..."
npm run app:ship:stg -- 0.2.0 --targets windows
npm run app:ship:stg -- --dry-run
```

Individual steps when needed:

```bash
npm run app:release -- bump 0.1.2
npm run app:build:stg
set -a && . cloudflare/backend/.env && set +a && npm run app:release:stg -- publish --notes "..."
npm run app:release:stg -- list
```

Clients only accept a version greater than the one they run, so every release must bump the version. Disable a bad
release with `npm run app:release:stg -- disable <id>`; clients that have not updated yet get the highest version still
enabled.

### Production releases from GitHub

Merging a version bump to `main` runs `.github/workflows/release.yml`: it builds the apps, publishes the GitHub release,
then copies the same files to `download.officellm.vn` and the update server. The landing links `/dl/mac`,
`/dl/mac-intel` and `/dl/windows` always lead to the latest version in `version.json`. Put the release notes for the new
version in `packaging/release-notes.json` in the same pull request.

The last step needs these secrets in the `production` environment; without them the release stays on GitHub only:

| Secret | Value |
|---|---|
| `APPLE_CERTIFICATE` | The signing certificate with its private key, as a base64 encoded `.p12` |
| `APPLE_CERTIFICATE_PASSWORD` | Password of the `.p12` |
| `ADMIN_TOKEN` | Admin token of the production backend |
| `CLOUDFLARE_API_TOKEN` | Must be able to edit Workers R2 Storage |

To test them without releasing anything, run the workflow by hand on `main` with `check`.

## Running locally

```bash
npm install
cp .dev.vars.example .dev.vars
npm run db:migrate:local
npm run dev
```

The desktop app calls the staging API by default, so dev builds work without a local server. Set `OFFICELLM_API` (at
build time or at run time) to point it at another server, for example `OFFICELLM_API=http://127.0.0.1:8787` for
`wrangler dev`.

## Environments

| | local | staging | production |
|---|---|---|---|
| Worker | `wrangler dev` | `officellm-api-staging` (workers.dev) | `officellm-api-production` (custom domain `api.<domain>`) |
| D1 | `officellm` | `officellm-staging` | `officellm-production` |
| KV | local | staging KV | production KV |
| R2 | `officellm-files` | `officellm-files-staging` | `officellm-files-production` |
| Session lifetime | 90 days | 30 days | 90 days |

Each environment has its own resources, secrets and OAuth apps. Bindings in `env.*` are not inherited from the top-level
configuration.

## Deploying staging

Authenticate Wrangler with `npx wrangler login`, or in CI set `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` (the
token needs Edit access to Workers Scripts, D1, Workers KV Storage and Workers R2 Storage).

```bash
npx wrangler d1 create officellm-staging
npx wrangler kv namespace create officellm-staging
npx wrangler r2 bucket create officellm-files-staging
```

In `wrangler.jsonc`, under `env.staging`, replace `REPLACE_STAGING_D1_ID`, `REPLACE_STAGING_KV_ID` and
`REPLACE_SUBDOMAIN` (the account's workers.dev subdomain, shown by `npx wrangler whoami` or on the dashboard).

Create separate OAuth apps for staging with the callbacks
`https://officellm-api-staging.<subdomain>.workers.dev/auth/google/callback` (Google, Web application type) and
`.../auth/github/callback` (GitHub OAuth App; each app has only one callback URL).

```bash
npx wrangler secret put GOOGLE_CLIENT_ID --env staging
npx wrangler secret put GOOGLE_CLIENT_SECRET --env staging
npx wrangler secret put GITHUB_CLIENT_ID --env staging
npx wrangler secret put GITHUB_CLIENT_SECRET --env staging
npm run db:migrate:staging
npm run deploy:staging
```

The Google or GitHub pair can be left empty; a provider without secrets does not appear in `/auth/providers`.

Build the app against staging (from the repo root):

```bash
OFFICELLM_API_STAGING=https://officellm-api-staging.<subdomain>.workers.dev npm run app:build:stg
```

## Deploying production

Same as staging with the `production` suffix, `--env production`, `npm run db:migrate:production` and
`npm run deploy:production`. Replace `REPLACE_DOMAIN` with a domain added to Cloudflare; the Worker is bound to the
custom domain `api.<domain>`. Build the app with `OFFICELLM_API_PRODUCTION=https://api.<domain> npm run app:build:prod`.

## Testing

```bash
npm run typecheck
npm test
```
