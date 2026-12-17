# MeetingMemory

[![CI](https://github.com/Spock5618/meetingmemory/actions/workflows/ci.yml/badge.svg)](https://github.com/Spock5618/meetingmemory/actions/workflows/ci.yml)
[![License: AGPL-3.0-only](https://img.shields.io/badge/license-AGPL--3.0--only-blue.svg)](LICENSE)

**Local-first meeting transcripts with persistent speaker identities.**

[Русская версия](README.ru.md)

MeetingMemory is a desktop application that turns meeting recordings into
structured transcripts where the same person keeps the same speaker ID across
every recording. Transcription is treated as a replaceable commodity; the
product value is the local speaker registry and matching layer behind it.

MeetingMemory is free software: there are no paid tiers, subscriptions,
accounts, billing or feature gates, and none are planned.

> **Status: early pre-release.** There is no published release yet. The
> application shell, the local SQLite v1 schema with repositories, the Rust
> audio import/normalization module, the OpenAI-compatible ASR adapter, the
> local ONNX diarization module, the Rust speaker registry/matching layer, the
> Rust word-alignment and segment-persistence layer, the persistent job queue,
> the Rust audio-retention cleanup, the first meeting UI (import, meeting list,
> detail card, transcript, audio playback), the background worker, the
> speaker-identity design, JSON/Markdown export with stable speaker IDs, and
> the CI/documentation foundation are in place. The roadmap is in
> [PROJECT.md](PROJECT.md); work items are tracked in
> [`tasks/`](tasks/).

## The idea: stable speaker identities

Ordinary transcription tools label speakers per meeting: `SPEAKER_00`,
`speaker_0`, `A`. Those labels do not survive the next recording, and they
change when you switch ASR providers.

MeetingMemory is designed around a different contract: one person receives one
stable global ID, for example `spk_0007`, in every meeting. The planned local
pipeline is:

```text
recording
  ├─ ASR (OpenAI-compatible endpoint): text + word timestamps
  └─ local diarization: who spoke when
        └─ voice embedding per speaker cluster
              └─ local voice registry → spk_0007
                    └─ transcript aligned by speaker turns
                          └─ JSON / Markdown export
```

Diarization and speaker embeddings run locally at the Rust module level. The
Rust identity module registers diarization clusters in SQLite and matches
centroids against the local voice registry, producing stable `spk_XXXX` IDs in
one transaction. The Rust alignment module assigns ASR words (or provider
segments as a fallback) to diarization turns and replaces the meeting's
`segments` in one transaction. The persistent Rust queue keeps one pipeline job
per meeting with progress and retries, and the Rust retention module keeps
normalized audio by default and can delete it after successful processing or
after N days, while keeping transcripts, segments, embeddings, profiles, and
voice examples. TASK-015 added the first
Tauri commands and a single background worker thread, so the desktop UI can
import a recording, start or cancel processing, watch progress, open a meeting
card, read the transcript, and play the normalized audio with click-to-seek.
The ASR provider remains replaceable, so changing it does not lose the speaker
history. See
[`docs/adr/0001-speaker-stack.md`](docs/adr/0001-speaker-stack.md),
[`docs/adr/0002-identity-in-rust.md`](docs/adr/0002-identity-in-rust.md),
[`docs/adr/0003-word-alignment-in-rust.md`](docs/adr/0003-word-alignment-in-rust.md),
[`docs/adr/0004-queue-in-rust.md`](docs/adr/0004-queue-in-rust.md),
[`docs/adr/0005-audio-retention-in-rust.md`](docs/adr/0005-audio-retention-in-rust.md),
[`docs/adr/0006-ui-commands-and-worker.md`](docs/adr/0006-ui-commands-and-worker.md), and
[`docs/speaker-identity.md`](docs/speaker-identity.md) for the design and
measured trade-offs.

## What v0.1 plans to include

- Import of common audio/video recordings.
- Local offline ASR with whisper.cpp; OpenAI-compatible endpoints remain
  available as an alternative.
- Local diarization and speaker embeddings.
- Matching against a local voice registry, producing stable `spk_XXXX` IDs.
- A review screen to listen to a speaker excerpt, assign a name, and merge or
  split clusters.
- JSON and Markdown transcript export designed as a contract for the user's
  own agents.
- Signed updates from GitHub Releases, with a manual check in Settings and a
  confirmation when a recording is still being processed.

## What v0.1 will not include

- Built-in summaries, decisions, or action-item analysis. Transcripts are
  exported for the user's agent; analysis inside the app is a later,
  optional feature.
- Cloud storage, accounts, or telemetry.
- Its own claim to be "the best ASR". The ASR provider is intentionally
  replaceable.
- Search, Notion/Confluence integrations, and glossary/hotword features
  (planned for later versions, if at all).

## Current screenshot

![MeetingMemory start screen](docs/assets/start-screen.png)

*The screenshot shows the early scaffold with RU/EN switching. The current
build adds the import screen, meeting list, transcript card, and player; no
real meeting data, names, or audio are shown in the repository.*

## Technology

- **Tauri 2** desktop shell, **React 19**, **TypeScript**, **Vite**.
- **Tailwind CSS 4** and **shadcn/ui** components.
- **zustand** for client state and **react-i18next** for Russian/English UI.
- **Rust** for heavy local work. The local **SQLite v1** layer is implemented
  with `rusqlite` (bundled) and `rusqlite_migration`. Audio/video import uses
  **`ffmpeg`/`ffprobe`** to normalize recordings to mono/16 kHz PCM WAV; release
  builds bundle a static LGPL pair as `meetingmemory-ffmpeg`/`meetingmemory-ffprobe`,
  and development falls back to `PATH`. The
  **local ASR client** runs a bundled static whisper.cpp 1.9.6 as an
  `externalBin`; downloadable multilingual ggml models are verified by SHA-256.
  The **ASR adapter** for OpenAI-compatible endpoints talks over `reqwest` and
  `rustls`/ring. **ONNX Runtime**
  (`ort`, loaded dynamically) runs pyannote segmentation and WeSpeaker
  embeddings for diarization. Release builds bundle ONNX Runtime 1.23 and the
  two base models; CAM++ and ERes2NetV2 are downloaded only when the user asks
  in Settings, with a license confirmation and SHA-256 verification. The
  **Rust identity
  module** computes cosine matches against SQLite voice profiles and writes
  clusters, people, profiles, and history in one transaction. The **Rust
  alignment module** assigns words or fallback provider segments to speaker
  turns, builds timed segments, and replaces them in SQLite atomically. The
  **Rust queue** persists pipeline jobs with progress, retries, and restart
  recovery. The **Rust retention module** keeps normalized WAVs in the
  app-data `audio/` directory by default; in `days` mode or after successful
  processing it deletes them and clears `audio_path` without touching
  transcripts, embeddings, profiles, or voice examples. **Voice
  examples** are separate: up to three clean 3–8 s WAVs per person live in
  `voices/<spk_XXXX>/` with a versioned JSON manifest, survive audio and
  meeting deletion, and are removed with the person. The **Rust
  export module** builds `transcript.json` v1 and renders deterministic
  Markdown from the same snapshot, writing both files only to a user-selected
  folder. TASK-015 added a **Tauri command layer** with safe camelCase DTOs and
  stable error codes, a single **background worker thread** that drains the
  queue, the `tauri-plugin-dialog` file picker, `uuid`-based meeting IDs, and
  the Tauri **asset protocol** scoped to `$APPDATA/audio/**` and
  `$APPDATA/voices/**` for playback.
- Everything is designed to run locally; there are no cloud dependencies in
  the core. The database and normalized audio are created in the platform
  app-data directory and are never committed or exported.

More detail: [PROJECT.md](PROJECT.md),
[docs/adr/0001-speaker-stack.md](docs/adr/0001-speaker-stack.md),
[docs/adr/0002-identity-in-rust.md](docs/adr/0002-identity-in-rust.md),
[docs/adr/0003-word-alignment-in-rust.md](docs/adr/0003-word-alignment-in-rust.md),
[docs/adr/0004-queue-in-rust.md](docs/adr/0004-queue-in-rust.md),
[docs/adr/0005-audio-retention-in-rust.md](docs/adr/0005-audio-retention-in-rust.md), and
[docs/adr/0006-ui-commands-and-worker.md](docs/adr/0006-ui-commands-and-worker.md).

## Installation

Published builds are distributed through GitHub Releases and GitHub-hosted
package managers. No account is required and nothing is uploaded.

- **Windows x64:** `winget install Spock5618.MeetingMemory` or run the NSIS
  installer from Releases. Per-user install by default; no administrator
  rights needed.
- **macOS arm64/x64:** `brew install --cask spock5618/tap/meetingmemory` or
  open the `.dmg` from Releases. Without a Developer ID certificate the build
  is ad-hoc signed and Gatekeeper may warn.
- **Linux x64/arm64:** use the AppImage from Releases for in-app updates.
  `.deb` and `.rpm` are installed and upgraded by the package manager and do
  not use the updater.

The installer includes ONNX Runtime, pyannote segmentation-3.0 and WeSpeaker
ResNet34-LM, plus an LGPL ffmpeg/ffprobe pair. The first launch works offline.
CAM++ and ERes2NetV2 are optional and downloaded only after an explicit
confirmation in **Settings → Local models**.

## Getting started

### Prerequisites

These are needed only to build from source. Installed releases already include
the runtime assets.

- **Node.js 24** (see `.nvmrc`; `engines.node` requires `>=24`).
- **Rust stable** with `rustfmt` and `clippy` (see `rust-toolchain.toml`).
- **`ffmpeg` and `ffprobe`** on `PATH` for development. Release builds use the
  bundled LGPL pair; `MEETINGMEMORY_FFMPEG`/`MEETINGMEMORY_FFPROBE` override it.
- **Optional for local diarization in development:** ONNX Runtime and the two
  ONNX models. `npm run assets:fetch` downloads them into ignored staging
  directories; release builds fetch them automatically.
- **Tauri 2 system dependencies** for your platform:
  <https://v2.tauri.app/start/prerequisites/>.

On Debian/Ubuntu:

```bash
sudo apt update
sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file \
  libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev ffmpeg
```

On Fedora or Arch, install the equivalent WebKitGTK 4.1, GTK, OpenSSL and
AppIndicator development packages, plus ffmpeg and `nasm`/`yasm` if you build
the bundled pair. Linux desktop packages vary by distribution; the Tauri
prerequisites page is the source of truth. On Windows and macOS, install
ffmpeg with your package manager (for example `winget`, `brew`) and make sure
both `ffmpeg` and `ffprobe` are on `PATH`.

### Run the application

```bash
npm ci
npm run tauri dev
```

This opens the `MeetingMemory` window. The main screen is a master-detail
meeting view: import a recording from the button or by drag-and-drop, watch
processing progress in the left list, and open a meeting card with speakers,
transcript, and an audio player. Without ASR/diarization configuration the
list still works and a banner explains why processing is blocked.

For frontend-only work:

```bash
npm run dev
```

### Settings and onboarding

On first launch the app shows a short onboarding wizard (privacy, ASR, local
models, audio retention) that can be skipped at any step. The **Settings** tab
lets you change ASR, retention, local models, identity thresholds and
diagnostics later. Settings are stored in SQLite; the ASR API key is stored only
in the operating-system keychain and is never sent to the WebView or written to
the database.

A remote ASR endpoint (anything that is not loopback) must use `https` and
requires explicit consent. Without consent, starting processing returns
`asr_consent_required`; revoking consent cancels pending/running jobs. The
footer and banner show `local`, `remote` or `not configured`. Settings are
applied without restarting the app.

Environment variables remain a development/CI fallback; a value saved in the
database wins. If a key is absent from the database, the matching environment
variable is read.

Enter the endpoint and press **Check connection**: the app requests
`GET {base}/models` and offers the models the server actually reports in a
select. This check is metadata-only — no audio is uploaded, no job is created
and nothing is written to SQLite or the keychain. The model list is not saved;
request it again after restarting. If `/models` is unsupported or returns an
empty list, the form falls back to manual model entry with an explanation. A
saved model that is missing from the list stays selected and is marked. Errors
use stable codes and localized instructions instead of raw server text. A
remote endpoint can be probed without audio consent; consent is still required
to start processing.

### ASR: local Whisper or API

Settings → ASR offers two modes. **Local Whisper** is the default on a fresh
install and recommends `small`; it uses the bundled
`meetingmemory-whisper` engine and a model downloaded on demand from the
catalog (tiny, base, small, medium, large-v3-turbo, large-v3; `small` is
recommended). Models are stored under app-data `models/asr/<id>.bin`; URLs,
paths and hashes stay in Rust. Leading silence is compensated before word
alignment. **OpenAI-compatible API** remains available; it stays disabled until
an endpoint and model are configured in Settings or through the environment.
For `npm run dev:local`, stage the bundled engine once with
`npm run assets:fetch -- --only whisper`; otherwise local ASR reports
`asr_engine_missing`.

Example for a local OpenAI-compatible server:

```bash
export MEETINGMEMORY_ASR_URL=http://127.0.0.1:8000/v1
export MEETINGMEMORY_ASR_MODEL=whisper-1
# optional: MEETINGMEMORY_ASR_LANGUAGE=ru
# optional: MEETINGMEMORY_ASR_API_KEY=...  (memory only; never SQLite or logs)
# optional local engine override: MEETINGMEMORY_WHISPER=/path/to/whisper-cli
# optional: MEETINGMEMORY_WHISPER_THREADS=4
npm run tauri dev
```

Plain `http` is accepted only for loopback addresses; remote endpoints must
use `https`. No provider or endpoint is selected by default, and no audio is
sent without this configuration. The API key can be entered in Settings and is
persisted only in the OS keychain; `MEETINGMEMORY_ASR_API_KEY` remains a
development fallback.

### Optional local diarization

The Rust diarization module is implemented. Models are discovered from the
environment, the app-data `models/` directory, or application resources, and
the Settings screen lists which catalog models are installed and compatible.
Release builds include ONNX Runtime and the two base models, so no environment
variables are needed. In a source checkout, run
`npm run assets:fetch` (and optionally `--only ffmpeg`) to stage the same
files; `ORT_DYLIB_PATH` still overrides the bundled library.

Optional CAM++ and ERes2NetV2 models appear in Settings with a **Download**
button. The app shows the license and asks for confirmation, reports progress,
supports cancellation and verifies SHA-256 before installing. Nothing is
downloaded automatically.

```bash
export ORT_DYLIB_PATH=/path/to/libonnxruntime.so        # .dylib on macOS, .dll on Windows
export MEETINGMEMORY_DIARIZATION_SEGMENTATION_MODEL=/path/to/pyannote-segmentation-3.0.onnx
export MEETINGMEMORY_DIARIZATION_EMBEDDING_MODEL=/path/to/wespeaker-resnet34-lm.onnx
# optional: MEETINGMEMORY_DIARIZATION_THREADS=4
npm run tauri dev
```

All model files are local. The catalog includes three compatible embedding
models; changing the active model is an explicit migration with a preview,
stale profiles, recomputation from retained audio and an optional archive of
profiles whose audio was deleted. Audio is never sent anywhere by this module.
The output is a typed `Diarization` (turns plus cluster centroids and quality). The Rust
identity module can register that result in SQLite and match it against the
voice registry, and the Rust alignment module can turn a `Transcription` plus
those turns into persisted `segments`. The Rust `queue` module persists
pipeline jobs, reports stage progress, retries with backoff, supports
cooperative cancellation, and recovers interrupted jobs on startup. TASK-015
added the background worker and the Start/Cancel buttons in the meeting card,
so a configured installation can process recordings end to end.

### Queue and pipeline

`queue` stores one active `pipeline` job per meeting, moves it through
`preparing → transcribing → diarizing → matching → aligning → done`, and keeps
`meetings.status` in sync. A failed run is retried twice, for at most three
attempts, with a 30-second exponential backoff; after that the job and meeting
are marked failed. Jobs left running by a crash are requeued at application startup. The
pipeline reuses already registered speaker clusters, so retries do not create
duplicate people or profiles. Tests use synthetic transcriptions and
diarizations; real runs need a configured ASR endpoint and ONNX models.

### Meetings, transcript, and playback

- Import one file from the system dialog or by dragging it onto the window.
  The source file is left untouched; a normalized mono/16 kHz WAV is written to
  the app-data `audio/` directory.
- The list shows title, date, duration, status, progress, stage, and attempts.
  It polls the database once per second only while a job is active.
- Processing starts automatically after import when ASR and diarization are
  configured. Otherwise the meeting stays `imported` with a Start button and a
  localized banner.
- The meeting card shows metadata, the speaker review block, the ASR
  provider/model, the audio retention deadline, and the transcript. Clicking a
  transcript row seeks the player and highlights the active row.
- Audio is served through the Tauri asset protocol scoped to
  `$APPDATA/audio/**`. After retention removes a WAV, the player is replaced by
  a message; the transcript, voice profiles, and voice examples stay
  available, and reprocessing is disabled until the recording is imported
  again.
- Cancel stops the job between pipeline stages; the current ASR request or ONNX
  pass is not interrupted.

### Speaker review

- Every speaker cluster shows its status, local label or person name, speech
  duration, quality, match candidates, and a short playable excerpt.
- The excerpt is a time range of up to 8 seconds inside the longest turn of the
  cluster. It reuses the existing audio player: no new audio files are written
  and the asset protocol is not widened. If retention already removed the WAV,
  the button is disabled but the transcript and review stay available.
- An automatic match can be confirmed. A `needs_review` cluster can be matched
  to a candidate or to a person found by name, turned into a new person, marked
  unknown, or skipped. `unknown` and Skip write no history row.
- Confirmation is limited to a compatible active voice profile of the same
  model triple; the score is recalculated on the server. A new person gets a
  voice profile only when speech and quality pass the documented gates, and the
  UI explains when it will not.
- A linked person can be renamed without changing `confirmed`/`new` status.
- The review screen also supports cluster edits: merging 2–16 clusters,
  splitting one cluster at turn boundaries, and removing an incorrect match.

### Voice directory

- A Voice directory tab next to Meetings opens a master-detail directory
  without a router. The list searches names and aliases case-insensitively, including
  Cyrillic, and shows the color dot, active profiles, and meeting count.
- The card shows name, aliases, notes, color, voice profiles without
  embeddings, and the meetings where the person spoke. Clicking a meeting
  switches back to the Meetings tab and opens it.
- Name, aliases, notes, and color are editable. Renaming writes a `rename`
  history event; other fields do not. Aliases immediately participate in the
  speaker search from the review screen.
- Duplicate people can be merged: profiles of every status and active clusters
  move to the target, the source becomes an unavailable tombstone, and the
  source name/aliases are preserved on the target within the 32-alias limit.
- Deleting a person removes the profiles and depersonalizes active clusters;
  the transcript text and history remain. The confirmation dialog explains the
  consequences.
- A linked cluster can record an additional voice profile (“Remember this
  voice”) when the model, speech, quality, and score gates pass. Repeating the
  command is idempotent; the weakest profile is archived when the limit is
  exceeded.
- The card lists up to three clean **voice examples** — one per “clear”,
  “good” and “poor” quality bucket — with play/pause, duration, the cluster
  quality as a weight, the presumed person and the source meeting. Examples
  are sliced from non-overlapping speech during processing, backfilled lazily
  for older meetings that still have audio, stored in `voices/<spk_XXXX>/`,
  and removed only with the person.

### Cluster edits

- Selected clusters of one meeting can be merged into a new cluster. The new
  centroid is weighted by speech, the old clusters become `superseded`, and
  the transcript is relabelled to the new local label.
- A cluster with at least two turns can be split at turn boundaries. Each
  range must contain at least one second of speech; embeddings and quality are
  recomputed from the WAV for every range. Splitting is disabled with an
  explanation when the audio was deleted or no diarization model is
  configured. Fallback transcript segments without word timestamps are kept
  whole and assigned to the range with the largest overlap.
- After a merge or split the new clusters are matched against the existing
  voice registry again. Automatic matches link an existing profile, review
  candidates are shown, and unknown clusters stay unlinked. No new person or
  voice profile is created automatically by a manual edit.
- An incorrect match can be removed: the cluster becomes `rejected`, keeps
  its transcript, and the person and voice profile stay in the registry.
- All edits are disabled while a processing job is active. `SpeakerView.turns`
  and `ClusterEditResult` expose only millisecond ranges and labels; no
  embeddings, audio paths, SQL, or keys reach the WebView.

### Export

- A ready meeting can be exported from its card: choose a folder and get
  `<meeting_id>.transcript.json` plus a deterministic
  `<meeting_id>.transcript.md` in Russian or English.
- JSON follows the v1 contract exactly and includes stable `spk_XXXX` IDs,
  full word timestamps, and provenance (`generator`: app version, ASR,
  diarization, embedding model). It contains no audio paths, embeddings, SQL,
  ASR URLs, or keys.
- `superseded` clusters are omitted. `needs_review`/`unknown`/`rejected`
  speakers keep their local label with `id = null`; dangling labels stop the
  export with `export_inconsistent` instead of producing a corrupt file.
- Export is available only for a `ready` meeting without an active job; the
  files are written through temporary `.part` siblings and only file names are
  returned to the UI.

### Folder auto-export (Obsidian)

- In **Settings → Export to folder** you can choose an export folder and turn
  on auto-export: every meeting that becomes `ready` is written there
  automatically as JSON and Markdown, and re-exported after renaming
  people/speakers, merging people, merging/splitting/unmatching clusters and
  name-visibility changes. Manual export from the meeting card stays as it
  was.
- Auto-export files are named `YYYY-MM-DD HH-MM — <title> — <meeting_id>.md`
  and `.json`; the `meeting_id` suffix keeps names unique, and writes are
  atomic (`.part` + rename). Only transcripts are copied — audio never
  leaves the app data directory.
- Deleting a meeting in the app does not delete its notes in the folder —
  they may have been edited. A failed auto-export shows a toast with a
  **Retry export** action and never blocks processing.

### Incoming recordings folder

- In **Settings → Recordings folder** choose the folder where call recordings
  are saved (for example, the output folder of Zoom, Teams or a voice
  recorder). The app checks it on start, when the **Meetings** screen opens,
  every 30 seconds while the window is visible and via **Check now**. Only
  the chosen folder is scanned, without subfolders.
- Supported extensions are `mp3`, `m4a`, `wav`, `ogg`, `flac`, `mp4`, `mov`
  and `webm` (case-insensitive). Hidden files, `.part`/`.tmp`/`.crdownload`
  files, symlinks, non-regular files and files modified less than 10 seconds
  ago are skipped. Files are never moved or deleted: the app only reads them.
- New files appear in the **Incoming** block above the meeting list:
  **Recognize** imports the file and starts processing, **Add** imports it
  without starting processing, **Skip** hides it. Nothing is imported or
  processed automatically. The app checks the folder only while it is open.
- A file is remembered by a content fingerprint: SHA-256 of the whole file up
  to 2 MiB, otherwise SHA-256 of the size plus the first and last 1 MiB.
  Renaming does not offer the file again, deleting the meeting does not bring
  it back, and a changed file is treated as a new one. Changing only the
  middle of a file larger than 2 MiB keeps the fingerprint; this limitation is
  deliberate.
- Folder and file paths stay local: they never appear in errors, logs, events
  or git. The UI shows file names, and errors are localized safe codes.

### Updates

- Production builds check GitHub Releases once after launch and the
  **Settings → Updates** section always offers a manual check. Development and
  test builds never contact GitHub on startup.
- A check downloads only the public `latest.json`. It does not send audio,
  meeting IDs, names, embeddings or settings; there is no telemetry and no own
  update server.
- Updates are signed with a minisign key. The app installs only bundles whose
  signature matches the embedded public key; unsigned or tampered artifacts
  are rejected. Release notes are rendered as plain text.
- If a job is running, installation asks for confirmation; the queue resumes
  on the next launch. The app never downgrades automatically.
- On Linux only AppImage updates automatically; `.deb`/`.rpm` packages are
  upgraded by the package manager. Windows installers may show SmartScreen
  when the optional Authenticode certificate is not configured.
- Release and key procedures are in
  [docs/releasing.md](docs/releasing.md).

### Checks

The same frontend checks run locally and in CI:

```bash
npm run ci
```

Individual checks:

```bash
npm run lint
npm run typecheck
npm run test
npm run i18n:check
npm run version:check
npm run build
```

Rust checks:

```bash
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path src-tauri/Cargo.toml --all-targets
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
```

The Rust tests use in-memory SQLite and synthetic `Person A/B/C` data only.
Retention tests use temporary directories and empty files with synthetic
names; they do not touch real recordings. Audio import tests generate a short
synthetic WAV and require `ffmpeg` and
`ffprobe`; without them those integration tests are skipped. ASR tests use a
local loopback HTTP mock and never call an external service.

A Linux build check without installers:

```bash
npm run tauri build -- --no-bundle
```

## Repository layout

```text
src/                 React UI, components, i18n, zustand store
src/core/            Pure TypeScript core boundary (placeholders for now)
src-tauri/           Tauri/Rust shell, SQLite, audio import, ASR, diarization,
                     identity/matching, word alignment, queue, retention,
                     commands, background worker
docs/                Identity specification, ADRs, JSON Schemas, assets
docs/assets/         Screenshots used by the README
tasks/               Task descriptions and results
scripts/             Repository checks (i18n, version consistency)
spike/               Throwaway spike code; never imported by the product
.github/             CI and contribution templates
```

## Documentation

- [PROJECT.md](PROJECT.md) — product plan, architecture, privacy, roadmap.
- [docs/adr/0001-speaker-stack.md](docs/adr/0001-speaker-stack.md) — local
  diarization and embedding stack, including license review.
- [docs/adr/0002-identity-in-rust.md](docs/adr/0002-identity-in-rust.md) —
  why matching and registry registration live in Rust.
- [docs/adr/0003-word-alignment-in-rust.md](docs/adr/0003-word-alignment-in-rust.md) —
  why word alignment and segment persistence live in Rust.
- [docs/adr/0004-queue-in-rust.md](docs/adr/0004-queue-in-rust.md) — why the
  persistent job queue and pipeline live in Rust.
- [docs/adr/0005-audio-retention-in-rust.md](docs/adr/0005-audio-retention-in-rust.md) —
  why audio retention and cleanup live in Rust and how files are removed
  safely.
- [docs/adr/0006-ui-commands-and-worker.md](docs/adr/0006-ui-commands-and-worker.md) —
  why the command bridge and background worker live in Rust, why progress uses
  polling, and how DTOs and audio playback avoid leaking paths.
- [docs/adr/0007-speaker-review-in-rust.md](docs/adr/0007-speaker-review-in-rust.md) —
  why manual speaker decisions, gated profile creation, and excerpt playback
  live in Rust.
- [docs/adr/0008-people-directory-in-rust.md](docs/adr/0008-people-directory-in-rust.md) —
  why the people directory, merge, deletion, and additional profiles live in
  Rust.
- [docs/adr/0009-cluster-edits-in-rust.md](docs/adr/0009-cluster-edits-in-rust.md) —
  why cluster merge/split/unmatch live in Rust, how split recomputes range
  embeddings from audio, and why manual edits never create people.
- [docs/speaker-identity.md](docs/speaker-identity.md) — speaker identity
  model, thresholds, merge/split rules.
- [docs/core-identity.md](docs/core-identity.md) — language-neutral identity
  contract (implemented in Rust; `src/core/identity` is a placeholder).
- [docs/schemas/README.md](docs/schemas/README.md) — transcript and registry
  JSON Schemas with synthetic examples.
- [docs/releasing.md](docs/releasing.md) — signed updates, release workflow,
  key management and optional Windows/macOS signing.
- [tasks/](tasks/) — implementation tasks and their status.

## Contributing

Contributions are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md)
before opening a pull request. The project uses the
[Developer Certificate of Origin](https://developercertificate.org/) (DCO),
not a CLA: sign commits with `git commit -s`.

For security reports, do **not** open a public issue. Follow
[SECURITY.md](SECURITY.md) and use GitHub's private vulnerability reporting.

The project follows the [Contributor Covenant 2.1](CODE_OF_CONDUCT.md).

## Privacy

MeetingMemory is designed to keep recordings, transcripts, and voice
embeddings on the user's device. No account, telemetry, or cloud backend is
part of the core. See [PROJECT.md §7](PROJECT.md#7-безопасность-и-приватность)
and [SECURITY.md](SECURITY.md) for the current policy and data-handling rules.

## License

MeetingMemory is licensed under **GNU Affero General Public License v3.0
only**. See [LICENSE](LICENSE) for the canonical text. Third-party
attribution is in [NOTICE](NOTICE) and
[THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).

Copyright (C) 2026 MeetingMemory contributors.
