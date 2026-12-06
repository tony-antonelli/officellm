# Contributing to OfficeLLM

Thanks for helping. Bug reports, fixes and small focused features are all welcome. For a larger change, open an
issue first so we can agree on the approach before you spend time on it.

## Setting up

Follow [Requirements](README.md#requirements) in the README, then:

```bash
npm install
npm run tauri dev
```

The skills, plugins and templates of the OfficeLLM Market live in a private repository mounted at `content/`.
You do not need it: without it the app builds and runs, and the tests that need that content are skipped. `npm run app:dev` and `npm run app:build` bundle the content and
therefore need it; use `npm run tauri dev` instead.

## Where resources go

OfficeLLM is an open project, so some resources are kept out of this repository on purpose. Market content and
curated assets (templates, skills, plugins, Reels styles, fonts, guidance and thumbnails) belong in the private
`content/` submodule, and large binaries such as plugin runtimes belong in R2 and are downloaded by the app. Do not
add them under `resources/` or bundle them from there: put them in `content/resources/` and list them in
`src-tauri/tauri.bundle.conf.json` and `src-tauri/tauri.dev.conf.json`. Code must keep working when they are
missing, for example by showing an empty list.

## Before you open a pull request

```bash
npm run build
cd src-tauri && cargo fmt && cargo clippy && cargo test
cd cloudflare/backend && npm run typecheck && npm test
```

- Keep a pull request to one change, and describe what it changes and how you checked it.
- Follow the style of the code around your change. Source files carry no comments; name things so the code reads
  on its own.
- Add or update tests for behaviour you change.
- User-facing text goes through `src/shared/i18n/` in both Vietnamese and English.

## Sign your commits

Every commit must carry a `Signed-off-by` line, which certifies the
[Developer Certificate of Origin](https://developercertificate.org/): that you wrote the change or otherwise have
the right to submit it. `git commit -s` adds the line for you.

## License of contributions

OfficeLLM is distributed under the OfficeLLM License (see [LICENSE](LICENSE)). By submitting a contribution you
agree to the terms in section A7 of that file: your contribution is licensed under the whole OfficeLLM License,
and the maintainers may use it in their own services and commercial offerings and may change the License for
later releases.

## Security issues

Do not report vulnerabilities in public issues. See [SECURITY.md](SECURITY.md).
