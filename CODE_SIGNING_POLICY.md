# Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by
[SignPath Foundation](https://signpath.org).

## What is signed

Only the Windows installers built by the [release workflow](.github/workflows/release.yml) from a tagged commit of
this repository are signed. The build runs on GitHub Actions from the public source code, with no files from outside
this repository other than the dependencies declared in `package-lock.json` and `src-tauri/Cargo.lock` and the
Tectonic binary that `scripts/fetch-tectonic.mjs` downloads and checks against a fixed SHA-256.

## Team roles

| Role | Members |
|---|---|
| Committers and reviewers | [tony-antonelli](https://github.com/tony-antonelli) |
| Approvers | [tony-antonelli](https://github.com/tony-antonelli) |

Every change from outside the team is reviewed by a committer before it is merged. Every signing request is approved
by an approver. All team members use multi-factor authentication on GitHub and on SignPath.

## Privacy policy

OfficeLLM sends data over the network only for the purposes below.

- **Your agent.** When you chat, OfficeLLM runs the agent CLI you chose (Claude Code, Codex CLI, GitHub Copilot CLI or
  Gemini CLI). That program sends your messages and the files it reads to its own provider, under that provider's
  terms.
- **Updates and the Market.** The app asks `api.officellm.vn` whether a newer version exists, and downloads the list
  of templates, skills and plugins of the Market, so that you can install them. These requests carry the app version,
  the platform and the interface language, not your documents.
- **Account features, only when you sign in.** Sign-in through Google or GitHub, and syncing and sharing of the
  projects you choose to sync, go through `api.officellm.vn`.

The builds signed under this policy contain no analytics or telemetry: the release workflow does not set
`VITE_AMPLITUDE_API_KEY`, and without it the analytics code sends nothing. OfficeLLM does not send your documents anywhere except as
described above.
