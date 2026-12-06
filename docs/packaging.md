# Packaging runtime assets

This document explains how MeetingMemory bundles ONNX Runtime, the base
diarization models and ffmpeg without committing binaries to git. The design
decisions are recorded in
[ADR 0012](adr/0012-packaging-runtime-assets.md).

## Files in git and files on disk

Committed:

- `packaging/runtime-assets.json` — versions, HTTPS URLs, sizes, SHA-256,
  archive members, licenses and target destinations;
- `packaging/winget/` — winget templates;
- `packaging/homebrew/Casks/meetingmemory.rb.template` — cask template;
- `scripts/fetch-runtime-assets.mjs`, `scripts/verify-runtime-assets.mjs`,
  `scripts/build-ffmpeg.mjs`, `scripts/lib/*` (including `whisper.mjs`);
- `src-tauri/tauri.release*.conf.json` — release-only bundle configuration.

Never committed (ignored by git):

- `.cache/runtime-assets/` — downloaded archives;
- `.cache/ffmpeg-build/` — ffmpeg source tree and build output;
- `.cache/whisper-build/` — whisper.cpp source tree and build output;
- `src-tauri/resources/models/` — base ONNX models;
- `src-tauri/resources/asr/` — optional local ASR staging (ignored; runtime
  models live in app data `models/asr/`);
- `src-tauri/resources/ort/` — ONNX Runtime shared library;
- `src-tauri/resources/ffmpeg-build-info.json`;
- `src-tauri/binaries/ffmpeg-*`, `ffprobe-*`, `meetingmemory-whisper-*`;
- `dist/ffmpeg-relink/` — generated LGPL relink archives.

`npm run assets:verify` also fails if git tracks a file with an installer,
library or model extension.

## Commands

```bash
npm run assets:verify
npm run assets:fetch -- --target x86_64-unknown-linux-gnu
npm run assets:fetch -- --target x86_64-unknown-linux-gnu --only models,ort
npm run assets:fetch -- --target x86_64-unknown-linux-gnu --only ffmpeg
npm run assets:fetch -- --target x86_64-unknown-linux-gnu --only whisper
npm run assets:fetch -- --all-models --only models
npm run assets:fetch -- --check --target x86_64-unknown-linux-gnu
npm run ffmpeg:relink -- --target x86_64-unknown-linux-gnu
npm run assets:clean
```

`--only` accepts `models`, `ort`, `ffmpeg`, `whisper` (comma separated). Without
`--target` the host triple is used. Without `--all-models`, only models with
`"bundled": true` are fetched. `--check` verifies staged files and never
downloads; `--clean` removes caches and staged outputs.

## Integrity rules

`scripts/lib/runtime-assets.mjs` validates:

- `schema: 1`;
- plain HTTPS URLs without credentials, query strings or fragments;
- SHA-256 exactly 64 lowercase hex characters;
- positive integer sizes;
- supported target triples;
- safe relative destinations under `ort/` or `models/`;
- unique model ids and file names;
- a license and license URL for every component;
- ffmpeg configure flags that disable GPL and nonfree components.

Downloads are retried, redirects are limited, and only HTTPS is accepted. A
mismatched archive is deleted, not used. Archive extraction:

- zip: parsed in-process, only the requested member is inflated;
- tar.gz/tar.xz/tar.bz2: listed first, unsafe paths and links are rejected,
  only the requested member is streamed out;
- the extracted file must match `fileSha256` and `fileSize`;
- the final file is written through a `.part` file and renamed atomically.

If anything fails, no partially extracted set is left behind.

## ONNX Runtime

`onnxruntime.version` is `1.23.2`, matching `ort = 2.0.0-rc.15` with
`api-23`. Shared libraries are extracted from Microsoft's official PyPI
wheel distribution, pinned by URL and SHA-256:

| Target | Destination |
|---|---|
| `x86_64-pc-windows-msvc` | `resources/ort/onnxruntime.dll` |
| `x86_64-unknown-linux-gnu` | `resources/ort/libonnxruntime.so` |
| `aarch64-unknown-linux-gnu` | `resources/ort/libonnxruntime.so` |
| macOS arm64/x64 | `resources/ort/libonnxruntime.dylib` |

The runtime and the crate feature must expose the same API version: the
diarizer requests `GraphOptimizationLevel::Level3`, which `ort` rc.15 maps to
`ORT_ENABLE_LAYOUT = 3`, and that level exists only in ONNX Runtime 1.23.
A 1.22 runtime rejects the session with
`ModelLoad("graph_optimization_level is not valid")`. `npm run assets:verify`
therefore fails when `onnxruntime.apiVersion` differs from the `api-NN`
feature in `src-tauri/Cargo.toml`, or when the pinned `major.minor` version
does not map to `apiVersion` (API 23 ↔ 1.23).

ONNX Runtime 1.23 no longer ships a macOS `universal2` wheel. Apple Silicon
and Intel builds are pinned separately (`macosx_13_0_arm64` and
`macosx_13_0_x86_64`); both extract `libonnxruntime.1.23.2.dylib` to
`resources/ort/libonnxruntime.dylib`.

On macOS the dylib is listed in `bundle.macOS.frameworks`, so Tauri places it
in `Contents/Frameworks` and signs it with the application. On Windows and
Linux the `ort/` directory is copied into application resources.

At startup `runtime::configure_ort_dylib` finds the library and sets
`ORT_DYLIB_PATH` before any ONNX session is created. An explicit
`ORT_DYLIB_PATH` is never overridden. A missing library is not fatal: the app
opens, the model status explains the problem, and no absolute path appears in
the UI or logs.

## ffmpeg and ffprobe (LGPL)

`npm run assets:fetch -- --only ffmpeg` downloads
`ffmpeg-7.1.1.tar.xz`, verifies its SHA-256 and builds a static LGPL pair.
The configure line is stored in the manifest and disables GPL, nonfree,
network, documentation, debug and autodetection. Encoders and muxers are
limited to `pcm_s16le` and `wav`; decoders and demuxers for the supported
formats remain enabled.

Outputs are named `binaries/ffmpeg-<target>` and
`binaries/ffprobe-<target>` (`.exe` on Windows), with additional
`meetingmemory-ffmpeg-<target>` / `meetingmemory-ffprobe-<target>` copies used
as `externalBin`. The prefixed names avoid installing `/usr/bin/ffmpeg` from
the `.deb`/`.rpm`, which would conflict with the distribution package. Tauri
copies them next to the application executable and includes them in macOS
signing. `resources/ffmpeg-build-info.json` records the
version, target, source URL/hash, install prefix and configure line; it
contains no local paths.

The build uses `--prefix=/usr` and installs through `DESTDIR` into the build
cache. A cache-local prefix used to end up in the compiled `configuration`
string, datadir and `ffbuild/config.mak`, exposing the maintainer's home
directory in the shipped binary. The build and `assets:fetch --check` now fail
if a staged binary still contains the repository root path.

### LGPL relink materials

`npm run ffmpeg:relink -- --target <triple>` packages everything needed to
relink a modified ffmpeg against the same build:

- `lib/*.a` — static `libav*`/`libsw*` libraries;
- `include/` — installed public headers;
- `fftools/*.o` — ffmpeg/ffprobe front-end object files;
- `config/` — `config.mak`, `config.h` and `config_components.h` from the
  exact build;
- `README.txt` — source offer, configure line and a relink outline.

The archive is written to `dist/ffmpeg-relink/ffmpeg-<version>-<target>-
relink.tar.gz` and is never committed. Every release job attaches its own
archive to the draft; `check-release --relink` requires all five. The command
also rejects staged files that contain the repository root path.

On Windows the build runs in an MSYS2 MINGW64 shell with `LDFLAGS=-static`.
On Linux and macOS it uses the native compiler, `make`, `nasm` and `yasm`.

Development keeps working without bundled tools:

1. `MEETINGMEMORY_FFMPEG` / `MEETINGMEMORY_FFPROBE`;
2. `meetingmemory-ffmpeg` / `meetingmemory-ffprobe`, then `ffmpeg` / `ffprobe`
   next to the current executable;
3. `ffmpeg` / `ffprobe` from `PATH`.

## Whisper engine (externalBin)

Release builds bundle a static `whisper-cli` 1.9.6 from
`https://github.com/ggml-org/whisper.cpp/archive/refs/tags/v1.9.6.tar.gz`
(SHA-256 `7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445`).
`npm run assets:fetch -- --only whisper` builds it natively and writes
`binaries/meetingmemory-whisper-<target>` (`.exe` on Windows). The manifest
pins:

- `BUILD_SHARED_LIBS=OFF` — a single file usable as `externalBin`;
- `WHISPER_BUILD_TESTS=OFF` and `WHISPER_BUILD_EXAMPLES=ON` — only the CLI;
- `GGML_OPENMP=OFF` — no `libgomp`/`vcomp` runtime dependency;
- `-ffile-prefix-map` (or MSVC `/pathmap:`) — no local build path is embedded
  in the binary.

The build requires CMake and a C++17 compiler (GitHub runners include both);
it is cached in `.cache/whisper-build/` by source hash and target. The output
is ~3.3 MB on Linux x64. `tauri.release.conf.json` lists it in
`externalBin`; Tauri copies and signs it next to the application executable.

Development resolves the engine in this order:

1. `MEETINGMEMORY_WHISPER`;
2. `meetingmemory-whisper` (or `whisper-cli`) next to the current executable;
3. `meetingmemory-whisper` (or `whisper-cli`) in `PATH`.

A missing engine is not fatal: the app opens and local transcription reports
`asr_engine_missing`. For `npm run dev:local`, stage the engine once with
`npm run assets:fetch -- --only whisper`; the script sets
`MEETINGMEMORY_WHISPER` to the staged target binary.

## Whisper models

The six multilingual models are **not bundled**. The manifest pins their HTTPS
URLs, sizes, SHA-256 and MIT license in `asrModels`. The user downloads a model
explicitly from Settings; it is stored as
`<app-data>/models/asr/<id>.bin`. The recommended default is `whisper-small`
(q5_1, ~190 MB). The catalog includes tiny, base, small, medium,
large-v3-turbo and large-v3. URLs, paths and hashes never reach the WebView.
Downloads reuse the same `.part`, size/redirect limit, incremental SHA-256,
cancellation and atomic rename path as the optional diarization models. On
first activation the model SHA-256 is verified again; a `<id>.verified` marker
keyed by size and mtime caches the result so the settings view does not rehash
large files.

## Release configuration

`src-tauri/tauri.conf.json` remains resource-free. The release workflow adds:

- `src-tauri/tauri.release.conf.json` — base models and `externalBin`
  (ffmpeg, ffprobe and `meetingmemory-whisper`);
- `src-tauri/tauri.release.linux.conf.json` — ORT in resources;
- `src-tauri/tauri.release.windows.conf.json` — ORT in resources;
- `src-tauri/tauri.release.macos.conf.json` — ORT as a framework.

`tauri dev`, `npm run ci`, `cargo test` and `tauri build --no-bundle` do not
read the release configs and do not need downloaded assets.

## Verifying Linux bundles

After a release build, check the packaged layout before publishing:

```bash
dpkg-deb -c src-tauri/target/release/bundle/deb/*/*.deb | \
  grep -E 'meetingmemory-(ffmpeg|whisper)|models/|ort/|ffmpeg-build-info'
! dpkg-deb -c src-tauri/target/release/bundle/deb/*/*.deb | grep -E '/usr/bin/ffmpeg$|/usr/bin/ffprobe$'

src-tauri/target/release/bundle/appimage/*.AppImage --appimage-extract
find squashfs-root/usr -maxdepth 4 | grep -E 'meetingmemory-(ffmpeg|whisper)|models/|ort/|build-info'

strings squashfs-root/usr/bin/meetingmemory-ffmpeg | grep -F "$PWD"
strings squashfs-root/usr/bin/meetingmemory-whisper | grep -F "$PWD"
```

The last command must print nothing. `.deb` and `.rpm` must contain
`usr/bin/meetingmemory-ffmpeg` and `usr/bin/meetingmemory-ffprobe`, never plain
`usr/bin/ffmpeg`. Both package formats and the AppImage must contain `models/`,
`ort/`, `ffmpeg-build-info.json` and `meetingmemory-whisper` (without a
target suffix; Tauri strips it from `externalBin`). The ASR model
files are not in the bundle; they appear under app data after a user download. The build-info file has only version,
target, URL, SHA-256 and configure data.

## winget

`scripts/build-release-report.mjs` scans the downloaded draft assets and
computes SHA-256 for the Windows NSIS installer and both macOS dmgs.
`scripts/render-packaging.mjs` fills the templates in `packaging/winget/` and
writes the result to `dist/packaging/winget/`.

The first submission is a manual pull request to `microsoft/winget-pkgs`:

1. download the draft release assets;
2. run the two scripts above;
3. validate the three YAML files with `winget validate`;
4. copy them to `manifests/s/Spock5618/MeetingMemory/<version>/` in a fork;
5. open a PR.

Later updates can use `wingetcreate update --submit` with a `WINGET_TOKEN`
repository secret. Without the token the workflow uploads the manifests as an
artifact and the maintainer repeats the manual step. Tokens are never logged
or committed.

## Homebrew

`render-packaging.mjs` also fills
`packaging/homebrew/Casks/meetingmemory.rb.template`. The cask has separate
`on_arm` and `on_intel` URL/SHA-256 pairs, `app "MeetingMemory.app"` and
`zap trash:` entries for the application data directory.

Publish to the project tap `Spock5618/homebrew-tap`, cask `meetingmemory`:

```bash
brew audit --cask --strict ./meetingmemory.rb
brew install --cask spock5618/tap/meetingmemory
```

With `HOMEBREW_TAP_TOKEN` the release workflow commits the generated cask to
the tap. Without it the cask is an artifact and is copied manually. Do not
submit to `homebrew/cask` in v0.1.

## What not to commit

- models, dylib/dll/so, ffmpeg, installers, archives;
- audio, video, transcripts, embeddings or voice profiles;
- `.env`, keychain dumps, certificates, private keys, PFX files;
- absolute user paths and machine-specific signing configuration.

Before publishing run the checks from `AGENTS.md`, `docs/releasing.md` and
`SECURITY.md`.
