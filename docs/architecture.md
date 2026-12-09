# OfficeLLM architecture

OfficeLLM is a desktop app (Tauri 2) for writing documents with an LLM agent installed on the user's machine
(Claude Code, Codex CLI, GitHub Copilot CLI, Gemini CLI). The core is written in Rust and the interface in
React + TypeScript.

## Rust core (`src-tauri/src`)

The core follows a clean architecture. Dependencies point inward only: an outer layer knows the inner ones, an
inner layer never knows the outer ones.

```
commands/        thin Tauri commands: convert arguments, call a service      (knows Tauri)
   │
application/     use cases: ProjectService, BuildService, ChatService        (knows only domain + ports)
   │      ╲
domain/   ports.rs   models and pure rules │ traits for the outside world
              ▲
infrastructure/  concrete implementations of the ports: file system, Tectonic, LLM CLIs, notify, Tauri events
```

| Path | Contents |
|---|---|
| `domain/project.rs` | `Manifest`, `Truth`, `Resource`, `Conversation`; every change goes through `Manifest::apply(Change)` |
| `domain/chat.rs` | `ChatEvent` (live events, field `k`), `LogEntry` (history, field `kind`), `FileRef` |
| `domain/build.rs` | `BuildState`, `BuildStatus`, `CompileOutput` |
| `domain/catalog.rs` | `Template`, `Recent`, `LlmInfo`, `FileStat`, `SourceFile` |
| `ports.rs` | `ProjectStore`, `RecentStore`, `TemplateCatalog`, `DocumentCompiler`, `FileWatcher`, `EventSink`, `LlmProvider`, `TurnSink`, `TurnHandle` |
| `application/projects.rs` | creates and opens projects; turns a `ProjectCommand` (from the interface, with IO) into a pure `Change` |
| `application/builds.rs` | one build queue per project; groups file changes within 350 ms into a single build |
| `application/chat.rs` | sends a turn, the context block of the first turn, `TurnRecorder` (folds the stream into history), permissions, stopping |
| `application/scope.rs` | decides which tool calls stay inside the project and can be approved without asking |
| `application/guide.rs` | generates AGENTS.md and the context block (pure functions) |
| `application/registry.rs` | `Compilers` (by document kind), `Llms` (by id) |
| `infrastructure/fs_store.rs` | `officellm.json`, `.officellm/conversations/*.jsonl`, `.officellm/attachments/`, `resources/` |
| `infrastructure/tectonic.rs` | the `docs` kind: LaTeX compiled with Tectonic |
| `infrastructure/slides.rs`, `reels.rs` | the `slides` and `reels` kinds: HTML decks and short videos |
| `infrastructure/sheets.rs` | the `sheets` kind: CSV workbooks calculated with IronCalc |
| `infrastructure/llm/` | `claude.rs`, `codex.rs`, `copilot.rs`, `gemini.rs`: pure parsers (JSON lines in, `Step` out) + `process.rs`, which runs the process |
| `lib.rs` | composition root: `compose` wires the implementations into the services |

Errors go through `error::AppError` and reach the interface as a string.

## Interface (`src`)

```
app/        App: chooses between Home and the project workspace
features/   home · workspace · chat · pdf · slides · reels · library · …   (one folder per feature)
shared/     api/client.ts (calls into the Rust core), api/events.ts (events), types.ts, format.ts, llm.ts, ui/
styles/
```

- Only `shared/api` calls `invoke`/`listen`. Command names and types match `src-tauri/src/commands` and `domain`.
- `features/workspace/Workspace.tsx` only assembles; state lives in hooks: `useProject`, `useChatSessions`,
  `useFileDrop`, `useSplit`.
- `features/chat/threadEvents.ts` renders `ChatEvent`s into the `Thread`; it does not care which LLM produced them.
- `features/chat/attachments.ts` turns a text selection, a drawn region or files into a message (pure functions).

## Extending

### Add an LLM

1. Create `src-tauri/src/infrastructure/llm/<name>.rs` and implement `LlmProvider`:
   - `info()` calls `detect(...)`;
   - `start()` builds the arguments, spawns the process, sends the message, then calls `proc.run(sink, reply, parser)`;
   - write `Parser::line(&Value) -> Vec<Step>`, which turns each JSON line of the CLI into `ChatEvent`s, with tests.
2. Register the provider in `registry()` in `infrastructure/llm/mod.rs`.

The application layer and the interface need no changes: history, permissions and run state all work on
`ChatEvent`s.

### Add a document kind

1. Implement `DocumentCompiler` for the new kind in `infrastructure/` (how to compile, which source files trigger a
   rebuild, where the output goes, notes for AGENTS.md).
2. Register it in `compose` in `lib.rs`: `Compilers::default().with(…).with(Arc::new(MyCompiler))`.
3. Add a template `content/resources/templates/<id>/template.json` with `"kind": "<kind>"`. Templates live in the
   private `officellm-plugins` repository, mounted at `content/`.
4. Set `ready: true` for the kind in `src/features/home/docKinds.tsx`.

### Replace the storage

Implement another `ProjectStore` (or `RecentStore`, `TemplateCatalog`) and swap it in `compose`.

## Checks

```bash
cd src-tauri && cargo test && cargo clippy
npx tsc --noEmit
```
