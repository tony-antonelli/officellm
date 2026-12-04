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

## Features

- **Chat with a local agent.** OfficeLLM runs the Claude Code or Codex CLI already installed on your machine
  and shows each file it reads, writes or edits.
- **Live PDF.** LaTeX projects compile locally with Tectonic, and the preview updates on every save.
- **Point at what to change.** Select text in the PDF and press `⌘L`, or press `R` and draw a region. The
  excerpt goes into the chat with its page, section and source lines, so the agent edits the right place.
- **Sources of truth.** Attach files, folders or another OfficeLLM project as knowledge the agent must
  follow. When a source changes, the agent is told on its next turn.
- **Slides.** Generate a deck from a prompt as HTML slides with entrance animations and step-by-step
  reveals. Edit it in a filmstrip view, pick an element (`V`) or mark a region (`R`) to request a change,
  present full screen with speaker notes, or export one self-contained HTML file.
- **Templates and skills.** Start from a report, thesis or slide template, and add agent skills per project.
- **Source editor and history.** Edit sources directly with an outline, and restore earlier versions saved
  before and after each agent turn.
- **Sync and sharing (optional).** Sign in to sync a project to the cloud and invite people as editors,
  commenters or viewers.

## Screenshots

| Home | Sources of truth |
|---|---|
| ![Home screen with document types and recent projects](docs/screenshots/home.png) | ![Sources of truth panel with an attached folder and file](docs/screenshots/knowledge.png) |

| Slide editor | Presenter |
|---|---|
| ![Slide editor with filmstrip, stage and speaker notes](docs/screenshots/slides.png) | ![Full-screen presenter revealing bullet points step by step](docs/screenshots/present.png) |

## Requirements

- macOS, Windows or Linux with the [Tauri 2 prerequisites](https://tauri.app/start/prerequisites/)
- Node.js 22 and a stable Rust toolchain
- [Tectonic](https://tectonic-typesetting.github.io/) on your `PATH` for LaTeX projects
- At least one agent CLI, signed in: [Claude Code](https://docs.anthropic.com/en/docs/claude-code) or
  [Codex CLI](https://github.com/openai/codex)

## Getting started

```bash
npm install
npm run app:dev
```

Build an installer:

```bash
npm run app:build
```

Cloud sync talks to the backend in `cloudflare/backend` (Cloudflare Workers + D1). Point the app at a
deployment by setting `OFFICELLM_API` at build time, or use `npm run app:dev:stg` with
`OFFICELLM_API_STAGING` set. Everything else works offline.

## How a project is laid out

An OfficeLLM project is a plain folder you can also open in any editor or put under git:

```
my-report/
├── officellm.json        project manifest: type, main file, sources of truth, conversations
├── AGENTS.md             generated guide the agent reads: format rules, sources, folder maps
├── main.tex              or deck.json + slides/*.html + theme.css for a slide deck
├── chapters/…
├── resources/            images and files added from the Resources panel
├── build/                compiled output (main.pdf or deck.html)
└── .officellm/           conversation logs and attachments
```

## Architecture

The core is Rust (`src-tauri/src`), split into `domain`, `application`, `infrastructure` and thin Tauri
`commands`. The UI is React + TypeScript (`src`), with CodeMirror for sources and pdf.js for the preview.
Each document type plugs in as a `DocumentCompiler` (Tectonic for LaTeX, a bundler for HTML slides), and
each agent as an `LlmProvider`. See [docs/architecture.md](docs/architecture.md) for details.

## Development

```bash
npm run build                         # type-check and build the UI
cd src-tauri && cargo test            # Rust tests
cd src-tauri && cargo clippy          # lint
```
