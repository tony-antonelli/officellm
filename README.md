<div align="center">

<img src="design/app-icon.png" width="96" alt="OfficeLLM">

# OfficeLLM

**Your coding agent, now writing your documents.**

OfficeLLM is a desktop app for writing theses, reports, papers and slide decks with the AI agent already
installed on your machine. You talk; the agent edits the LaTeX or HTML sources; the PDF rebuilds on every save.

[![Build](https://github.com/tony-antonelli/officellm/actions/workflows/build.yml/badge.svg)](https://github.com/tony-antonelli/officellm/actions/workflows/build.yml)
[![License](https://img.shields.io/badge/license-OfficeLLM%20License-blue)](LICENSE)
[![Stars](https://img.shields.io/github/stars/tony-antonelli/officellm?style=flat)](https://github.com/tony-antonelli/officellm/stargazers)

<a href="https://apps.microsoft.com/detail/9NJPMB0S0MTD?referrer=appbadge&mode=direct"><img src="https://get.microsoft.com/images/en-us%20dark.svg" width="200" alt="Get it from Microsoft"></a>

[Website](https://officellm.vn/en) · [Download](https://officellm.vn/download) · [Architecture](docs/architecture.md) · [Writing plugins](docs/plugins.md) · [Contributing](CONTRIBUTING.md)

</div>

<p align="center">
  <img src="docs/screenshots/workspace.png" alt="The OfficeLLM workspace: chat with the agent on the left, the live PDF on the right" width="100%">
</p>

---

## What is OfficeLLM?

Agents such as Claude Code and Codex are very good at editing a folder of text files. A thesis or a report in
LaTeX is exactly that, but working on one with an agent in a terminal means switching to a PDF viewer after every
change, copying page numbers back into the prompt, and explaining the formatting rules again in each session.

OfficeLLM puts the chat, the sources and the compiled document in one window. The agent works on a plain project
folder on your disk, OfficeLLM compiles it as soon as a file changes, and you point at the page or region you want
changed instead of describing where it is. Your formatting rules, reference material and templates stay attached
to the project, so every session starts with the same context.

### When it fits

- **Long structured documents**: graduation theses, internship and project reports, research papers, essays,
  where the formatting rules are strict and the content changes over weeks.
- **Slide decks** for a defense or a talk, generated from the document or from a prompt, edited and presented in
  the same app.
- **Spreadsheets** for budgets, gradebooks and task trackers, with CSV data and Excel-style formulas.
- **You already use an agent CLI** and want it to write documents as well as code, with your own subscription and
  on your own machine.
- **A small group works on one document**: a student and an advisor, or a team writing a report together.

### When it doesn't

- You need a WYSIWYG word processor and never want to see the source of your document.
- Your organization requires that no document text leaves your machines: the agent you choose sends your prompts
  and the files it reads to its provider.

---

## Write with your agent.

*Describe the change. Watch the agent make it. Read the result in the PDF.*

- **The agent you already have.** OfficeLLM runs Claude Code, Codex CLI, GitHub Copilot CLI or Gemini CLI from your
  machine, signed in with your own account, and shows every file it reads, writes or edits.
- **Agents with a role.** Give an agent a name, instructions, a runtime and a set of skills, and pick which one
  writes.
- **Knowledge it must follow.** Attach files, folders or another OfficeLLM project. When one changes, the agent is
  told on its next turn.
- **Safe by default.** Edits inside the project are approved automatically; commands that reach outside the
  project, the network or your system still ask first.

## Point at what to change.

*No more "the second paragraph on page fourteen".*

<p align="center">
  <img src="docs/screenshots/knowledge.png" alt="The Knowledge panel with an attached folder and a file" width="100%">
</p>

- **Select and send.** Select text in the PDF and press `⌘L`. The excerpt reaches the chat with its page, section
  and source lines.
- **Draw a region.** Press `R` and draw over a figure, a table or a page header; the agent receives the image and
  where it sits in the source.
- **Live PDF.** LaTeX compiles with Tectonic, which ships inside the installer. The preview has a minimap, find in
  page and highlights of what changed since the last build.
- **History.** Every agent turn saves a version before and after; open one to see what it changed, or restore it.

## From document to slides.

*The same project, presented.*

<p align="center">
  <img src="docs/screenshots/slides.png" alt="The slide editor with a filmstrip, the stage and speaker notes" width="100%">
</p>

- **Decks from a prompt.** Generate HTML slides with entrance animations and step-by-step reveals.
- **Edit by pointing.** Pick an element (`V`) or mark a region (`R`) and ask for the change.
- **Present.** Full screen with speaker notes, or export one self-contained HTML file.
- **Short videos.** Build a vertical reel in HTML and export it to MP4.
- **Start from Word.** Turn an existing `.docx` into a LaTeX project in your template, with the places to check
  marked for you.

## Work together.

*Optional, and only when you sign in.*

- **Sync and share.** Invite people as editors, commenters or viewers. A read-only project can be forked into a copy
  of your own.
- **Comments.** Comment on a line of source or a passage in the PDF or slides; reply, resolve and reopen.
- **Audit log.** See who added, changed or removed knowledge, files, skills and plugins, and when.
- **One file.** Save a whole project as an `.oflm` file and open it on any machine.

## Extend it.

- **Skills** teach the agent a format, a style guide or a workflow, for one project or for every project.
- **Plugins** add commands, panels and tools, such as UML diagrams with PlantUML or an overlap check against your
  references. See [docs/plugins.md](docs/plugins.md) to write one.
- **Templates** give a new project its structure and formatting from the first minute.

Skills, plugins and templates are installed from the built-in Market. The Market's own content is published
separately and is not part of this repository.

---

## Get started

On Windows, install OfficeLLM from the **[Microsoft Store](https://apps.microsoft.com/detail/9NJPMB0S0MTD?referrer=appbadge&mode=direct)**.
On macOS, or for the Windows installer, download it from **[officellm.vn/download](https://officellm.vn/download)**.
The app updates itself.

Then install and sign in to at least one agent CLI:

| Agent | Install |
|---|---|
| Claude Code | [docs.anthropic.com/claude-code](https://docs.anthropic.com/en/docs/claude-code) |
| Codex CLI | [github.com/openai/codex](https://github.com/openai/codex) |
| GitHub Copilot CLI | [github.com/github/copilot-cli](https://github.com/github/copilot-cli) |
| Gemini CLI | [github.com/google-gemini/gemini-cli](https://github.com/google-gemini/gemini-cli) |

### Build from source

You need the [Tauri 2 prerequisites](https://tauri.app/start/prerequisites/), Node.js 22, a stable Rust toolchain
and, for LaTeX projects, [Tectonic](https://tectonic-typesetting.github.io/) on your `PATH`. Linux works from
source.

```bash
git clone https://github.com/tony-antonelli/officellm.git
cd officellm
npm install
npm run tauri dev
```

Sync, sharing, the Market and updates talk to the backend in [`cloudflare/backend`](cloudflare/backend/README.md)
(Cloudflare Workers, D1, R2); set `OFFICELLM_API` to point a build at your deployment. Everything else works
offline. Analytics are off unless `VITE_AMPLITUDE_API_KEY` is set.

---

## How a project is laid out

A project is a plain folder. Open it in any editor or put it under git.

```
my-report/
├── officellm.json        project manifest: type, main file, knowledge, conversations
├── AGENTS.md             generated guide the agent reads: format rules, knowledge, folder map
├── main.tex              or deck.json + slides/*.html + theme.css for a deck
├── chapters/…
├── resources/            images and files added from the Images & files panel
├── build/                compiled output (main.pdf, deck.html, reel.mp4)
├── .claude/              project skills and plugins
└── .officellm/           conversations, attachments and history
```

For a spreadsheet project, `book.json` is the main file:

```
my-budget/
├── officellm.json        project manifest
├── book.json             workbook title, sheet files and layout
├── sheets/              one CSV per sheet, with data and formulas
└── build/book.json       calculated values (generated)
```

## Architecture

The core is Rust (`src-tauri/src`), split into `domain`, `application`, `infrastructure` and thin Tauri
`commands`. The interface is React and TypeScript (`src`), with CodeMirror for sources and PDF.js for the preview.
Each document type plugs in as a `DocumentCompiler` (Tectonic for LaTeX, a bundler for HTML slides) and each agent
as an `LlmProvider`; agents reach OfficeLLM's own tools through a local MCP server. The backend is a Hono app on
Cloudflare Workers. Details in [docs/architecture.md](docs/architecture.md).

## Development

```bash
npm run build                                  # type-check and build the interface
cd src-tauri && cargo clippy && cargo test     # Rust lint and tests
cd cloudflare/backend && npm test              # backend tests
```

Maintainers with access to the Market content run `git submodule update --init content` and use `npm run app:dev`
and `npm run app:build`, which bundle it. Release steps are in
[cloudflare/backend/README.md](cloudflare/backend/README.md#app-updates).

## Contributing

Issues and pull requests are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first; every commit needs a
`Signed-off-by` line. Report security issues privately as described in [SECURITY.md](SECURITY.md).

## License

OfficeLLM is source-available under the [OfficeLLM License](LICENSE), the Apache License 2.0 with supplementary
terms. You may use, modify and share it, for yourself or inside your organization. Running it as a service for
others, or shipping it inside a commercial product, needs a commercial license: write to support@officellm.vn.
Builds must keep the OfficeLLM name, logo and notices shown in the app, and may not present themselves as the
official OfficeLLM ([TRADEMARKS.md](TRADEMARKS.md)). Third-party software is listed in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
