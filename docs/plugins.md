# Plugins

A plugin is a folder with a `plugin.json` file that bundles extensions for OfficeLLM: menus in the top bar,
commands, skills for the AI, tools that run on the machine (scripts, binaries) and interface panels. Every part is
optional.

Full example: [`docs/plugins/hello`](plugins/hello).

## Install scopes

| Scope | Folder | Notes |
|---|---|---|
| Global | `<app data>/plugins/<name>` | Available in every project on the machine; installed by the user, so trusted right away. |
| Project | `<project>/.claude/plugins/<name>` | Travels with the project when it is shared. Only the common part is synced; `bin/` and `platforms/` belong to each machine. |

Whether a plugin is on or off, and whether it is trusted, is stored per machine in the app's database, not in the
project.

## Trust

A project plugin that someone else added (or whose content changed since it was last trusted) cannot run, and adds
no menus or skills, until the user clicks **Trust**. Its fingerprint is the SHA-256 of every file in the plugin
except `bin/` and the source file `.officellm-plugin.json`. Plugins installed from the Market or from a folder on
this machine are trusted right away.

## `plugin.json`

```json
{
  "name": "uml",
  "title": "UML diagrams",
  "version": "1.0.0",
  "description": "PlantUML in the Visual Paradigm style",
  "author": "OfficeLLM",
  "api": 1,
  "contributes": {
    "skills": ["skills/uml"],
    "commands": [],
    "menus": [],
    "panels": [],
    "binaries": [],
    "requires": []
  }
}
```

- `name`: lowercase letters, digits, `-`, `_`; must match the folder name and the id on the Market.
- `api`: the plugin API version; the app currently supports `1`. A plugin that needs a newer API reports an error and
  does not run.
- `skills`: folders that contain a `SKILL.md`. When left empty, the app takes every subfolder of `skills/`. Skills of
  a plugin that is on and trusted go into the AI's instructions on every chat turn, like global skills.

### Commands

```json
{ "id": "render", "title": "Render diagrams", "description": "…", "when": "project",
  "run": { "kind": "exec", "program": "${bin:java}", "args": ["-jar", "${plugin}/bin/plantuml.jar", "${project}"],
           "cwd": "${project}", "timeoutSecs": 120 } }
```

`run.kind`:

- `exec`: runs a program, waits for it to finish, then shows the result (stdout, stderr, exit code). `program` is a
  name on the PATH (`node`, `python3`), a path relative to the plugin (`scripts/run.sh`) or a variable. `cwd`
  defaults to the project folder, or to the plugin folder when no project is open. `timeoutSecs` defaults to 120, at
  most 1800; the program is stopped when it runs longer.
- `prompt`: sends `text` to the chat of the open project.
- `panel`: opens the panel whose `id` equals `panel`.

`when`: `project` (default, needs an open project) or `always`.

Variables available in `program`, `args`, `cwd` and `text`: `${plugin}`, `${project}`, `${file}`, `${platform}`,
`${bin:<id>}`. A variable with no value at run time makes the command fail instead of running with an empty string.

The program also receives the environment variables `OFFICELLM_PLUGIN_DIR`, `OFFICELLM_PROJECT`, `OFFICELLM_FILE`,
`OFFICELLM_PLATFORM` and `OFFICELLM_LANG`.

### Menus

```json
{ "id": "uml", "title": "UML", "items": [{ "command": "render" }, { "separator": true }, { "command": "preview" }] }
```

Each menu becomes a button in the top bar, next to the account. An item that points at a missing command makes the
plugin report an error.

### Binaries and requirements

```json
"binaries": [{ "id": "java", "platforms": { "darwin-aarch64": "bin/jre/bin/java", "windows-x86_64": "bin/jre/bin/java.exe", "any": "bin/fallback" } }],
"requires": [{ "program": "node", "hint": "Install Node.js 18 or later" }]
```

Platforms have the form `<os>-<arch>`: `darwin-aarch64`, `darwin-x86_64`, `windows-x86_64`, `linux-x86_64`; `any` is
used when there is no specific key. A binary missing on the current machine, or a program in `requires` that is not on
the PATH, is listed on the Plugins page, and `exec` commands will not run. A project plugin received through sync has
no `bin/`: when the user clicks **Trust**, the app downloads only the `bin/` folder for this machine's platform from
the Market, without touching the common part. If that download fails, **Download again for this machine** retries it.

### Panels

```json
{ "id": "preview", "title": "Preview", "entry": "ui/index.html" }
```

A panel is an HTML page inside the plugin. It opens in the right-hand pane in a sandboxed `iframe` (`allow-scripts
allow-same-origin allow-forms`), loaded from the plugin folder through the app's file protocol rather than through the
main window, so it cannot call the app's commands. Relative paths in the page (`style.css`, `panel.js`) resolve to the
folder of `entry`. The page talks to the app with `postMessage`; every message carries `officellm: 1`:

| Direction | Message | Meaning |
|---|---|---|
| app → panel | `{type: "context", project, lang, plugin}` | Sent when the panel has loaded |
| panel → app | `{type: "run", id, command}` | Runs a command **of this same plugin** |
| panel → app | `{type: "prompt", id, text}` | Sends a prompt to the project's chat |
| panel → app | `{type: "close"}` | Closes the panel |
| app → panel | `{type: "result", id, ok, result?, error?}` | Answers `run` and `prompt` |

## Per operating system

The source folder can contain `platforms/<os-arch>/` (for example `platforms/windows-x86_64/bin/jre`). When installing
from a folder or a zip file, the app merges only the folder for this machine's platform into the plugin and drops
`platforms/`; the Market also packages each platform separately. A project therefore never contains binaries for
another operating system, and the Market only shows plugins that have a build for the current machine.

## Installing while you write a plugin

The **Plugins** page (in a project's left sidebar, or Settings → Plugins) has **Install from folder…** and
**Install from .zip…**. The zip can contain `plugin.json` at its root or inside one wrapping folder. Installing again
with the same name replaces the old copy.

## Plugin Market

The backend stores each plugin with several builds, one per platform (see `cloudflare/backend/README.md`, section
Market plugins). The source folder of a Market plugin is `content/resources/plugins/<name>` (the private
`officellm-plugins` repository, mounted at `content/`); if it has `platforms/<os-arch>/`, each of those subfolders is
merged with the common part into a separate build, usually to ship a `bin/` per operating system. The app downloads
the build for its platform, falls back to the `any` build, and checks the SHA-256 before installing.
