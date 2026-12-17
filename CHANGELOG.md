# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog 1.1.0](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Incoming recordings folder (UX-015): Settings can now store an incoming
  recordings folder (`import_dir` in the `settings` key-value table, absolute
  path or null), validated and canonicalized on save. An additive migration
  `0007_watched_files.sql` creates `watched_files` (content fingerprint,
  file name, local path, size, mtime, status `new`/`imported`/`ignored`,
  optional `meeting_id` with `ON DELETE SET NULL`, timestamps). New commands
  `save_import_folder`, `scan_import_folder`, `import_from_watch` and
  `ignore_watched_file` bring the command count to 51; new DTOs
  `ImportFolderSettingsView` (embedded as `SettingsView.importFolder`),
  `ImportCandidateView` and `WatchScanResult`, and new error codes
  `import_dir_missing`, `import_dir_unreadable`, `watch_file_changed`,
  `watch_file_outside_folder`, `watch_file_not_new` are added. The scan reads
  only the chosen folder without recursion, accepts `mp3`, `m4a`, `wav`,
  `ogg`, `flac`, `mp4`, `mov`, `webm` (case-insensitive), skips hidden files,
  `.part`/`.tmp`/`.crdownload`, symlinks, non-regular files and files modified
  less than 10 seconds ago, and never runs concurrently with itself. A file
  is identified by SHA-256 of the whole file up to 2 MiB, otherwise SHA-256
  of size + first 1 MiB + last 1 MiB, so renaming keeps it handled and a
  changed file is new (middle-only changes in files above 2 MiB keep the
  fingerprint as a documented limitation). Pending rows for files no longer
  present are pruned on scan, and changing or clearing the folder drops old
  pending rows, so the settings counter matches the incoming list. The
  **Meetings** screen shows an
  **Incoming** block with **Recognize** (import + start processing), **Add**
  (import only) and **Skip**, refreshes on open, every 30 seconds while the
  window is visible and on demand; nothing is imported or started
  automatically, files are never moved or deleted, and paths never appear in
  errors, logs, events or DTOs. Settings has a **Recordings folder** section
  with folder choice, **Check now**, supported extensions and status. New
  RU/EN i18n keys `settings.importFolder.*`, `meetings.incoming.*` and
  `errors.*` for the new codes are added; migration, watch filters,
  fingerprint, repository upsert, service flows and frontend blocks are
  covered by tests.

- Folder auto-export (UX-014): Settings can now store an export folder
  (`export_dir`, absolute path or null), an auto-export flag (`export_auto`)
  and a locale (`export_locale`, `ru`/`en`, default `en`). New commands
  `save_export_settings`, `export_all_ready` (one-shot export of all ready
  meetings) and `retry_auto_export` bring the command count to 47; new DTOs
  `ExportSettingsInput`, `ExportSettingsView` and `ExportAllResult` and new
  error codes `invalid_export_settings`, `export_dir_missing`,
  `export_dir_unwritable`, `export_failed` are added, while the manual
  export codes (`export_directory_invalid`, `export_write_failed`,
  `export_inconsistent`) stay unchanged. A ready meeting is written to the
  folder automatically as `YYYY-MM-DD HH-MM — <title> — <meeting_id>.md` and
  `.json` (date/time from `started_at` UTC, sanitized title up to 80 chars,
  unique `meeting_id` suffix, atomic `.part` + rename) and re-exported after
  renaming people/speakers, merging people, cluster merge/split/unmatch and
  name-visibility changes; an auto-export failure never breaks processing,
  emits the `auto-export-failed` Tauri event with `{ meetingId, code }` and
  shows a toast with a `Retry export` action. The Settings section has an
  `Export all ready meetings (N)` button and warns with a `Choose the folder
  again` action when the folder is unavailable. Manual export from the
  meeting card is unchanged, audio is never copied to the folder, and
  deleting a meeting keeps its notes in the folder. New RU/EN i18n keys
  `settings.export.*`, `meetings.autoExport*`, `errors.export_dir_missing`
  and others are added.

- Unified modal confirmations (UX-023): a shared `Modal` component in
  `src/components/ui/modal.tsx` with no new dependencies provides the dark
  backdrop, the centered `max-w-lg` panel, `role="dialog"`/`aria-modal`,
  `aria-labelledby`/`aria-label`, Escape only while not busy, and no
  backdrop-click dismissal. All existing confirmation dialogs (meeting
  delete/reprocess, speaker merge/split/unmatch, retention recalculation,
  apply name, Voice directory delete/merge) now use it. The inline
  confirmations became modals: meeting embedding migration preview with the
  `archiveMissingAudio` checkbox, model license before download, local
  Whisper download and deletion, and update installation over active work in
  both the banner and Settings. Deleting the stored ASR API key in Settings
  now asks for confirmation in a modal and calls `clearAsrApiKey` only on
  confirm; new RU/EN keys `settings.asr.clearKeyTitle`, `clearKeyHint` and
  `clearKeyConfirm` are added. Existing confirmation texts/keys, action
  logic and busy states are preserved; Rust, commands, DTOs, database schema
  and export format are unchanged.

- Global toast notifications (UX-022): a small React `Toaster` and zustand
  store, with no new dependencies, show success/error results in the bottom
  right corner. Toasts auto-hide after 5 s (8 s for errors) and show a
  countdown progress bar, pause on hover and keyboard focus and resume the
  remaining time, have a close button, stack up
  to four (oldest evicted), respect `prefers-reduced-motion`, expose
  `role="status"`/`aria-live="polite"` or `role="alert"`, and use the semantic
  `status-*` tokens. Meeting deletion/export, Voice directory update/merge/
  delete, and meeting/directory action errors now use toasts instead of inline
  banners. The deletion toast shows each counter on its own line. Active
  processing polling moved from the Meetings screen to `App`
  so the list and card refresh on any screen; completion toasts appear only on
  an active → `ready` or terminal `failed` transition with localized
  `errors.<code>` text (unknown codes fall back to `errors.unknown`), without
  toasting starts, retries, cancellations, deletions, existing results, or
  polling errors. New keys `meetings.processingSuccess` and
  `meetings.processingFailed` are added in RU/EN. Rust, commands, DTOs,
  database schema and export format are unchanged.

- Honest speaker attribution in transcripts (UX-003 / ADR 0016). Diarization
  now keeps short-window `exclusive_turns` and `active_turns` per cluster
  (schema v5, additive migration `0005_speaker_attribution.sql`) instead of
  trusting one long turn. Words are attributed by overlapping active ranges;
  a speaker change or the start/end of overlap starts a new block, pauses up
  to 700 ms are joined. A block can have several speakers only during
  simultaneous speech and is marked “overlap”; UI and Markdown show cosine
  `similarity`, “Не определён” below `score_review`, and “Не разборчиво” when
  ASR confidence is too low or the text is empty. Voice examples, meeting
  excerpts and people clips prefer the clean short-window ranges. Meetings
  processed before UX-003 are upgraded lazily on the first card open: stored
  centroids and turns are reused to recompute short windows, transcript
  attribution is rebuilt without re-running ASR, and dirty examples are
  replaced when audio is still available. Clips also require a
  single-speaker segment, and voice examples additionally exclude any audio
  range overlapping a transcript segment with a second speaker or
  `SPK_UNKNOWN` — this removes short backchannels like “угу” that embedding
  windows alone can miss. Short-window thresholds are stricter, and similarity
  is derived from the linked voice profile when no stored confidence exists;
  Low-confidence blocks now show the best candidate with its similarity and a
  “below threshold, may be wrong” warning instead of a bare “Не определён”;
  `suggested`/`below_threshold` are part of `transcript.json` v2 and the
  source separation boundary is unchanged. The voice-profile
  gate is lowered from 30 s to 10 s (schema v6 data update for the shipped
  default): clusters from 10 s get a **Человек** and a profile, and existing
  `unknown` clusters are reconciled lazily on card open without rerunning ASR. `transcript.json` moves to
  v2 (`speakers[]`, `overlap`, `status`; deprecated `person_id` removed);
  Markdown is rendered from the same snapshot as blocks of time, speaker(s)
  with similarity, and text.

- Clean voice examples in the People directory (UX-021 / UX-019): during every
  successful processing the app stores up to three 3–8 s WAV fragments per
  person, one per “clear”, “good” and “poor” cluster-quality bucket. Fragments
  are cut from speech without overlap with another live cluster, prefer a
  source profile not yet represented (different microphones), and live in
  app-data `voices/<spk_XXXX>/` with a versioned JSON manifest — the SQLite
  schema is unchanged. Examples survive audio retention and meeting deletion,
  are backfilled lazily for older meetings that still have audio, are pruned
  when clusters are merged/split/unmatched, move with a person merge and are
  removed with the person. The person card lists them with play/pause,
  duration, quality weight, the presumed person and the source meeting; the
  asset protocol scope now also covers `$APPDATA/voices/**`. Voice examples and
  the older meeting excerpts share an inline player with play/pause, seek bar
  and timecode; meeting excerpts that overlap another live cluster are hidden.

- Light, dark and system themes (UX-011): Settings has an Appearance section
  with three immediate modes; the choice is persisted in
  `localStorage["meetingmemory.theme"]` and defaults to the system theme. The
  `dark` class, `color-scheme` and background are set by a tiny inline script
  before the first paint, system mode follows `prefers-color-scheme` live, and
  the Tauri window frame follows the active theme through
  `core:window:allow-set-theme`. Status, error, warning, success and info
  blocks now use semantic `status-*` tokens with separate soft backgrounds and
  borders for both themes instead of hardcoded light palettes. Database schema,
  DTOs, Tauri commands and the export format are unchanged.

- Honest processing informer (UX-007): the list and the meeting card no longer
  show `jobs.progress` as a frozen percentage. While processing runs they show
  the current **Stage** (`preparing`, `transcribing`, `diarizing`, `matching`,
  `aligning`), "Stage N of 5", a timer since the stage started and, in the card,
  the total time since the job was queued plus the completed/current/ahead
  stages. A pending job shows the queue time from `createdAt`, and a job waiting
  for a retry shows a countdown from `nextRetryAt` without a running timer or
  bar. `JobView` gains `createdAt` and `updatedAt`; database schema, migrations,
  progress values, stages, retries and the export format are unchanged.

- Naming through the People directory (UX-002): a person's name is edited in
  the directory card, not in a meeting review. When the person already appears
  in recordings, the save asks whether to show the new name everywhere, only in
  new recordings, or cancel. The additive
  `meeting_person_name_hidden(meeting_id, person_id, hidden_at)` table stores
  per-meeting visibility, so split/merge and reprocessing keep it; merging
  people moves the rows, deleting a person removes them, and deleting a meeting
  cascades. Hidden names show the stable `spk_XXXX` in the meeting card,
  transcript and export (`name: null` in JSON, `spk_XXXX` in Markdown) without
  changing the export schema. The person card now lists up to three playable
  excerpts per cluster from every recording, keeps the text when audio is gone,
  and offers "Show the name in all recordings" to undo an earlier refusal.

- Reprocess and delete meeting (UX-009): a meeting can be queued again with
  the current ASR, diarization and identity settings; old segments, speaker
  clusters (including superseded rows) and jobs are reset in one transaction,
  with localized `meeting_audio_missing` / `job_in_progress` errors. Deleting a
  meeting removes its transcript, clusters, jobs, audio file and (optionally)
  the voice profiles of people who appear only in that meeting; people are
  never deleted, profiles used in other meetings are kept, and the delete
  dialog explains the consequence for future speaker recognition. The
  append-only link history is retained. Database schema and export format are
  unchanged.

- Collapse the meeting card by clicking the selected recording again
  (UX-013): the detail card grows out of the right side of the selected
  recording at its size, moving right and up to its final place; collapsing
  plays the reverse. The card is transparent for the first ~12% of the
  expansion and fades in quickly, and fades out at the end of the collapse, so
  the full-size layout frame is not visible. A placeholder is shown while the
  card is collapsed. Reduced-motion users get an immediate toggle.

- Local offline ASR (TASK-022c): a bundled static whisper.cpp 1.9.6 CLI
  (`meetingmemory-whisper`, built from a pinned source with
  `GGML_OPENMP=OFF`) and a Rust `LocalAsrClient` that runs it without a shell,
  reads JSON from stdout, drains stderr without retaining it, enforces a
  timeout, and kills the process group on Unix / the direct child on Windows
  on cancel/timeout, and compensates leading silence before alignment. Six
  multilingual ggml models (tiny, base, small, medium, large-v3-turbo,
  large-v3) are pinned in `packaging/runtime-assets.json` but never bundled;
  they are downloaded explicitly with progress, cancellation and SHA-256
  verification into app-data `models/asr/<id>.bin`. Settings and onboarding
  offer Local Whisper or an OpenAI-compatible API, localized model status and
  download/delete flows, and `asr_provider = "local-whisper"` provenance in
  existing meeting columns. Database schema, diarization/matching pipeline and
  export format are unchanged.

- Platform packaging (TASK-022): a pinned `packaging/runtime-assets.json`
  with HTTPS URLs, sizes, SHA-256 and licenses; `assets:fetch`,
  `assets:verify` and `assets:clean`; safe zip/tar extraction; bundled ONNX
  Runtime 1.23.2 (dynamic, foundations on macOS), pyannote segmentation-3.0 and
  WeSpeaker ResNet34-LM (~32.5 MB); a static LGPL ffmpeg/ffprobe build without
  GPL/nonfree; five release targets (Windows x64, Linux x64/arm64, macOS
  arm64/x64) and `linux-aarch64` in `latest.json`; `check-release`,
  generated winget manifests and a Homebrew cask. The release workflow caches
  runtime assets and verifies draft assets before publication.
- Optional model downloads in Settings: CAM++ and ERes2NetV2 are fetched only
  after an explicit license confirmation, through a Rust command with
  channel progress, cancellation, bounded redirects/time/size, incremental
  SHA-256, `.part` + atomic rename and stable error codes. URLs, paths and
  checksums never reach the WebView and nothing is downloaded automatically.
- Bundled tools and environment overrides: `MEETINGMEMORY_FFMPEG` and
  `MEETINGMEMORY_FFPROBE` take priority, then a binary next to the executable,
  then `PATH`. `ORT_DYLIB_PATH` is set before ONNX initialization only when
  the user has not already set it; a missing library leaves the app usable.
- Signed auto-updates (TASK-021): official `tauri-plugin-updater` and
  `tauri-plugin-process`, `createUpdaterArtifacts`, a minisign public key and
  the GitHub Releases `latest.json` endpoint. Production builds check once per
  launch, Settings offers a manual check, and the UI shows version, plain-text
  release notes, download progress, install and restart with localized stable
  error codes. Installing over an active job asks for confirmation, and the
  `v*` release workflow creates a draft with updater `.sig` files and a
  four-platform `latest.json`. `npm run version:check` keeps `package.json`,
  `Cargo.toml` and `tauri.conf.json` in sync, and optional Windows/macOS
  signing hooks skip cleanly without certificates.
- Metadata-only ASR model discovery (TASK-020b): a **Check connection** button
  calls `GET {base}/models` without uploading audio, creating a job or writing
  to SQLite/keychain. A successful probe fills a model select, a saved model
  missing from the server list stays selected with a warning, and an
  unsupported/empty list falls back to manual input. Stable probe error codes,
  localized instructions, a language select with an “Other…” option and a
  remote-endpoint notice are included; the model list is not persisted and the
  audio consent gate in `start_meeting` is unchanged.
- First-run onboarding and a third **Settings** tab: privacy, ASR endpoint,
  local model catalog, audio retention and identity thresholds, with RU/EN
  strings and a skip path that never blocks importing a recording.
- SQLite-backed ASR settings (`asr_provider`, `asr_base_url`, `asr_model`,
  `asr_language`, `asr_cloud_consent`) with environment fallback and source
  reporting; the API key is stored only in the OS keychain and exposed to the
  WebView solely as `apiKeySet`.
- Managed `Runtime` that builds ASR/diarizer best-effort, applies new settings
  without a restart and lets the worker pick up the current `Arc` per job.
- Local/remote ASR classification with loopback-only plain HTTP, explicit
  remote consent, `asr_consent_required` gating and cooperative cancellation of
  active jobs when consent is revoked.
- Fixed local model catalog (pyannote segmentation-3.0, WeSpeaker ResNet34-LM,
  CAM++, ERes2NetV2), path resolution through env/app-data/resources, dimension
  validation and `installed`/`compatible` DTOs without paths.
- Explicit embedding-model migration with preview, `active_model`,
  stale-profile marking, recomputation from retained audio, optional archive of
  profiles whose audio was deleted, history events and an idempotent report.
- Retention preview/apply for existing meetings, deadline recalculation,
  `0`-day clearing and a six-hour cleanup schedule in the idle worker.
- Initial Tauri 2 + React 19 + TypeScript + Vite desktop scaffold with a
  start screen and RU/EN language switching.
- Tailwind CSS 4, shadcn/ui `Button`, zustand store, and react-i18next
  integration; no hardcoded user-facing strings.
- Pure TypeScript `src/core/` boundary with placeholder modules for the
  future identity and schema work.
- ESLint flat config, Node/Rust toolchain pinning, and Vitest smoke tests.
- GitHub Actions CI: frontend lint/typecheck/test/i18n/build, Rust
  fmt/clippy/check, Linux Tauri build without bundle, and Windows/macOS
  `cargo check`.
- Open-source packaging: `LICENSE` (AGPL-3.0-only), `NOTICE`,
  `THIRD_PARTY_LICENSES.md`, `README.md` and `README.ru.md`,
  `CONTRIBUTING.md` with DCO, `SECURITY.md`, `CODE_OF_CONDUCT.md`, and this
  changelog.
- GitHub issue forms for bug reports and feature requests, plus a pull request
  template.
- Synthetic start-screen screenshot in `docs/assets/start-screen.png`.
- Repository, homepage, and issue-tracker metadata in `package.json` and
  `Cargo.toml`.
- Local SQLite v1 storage: bundled `rusqlite` and `rusqlite_migration`,
  schema for meetings, people, voice profiles, meeting speakers, append-only
  link history, segments, jobs, settings, and ID sequences.
- Typed Rust repositories, little-endian `f32` embedding codec, monotonic
  `spk_`/`vp_`/`ms_` ID allocator, and database initialisation in Tauri setup
  under the platform app-data directory.
- Rust database tests and a `cargo test` step in CI.
- Local audio/video import through system `ffprobe`/`ffmpeg`: audio stream and
  duration checks, normalisation to mono 16 kHz `pcm_s16le` WAV, atomic writes
  under the platform app-data directory, sanitized tool errors, and synthetic
  WAV tests.
- `AudioImporter` in Tauri managed state and ffmpeg installation in the Linux
  CI job.
- OpenAI-compatible ASR adapter: multipart transcription requests, word and
  segment timestamps, typed errors, upload/response limits, sanitized provider
  diagnostics, and a loopback HTTP mock test suite.
- ASR configuration through `MEETINGMEMORY_ASR_URL` and related environment
  variables; the client is created in Tauri setup only when explicitly
  configured, and no provider is selected by default.
- `reqwest` with `rustls`/ring for HTTPS; the API key is held in memory and is
  never written to SQLite, logs, or errors.
- Local ONNX diarization: pyannote segmentation-3.0 and WeSpeaker ResNet34-LM
  through `ort` with dynamic ONNX Runtime loading, a pure-Rust kaldi-fbank
  front-end, over-cluster AHC with cosine/average linkage, deterministic
  `SPK_00…`/`SPK_UNKNOWN` labels, cluster centroids, `speech_ms`, and
  `quality`.
- Diarization configuration through
  `MEETINGMEMORY_DIARIZATION_SEGMENTATION_MODEL`,
  `MEETINGMEMORY_DIARIZATION_EMBEDDING_MODEL`, and
  `MEETINGMEMORY_DIARIZATION_THREADS`; `Option<Diarizer>` is created in Tauri
  setup only when both model paths are set. Models and ONNX Runtime are
  supplied locally and are not bundled yet.
- Rust identity layer: `match_cluster` reproduces the decision order from
  `docs/core-identity.md` §3.2, including score/review/auto thresholds,
  margin, quality and duration gates, model-triple compatibility, stale
  profiles, deterministic top-N candidates, and a live registry within one
  meeting.
- `register_diarization` writes meeting speaker clusters, people, voice
  profiles, and append-only link history in one SQLite transaction, creates
  `spk_XXXX`/`vp_XXXX` on a new person, initialises `active_model` on the
  first registration, and rejects duplicate meeting registration.
- `*_in` repository variants for people, voice profiles, and meeting speakers,
  `VoiceProfilesRepo::list_all`, `MeetingSpeakersRepo::has_clusters`, and
  redacted `Debug` for `VoiceProfile`/`MeetingSpeaker` so embeddings never
  reach logs.
- `diarize::Cluster.samples` records the number of exclusive centroid
  segments (fallback segments for `SPK_UNKNOWN`) instead of the turn count.
- ADR 0002 records why identity and matching live in Rust; identity docs,
  README EN/RU, and the project plan describe the new registration stage.
- Rust word alignment: `align_transcription` assigns every ASR word to one
  diarization turn by time overlap with the documented tie-break, snaps words
  within a 1000 ms gap, drops farther words, and builds speaker segments split
  by label change or pauses over 1500 ms.
- Fallback alignment for providers without word timestamps: each provider
  `AsrSegment` becomes one segment with empty `words`, using the same overlap
  and snap rules; transcript text is never synthesised into fake words.
- `persist_alignment` validates the meeting and every `local_label` against
  `meeting_speakers`, then replaces the meeting's `segments` in one SQLite
  transaction; repeated calls are idempotent and empty alignment clears old
  segments.
- `MeetingSpeakersRepo::list_labels`, redacted `Debug` for aligned segments
  and alignment statistics, and typed errors without transcript text.
- ADR 0003 records why alignment and segment persistence live in Rust;
  alignment docs, README EN/RU, and the project plan describe the new stage.
- Rust job queue and pipeline: one active `pipeline` job per meeting, stages
  `preparing` → `transcribing` → `diarizing` → `matching` → `aligning` → done,
  persisted progress, three attempts with 30-second exponential backoff, and
  meeting statuses `processing`/`ready`/`failed`.
- Cooperative cancellation between stages, restart recovery for jobs left
  running, atomic claim/complete/fail transitions, and sanitized job errors.
- Idempotent retries: registered speaker clusters are reused instead of
  re-matched, and `segments` are replaced atomically; ASR provider, model, and
  language are stored on the meeting after transcription.
- `PipelineExecutor` keeps ASR and ONNX diarization out of queue tests;
  `LocalPipeline` connects the configured clients to identity and alignment.
- ADR 0004 records why the queue lives in Rust; project docs and README EN/RU
  describe the queue and the remaining UI/worker work.
- Local audio retention: `audio_retention_days` in `settings` (7-day default,
  `0` disables automatic deletion), canonical UTC deadlines, and `cleanup` in
  Tauri setup after queue recovery.
- Retention deletes only expired normalized WAVs for `ready` or terminal
  `failed` meetings without an active job; `imported`/`processing` meetings
  are skipped and `audio_path` is cleared without touching transcripts,
  segments, embeddings, profiles, people, jobs, or history.
- Safe deletion builds the path from a validated `meeting_id` instead of
  `audio_path`, removes only regular files inside the app-data `audio/`
  directory, and ignores symlinks, directories, nested paths, and unknown
  names.
- Orphan `<id>.wav` files and `.wav.part` leftovers older than 24 hours are
  removed; fresh partials, referenced files, and unknown names stay.
- Idempotent per-file cleanup reports due/deleted/missing/skipped/failed and
  orphan/partial counts without absolute paths or PII; synthetic tempdir and
  in-memory SQLite tests need no ffmpeg, models, or real recordings.
- ADR 0005 records why audio retention lives in Rust; project docs, identity
  privacy notes, and README EN/RU describe the retention policy.
- First desktop workflow: Tauri commands `list_meetings`, `get_meeting`,
  `import_meeting`, `start_meeting`, `cancel_meeting`,
  `meeting_audio_source`, and `runtime_status` over testable Rust services.
- Safe camelCase DTOs for meetings, jobs, speakers, segments, and runtime
  status; no `audio_path`, embeddings, SQL, ASR URL, or keys reach the WebView.
- `UiError { code }` with stable `snake_case` codes and RU/EN translations.
- Import through the system dialog and drag-and-drop using
  `tauri-plugin-dialog`; `uuid`-based `mtg_` meeting IDs and best-effort WAV
  cleanup when the database insert fails.
- Single background worker thread that drains `queue::run_next`, wakes on
  `Worker::notify`, and waits on a condition variable for retries.
- Meeting list with title, date, duration, status, progress, stage, and
  attempts; one-second polling only while work is active.
- Meeting card with metadata, speaker names or local labels, ASR
  provider/model, retention deadline, transcript, and diagnostics for failed
  jobs.
- Audio playback through the Tauri asset protocol scoped to
  `$APPDATA/audio/**`, with click-to-seek and active-row highlighting;
  transcripts remain available after retention removes the WAV.
- `JobsRepo::latest_for_meeting`, ADR 0006, and README EN/RU updates for the
  first UI and worker.

- Schema v2 migration `0002_speaker_samples.sql` adds
  `meeting_speakers.samples`; diarization registration writes the centroid
  segment count and old v1 rows keep a truthful `0`.
- Rust `identity/manual` operations: search compatible people, confirm an
  existing person with a server-recalculated score, create a new person with a
  gated voice profile, rename a linked person without changing status, and mark
  a review cluster unknown.
- Tauri commands `assign_speaker`, `create_speaker_person`,
  `rename_speaker_person`, `mark_speaker_unknown`, and `search_people`; all
  mutations return a fresh `MeetingDetail`.
- Safe speaker DTOs with cluster ID, profile ID, margin, quality, candidates,
  an up-to-8-second excerpt range, and profile eligibility; no embeddings,
  profile vectors, audio paths, SQL, or keys.
- Speaker review block in the meeting card with candidates, name search,
  new-person form, profile-eligibility hints, confirm/unknown/skip actions,
  and a short excerpt that reuses the existing player and pauses at its end.
- New stable error codes and RU/EN translations for speaker, person, profile,
  identity, and name failures.
- ADR 0007, README EN/RU, project plan, identity docs, and tests for schema v2,
  manual decisions, DTOs, the review UI, search, excerpt playback, locking, and
  error mapping.
- Rust `identity/people` directory operations: case-insensitive name/alias
  search in Rust, edited names/aliases/notes/colors with deterministic
  cleaning, merge under the §7.4 rules including source aliases, privacy
  deletion, and gated additional voice profiles with history-based
  idempotency.
- Repository methods for active people, profile counts/reassignment/deletion,
  cluster reassignment/depersonalization/counts, and `profile_create` history
  lookup.
- Tauri commands `list_people`, `get_person`, `update_person`, `merge_people`,
  `delete_person`, and `add_speaker_profile`; safe `camelCase` DTOs with no
  embeddings or audio paths, plus `SpeakerView.profile_add`.
- People tab without a router, searchable master-detail directory, editable
  person card with profiles and meetings, merge and delete confirmations, and
  the “Remember this voice” action in speaker review.
- New stable error codes and RU/EN translations for alias, color, notes,
  same-person, already-recorded, and ineligible-profile failures.
- ADR 0008, README EN/RU, project plan, identity docs, and tests for the
  directory, merge/delete rules, profile limits, DTOs, navigation, and
  profile-add gates.
- Rust `identity/clusters` operations: merge 2–16 clusters, two-phase split
  with range embeddings recomputed from the WAV, and unmatch; all writes share
  one SQLite transaction and are blocked while a job is active.
- `Diarizer::embed_ranges` and balanced turn windows, `align::reassign_segments`
  for word-accurate transcript relabelling, and repository helpers for
  `superseded`, relabel, insert, and delete.
- Tauri commands `merge_speakers`, `split_speaker` (async, `spawn_blocking`),
  and `unmatch_speaker`; `SpeakerView.turns`, `ClusterEditResult`, and new
  stable error codes without embeddings, audio paths, SQL, or keys.
- Speaker selection, merge/split/unmatch dialogs, localized success and error
  messages, `refreshIfLoaded` for the people directory, and frontend tests for
  selection, dialogs, disabled split states, and unmatch.
- Queue retries now ignore `superseded` clusters so a retry cannot relabel words
  back to retired clusters.
- ADR 0009, README EN/RU, project plan, identity docs, and tests for merge,
  split, unmatch, labels/IDs, transcript reassignment, DTOs, and UI.
- Transcript export: Rust module `export` builds the `transcript.json` v1
  contract and renders deterministic `transcript.md` from one database
  snapshot, in Russian or English.
- Schema v3 migration `0003_meeting_provenance.sql` adds nullable
  `meetings.diarization_model` and `meetings.diarization_version`; the
  pipeline records them after diarization, including retries that reuse
  already registered clusters.
- Export gates on `ready` status and no active job, excludes `superseded`
  clusters, keeps full word timestamps, rejects dangling labels and words
  outside the segment, and requires one consistent embedding model.
- Both files are written as `<meeting_id>.transcript.json` and
  `<meeting_id>.transcript.md` through temporary `.part` siblings; symlinks,
  directories, and non-regular targets are rejected, and only file names are
  returned to the UI.
- Tauri command `export_meeting`, safe `ExportResult` DTO, folder selection
  through the existing `dialog:allow-open` permission, the Export button with
  localized success and error messages, and new stable error codes.
- ADR 0010, README EN/RU, project plan, identity docs, schema notes, and tests
  for the JSON shape, Markdown escaping and determinism, file writing, status
  gates, migration, provenance, DTOs, and UI.

### Fixed

- Diarization with the bundled runtime (TASK-022g): ONNX Runtime was updated
  from 1.22.0 to 1.23.2 and the `ort` feature from `api-22` to `api-23`.
  `GraphOptimizationLevel::Level3` maps to `ORT_ENABLE_LAYOUT = 3`, which only
  ONNX Runtime 1.23 accepts; 1.22 failed with
  `graph_optimization_level is not valid` and the UI reported an unavailable
  model. macOS now pins separate arm64 and x86_64 wheels because 1.23 has no
  `universal2` build. `assets:verify` rejects a runtime whose `apiVersion` or
  `major.minor` version does not match the `api-NN` feature of the `ort` crate.
- Release smoke (TASK-022b): the bundled LGPL ffmpeg no longer embeds the
  maintainer's build path in its `configuration`/datadir strings and
  `ffbuild/config.mak`. The build installs with `--prefix=/usr` through
  `DESTDIR`, and both the build and `assets:fetch --check` fail when a staged
  binary contains the repository root path.
- LGPL relink materials — static libraries, headers, ffmpeg/ffprobe object
  files and the exact build config — are packaged per target and attached to
  every draft release; `check-release --relink` requires all five archives.

### Changed

- Audio is no longer deleted by default (UX-012). Retention now has three
  modes stored in `settings.audio_retention_mode` without a schema migration:
  `keep` (default; new and existing installs keep audio until the meeting is
  deleted), `after_processing` (delete the full audio only after a successful
  `ready`, including every successful reprocess), and `days` (`1..=3650`, the
  previous deadline behavior). Legacy installs are read compatibly: a stored
  positive `audio_retention_days` becomes `days`, while a missing value or `0`
  becomes `keep`; `DEFAULT_AUDIO_RETENTION_DAYS = 7` is now only a legacy
  fallback. Saving `keep` or `after_processing` clears existing deadlines, so
  returning to `days` never deletes anything without an explicit
  preview/apply. `keep` still runs orphan and stale `.part` cleanup. Retention
  removes only the normalized WAV; transcripts, clusters, voice profiles,
  people, history and `voices/` examples remain. The settings and onboarding
  UI expose a radiogroup with consequences explained before saving, the day
  field appears only in `days`, preview/apply are `days`-only, and
  “Reprocess” is disabled without audio.
- The “People” section is renamed to “Справочник голосов” / “Voice directory”
  in the tab, screen title, hint, tests and docs (UX-018). i18n keys, commands,
  DTOs, database schema and export format are unchanged; the “Проверить
  спикеров” action keeps its wording.
- Short diarization clusters no longer become separate speakers (UX-001).
  Before registration, clusters shorter than `min_speech_match_ms` (10 s by
  default, read from identity settings) are folded into one `SPK_UNKNOWN`
  cluster: their turns, `speech_ms` and `samples` are aggregated. Folded
  clusters are not written as separate `meeting_speakers` rows and never enter
  matching. The aggregate `SPK_UNKNOWN` row is still registered once (needed
  for turn/alignment integrity), but it is never matched: status is always
  `unknown`, `person_id`/`profile_id` and candidates stay empty, and no voice
  profile is created. The speaker review screen shows one localized
  “Other voices” row with playback instead of dozens of unnameable entries.
  The diarization algorithm, AHC threshold, database schema and export format
  are unchanged. The gate applies on a new pipeline run; an already registered
  meeting is not recalculated without re-importing it.
- Short diarization fragments are attached to the nearest speaker (UX-010).
  After the speech gate, a cluster shorter than `min_speech_match_ms` is
  relabelled to the gated cluster whose centroid is at cosine ≥ 0.60 and at
  least 0.10 closer than the runner-up; the rest still fold into
  `SPK_UNKNOWN`. Gated clusters whose centroids reach cosine ≥ 0.80 with a
  0.10 margin to the next competing pair are merged first. Turns, `speech_ms`
  and `samples` are summed, but the target centroid, quality and voice profile
  are not recomputed, so profiles stay clean. Labels are renumbered
  deterministically with `SPK_UNKNOWN` last, no turn is lost, and a second run
  is a no-op. Thresholds are Rust constants with no settings key; the AHC
  threshold, database schema and export format are unchanged.

- Repository documentation now links the product plan, identity design, JSON
  Schemas, contribution rules, security policy, and third-party attribution.
- SQLite is accessed only from Rust; the earlier `tauri-plugin-sql` plan was
  replaced by `rusqlite`.
- ASR plain HTTP is limited to loopback endpoints; remote endpoints require
  HTTPS, redirects are disabled, and only explicitly configured endpoints
  receive audio.

### Security

- Update bundles must match the embedded minisign public key; unsigned or
  tampered artifacts are rejected. The private key and password stay only in
  GitHub Actions secrets, and the tag-only release workflow creates a draft
  without exposing secrets to fork pull requests.
- Documented private vulnerability reporting and sensitive-data handling in
  `SECURITY.md`; no real recordings, transcripts, PII, keys, databases, or
  voice embeddings are included in the repository.
