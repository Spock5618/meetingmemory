# Contributing to MeetingMemory

Thanks for taking the time to contribute. MeetingMemory is an early-stage
project, so small, focused changes with a clear rationale are the easiest to
review.

By participating, you agree to follow the
[Code of Conduct](CODE_OF_CONDUCT.md).

## Before you start

- Read [PROJECT.md](PROJECT.md), [AGENTS.md](AGENTS.md), and the relevant
  [ADRs](docs/adr/) before changing architecture or data contracts.
- Check existing [issues](https://github.com/Spock5618/meetingmemory/issues)
  and open a new one for non-trivial changes. A short discussion before a large
  pull request saves time.
- Security issues must not be reported in public issues; see
  [SECURITY.md](SECURITY.md).
- Do not add real meeting recordings, transcripts, names, PII, databases,
  voice embeddings, API keys, or other secrets. Fixtures must be synthetic
  (`Person A`, `Person B`, fictional meetings).

## Prerequisites

- **Node.js 24** (see `.nvmrc`).
- **Rust stable** with `rustfmt` and `clippy` (see `rust-toolchain.toml`).
- **Tauri 2 system dependencies**:
  <https://v2.tauri.app/start/prerequisites/>.

On Debian/Ubuntu:

```bash
sudo apt update
sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file \
  libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev
```

## Install and run

```bash
npm ci
npm run tauri dev
```

`npm run tauri dev` opens the desktop window. For frontend-only work, use
`npm run dev` (Vite on port 1420).

## Local checks

Run the relevant checks before pushing. The frontend set is identical to CI:

| Command | What it checks |
|---|---|
| `npm run lint` | ESLint flat config, fails on warnings |
| `npm run typecheck` | TypeScript, strict mode |
| `npm run test` | Vitest unit tests |
| `npm run i18n:check` | RU/EN locale key parity |
| `npm run build` | TypeScript + production Vite build |
| `npm run ci` | lint + typecheck + test + i18n + build |
| `cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check` | Rust formatting |
| `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings` | Rust lints as errors |
| `cargo check --manifest-path src-tauri/Cargo.toml --all-targets` | Rust compilation |
| `cargo test --manifest-path src-tauri/Cargo.toml --all-targets` | Rust and SQLite tests |
| `npm run tauri build -- --no-bundle` | Linux Tauri build check |

`npm run ci` is the minimum for frontend changes. Rust changes also require the
`cargo fmt`, `clippy`, `check`, and `test` commands above.

## Pull request rules

- One task or one coherent change per pull request. Do not mix unrelated
  refactors with a feature or documentation change.
- Link the related task in `tasks/`, or explain the problem in the PR
  description.
- Add or update tests for behavior changes. UI changes should include a
  Vitest/Testing Library check where practical.
- Add user-facing strings to both `src/i18n/locales/ru.json` and
  `src/i18n/locales/en.json`; run `npm run i18n:check`.
- Keep `src/core/` free of Tauri, React, database, and network imports. It is
  the pure TypeScript boundary for schemas, alignment, identity, and rendering.
- Rust code must pass `cargo fmt --check`, `clippy -D warnings`, and
  `cargo test`.
- Do not add cloud dependencies to the core. Local-first behavior is a product
  requirement; ASR providers remain replaceable and optional.
- Do not commit secrets, `.env` files, real audio/video, transcripts,
  speaker names, PII, SQLite databases, voice embeddings, or absolute paths.
- Update `CHANGELOG.md` for notable user-visible, developer-visible, or
  packaging changes.
- Update documentation and relative links when you change structure, commands,
  or behavior. Add third-party dependencies and models to
  `THIRD_PARTY_LICENSES.md` and, when attribution is required, `NOTICE`.
- Keep the PR template checklist complete.

## Developer Certificate of Origin (DCO)

MeetingMemory uses the [Developer Certificate of Origin](https://developercertificate.org/),
not a Contributor License Agreement (CLA).

Every commit must include a `Signed-off-by` trailer certifying that you have
the right to submit the contribution under the project's license. Sign commits
with:

```bash
git commit -s -m "docs: describe your change"
```

This adds a line such as:

```text
Signed-off-by: Your Name <your-email@example.com>
```

Use the identity you are comfortable publishing in the public git history. The
DCO sign-off is a public commit trailer; do not put secrets or private contact
details in it.

There is no automated DCO check yet. Maintainers verify the trailer manually
during review; automation may be added in a later task.

## Style

- **TypeScript:** strict mode, explicit types at module boundaries, functional
  components and hooks, no hardcoded user-facing strings.
- **React:** follow the existing component and shadcn/ui patterns; keep
  components small and accessible.
- **i18n:** Russian and English must stay in sync; `npm run i18n:check` is
  mandatory for locale changes.
- **Rust:** `cargo fmt` and `clippy -D warnings`; prefer small modules and
  explicit error handling.
- **Dependencies:** add the minimum needed. Every new runtime dependency
  requires a license check and a `THIRD_PARTY_LICENSES.md` update.
- **Spike code:** keep experiments in `spike/`. Do not import spike code into
  the product.

## Proposing a feature or task

Use the [feature request form](https://github.com/Spock5618/meetingmemory/issues/new?template=feature_request.yml)
for product ideas. Describe the problem, the proposed behavior, alternatives,
and privacy implications. For work that already has a task file in `tasks/`,
reference it in the issue and PR.

## License

By contributing, you agree that your contribution is licensed under
**AGPL-3.0-only** and that you have the right to submit it under the DCO. See
[LICENSE](LICENSE) and [NOTICE](NOTICE).
