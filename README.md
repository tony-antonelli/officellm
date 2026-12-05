<p align="center">
  <img src="design/app-icon.png" width="96" alt="OfficeLLM icon">
</p>

<h1 align="center">OfficeLLM</h1>

<p align="center">
  Write documents and slide decks with the AI coding agent already on your machine.
</p>

![OfficeLLM workspace: chat with the agent on the left, live PDF on the right](docs/screenshots/workspace.png)

OfficeLLM is a desktop app for writing reports, theses and presentations together with a local CLI agent
such as Claude Code or Codex CLI. You describe what you want in a chat. The agent edits the LaTeX or HTML
sources in your project folder, and OfficeLLM rebuilds the PDF or the slides each time a file is saved.
Sign in to sync a project and work on it with other people.

## Features

### Writing with an agent

- **Chat with a local agent.** OfficeLLM runs the Claude Code or Codex CLI already installed on your machine
  and shows each file it reads, writes or edits. Math in replies renders with KaTeX.
- **Agents.** Pick which agent writes, or define your own with a name, instructions, runtime and skills.
- **Point at what to change.** Select text in the PDF and press `⌘L`, or press `R` and draw a region. The
  excerpt goes into the chat with its page, section and source lines, so the agent edits the right place.
- **Knowledge.** Attach files, folders or another OfficeLLM project as material the agent must follow.
  When an item changes, the agent is told on its next turn.
- **Images & files.** Add images, documents and links to the project for the agent to use.

### Documents and slides

- **Live PDF.** LaTeX projects compile with Tectonic, which ships inside the installer, and the preview
  updates on every save. The preview has a minimap, find in page and highlights of what changed.
- **Status bar.** The bar at the bottom shows the document type, build status and time of the last build
  (click to rebuild), sync status and transfer progress, and a zoom slider for the PDF.
- **Slides.** Generate a deck from a prompt as HTML slides with entrance animations and step-by-step
  reveals. Edit it in a filmstrip view, pick an element (`V`) or mark a region (`R`) to request a change,
  present full screen with speaker notes, or export one self-contained HTML file.
- **Source editor and history.** Edit sources directly with an outline, see who wrote each line, and
  restore earlier versions saved before and after each agent turn.
- **Templates, skills and plugins.** Start from a report, thesis or slide template. Add agent skills to one
  project or to every project on the machine, and install plugins from the built-in store (for example
  UML diagrams with PlantUML). See [docs/plugins.md](docs/plugins.md) to write one.
- **`.oflm` files.** Save a whole project as one file and open it again on any machine.

### Working together (optional, needs an account)

- **Sync and sharing.** Sync a project to the cloud and invite people as editors, commenters or viewers.
  A read-only project can be forked into a copy of your own.
- **Comments.** Comment on a line of source or a passage in the PDF or slides, reply, resolve and reopen.
  Lines that carry a comment are highlighted in the editor.
- **History and audit log.** The History tab lists every synced version with its author, and a green dot
  marks the one in use. The audit log records who added, changed or removed knowledge, files, skills and
  plugins, and can be filtered by kind or by item.
- **Who changed what.** Each knowledge item, file, skill and plugin shows the avatar of the last person
  who changed it. Press and hold to see who they are; click to open the audit log filtered to that item.

### App

- **Self-update.** The app checks for a new version in the background and installs it in one click.
  Interface fixes can also arrive as a hot update without reinstalling.
- **Help menu.** The Help button at the bottom of the sidebar links to the guide, GitHub and feedback.
- **Vietnamese and English** interface, light and dark themes.

## Screenshots

| Home | Knowledge |
|---|---|
| ![Home screen with document types and recent projects](docs/screenshots/home.png) | ![Knowledge panel with an attached folder and file](docs/screenshots/knowledge.png) |

| Slide editor | Presenter |
|---|---|
| ![Slide editor with filmstrip, stage and speaker notes](docs/screenshots/slides.png) | ![Full-screen presenter revealing bullet points step by step](docs/screenshots/present.png) |

## Requirements

- macOS, Windows or Linux with the [Tauri 2 prerequisites](https://tauri.app/start/prerequisites/)
- Node.js 22 and a stable Rust toolchain
- At least one agent CLI, signed in: [Claude Code](https://docs.anthropic.com/en/docs/claude-code) or
  [Codex CLI](https://github.com/openai/codex)
- For LaTeX projects in development, [Tectonic](https://tectonic-typesetting.github.io/) on your `PATH`
  (installers bundle it)

## Getting started

```bash
npm install
npm run app:dev
```

Cloud sync, sharing, the plugin store and updates talk to the backend in `cloudflare/backend`
(Cloudflare Workers, D1 and R2). Point the app at a deployment by setting `OFFICELLM_API` at build time,
or use `npm run app:dev:stg` with `OFFICELLM_API_STAGING` set. Everything else works offline.

Product analytics (Amplitude) are on only when `VITE_AMPLITUDE_API_KEY` is set, for example in a
`.env.local` file at the repo root. That file is git-ignored.

## Building and releasing

```bash
npm run app:build              # installer for this machine; downloads Tectonic first
npm run app:ship:stg           # bump the version, build mac and Windows, publish the update to staging
npm run app:ship:prod          # same, to production
npm run ui:publish:stg         # publish the current UI as a hot update
```

`app:ship` takes `patch` (default), `minor`, `major` or an exact version, plus `--notes "..."`. If a
build fails, the version goes back to what it was. Updates are signed with the key in
`~/.tauri/officellm-updater.key` (or `TAURI_SIGNING_PRIVATE_KEY`), and publishing needs `ADMIN_TOKEN`,
read from the environment or `cloudflare/backend/.env`. To publish an update you have already built, or to
list, disable or delete releases, use `npm run app:release:stg -- <command>`; see
[cloudflare/backend/README.md](cloudflare/backend/README.md).

## How a project is laid out

An OfficeLLM project is a plain folder you can also open in any editor or put under git:

```
my-report/
├── officellm.json        project manifest: type, main file, knowledge, conversations
├── AGENTS.md             generated guide the agent reads: format rules, knowledge, folder maps
├── main.tex              or deck.json + slides/*.html + theme.css for a slide deck
├── chapters/…
├── resources/            images and files added from the Images & files panel
├── build/                compiled output (main.pdf or deck.html)
├── .claude/              project skills and plugins
└── .officellm/           conversation logs and attachments
```

## Architecture

The core is Rust (`src-tauri/src`), split into `domain`, `application`, `infrastructure` and thin Tauri
`commands`. The UI is React + TypeScript (`src`), with CodeMirror for sources and pdf.js for the preview.
Each document type plugs in as a `DocumentCompiler` (Tectonic for LaTeX, a bundler for HTML slides), and
each agent as an `LlmProvider`. Agents reach OfficeLLM's own tools through a local MCP server. The backend
in `cloudflare/backend` is a Hono app on Cloudflare Workers. See [docs/architecture.md](docs/architecture.md)
for details.

## Development

```bash
npm run build                         # type-check and build the UI
cd src-tauri && cargo test            # Rust tests
cd src-tauri && cargo clippy          # lint
cd cloudflare/backend && npm test     # backend tests
```

## License

OfficeLLM is source-available under the [OfficeLLM License](LICENSE): the Apache License 2.0 with supplementary
terms. You may use, modify and share it, for yourself or inside your organization. Running it as a service for
others, or shipping it inside a commercial product, needs a commercial license; write to support@officellm.vn.
Builds must keep the OfficeLLM name, logo and notices shown in the app, and may not present themselves as the
official OfficeLLM ([TRADEMARKS.md](TRADEMARKS.md)).

The skills, plugins and templates of the OfficeLLM Market are not part of this repository. Third-party software
is listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md). To contribute, see [CONTRIBUTING.md](CONTRIBUTING.md).
