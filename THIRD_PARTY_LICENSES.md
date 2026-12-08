# Third-party licenses

This file is a manually maintained starting inventory of third-party
components used by MeetingMemory. It covers the current application scaffold
and the models and audio components planned for the local transcription
pipeline.

> **Status note.** This is not a complete legal audit of transitive
> dependencies. Automated license auditing (`cargo deny`, npm license checks)
> is planned as a separate task. Runtime binaries and models are pinned by
> URL and SHA-256 in `packaging/runtime-assets.json`; they are not committed.
> The resolved dependency graphs are in `package-lock.json`,
> `src-tauri/Cargo.lock`, and `THIRD_PARTY_LICENSES.md` should be updated
> whenever dependencies change.

## Current JavaScript runtime dependencies

Versions are taken from `package-lock.json` on 2026-12-06.

| Component | Version | License | How it is used | Upstream / license link |
|---|---|---|---|---|
| `@tauri-apps/api` | 2.13.0 | MIT OR Apache-2.0 | JavaScript API for the Tauri shell | <https://github.com/tauri-apps/tauri> |
| `@tauri-apps/plugin-dialog` | 2.9.0 | MIT OR Apache-2.0 | Native file-open dialog for audio import | <https://github.com/tauri-apps/plugins-workspace> |
| `@tauri-apps/plugin-updater` | 2.14.1 | MIT OR Apache-2.0 | Check, download and install signed updates | <https://github.com/tauri-apps/plugins-workspace> |
| `@tauri-apps/plugin-process` | 2.4.0 | MIT OR Apache-2.0 | Relaunch the app after an update | <https://github.com/tauri-apps/plugins-workspace> |
| `react` | 19.3.1 | MIT | UI rendering | <https://github.com/facebook/react> |
| `react-dom` | 19.3.1 | MIT | React DOM renderer | <https://github.com/facebook/react> |
| `i18next` | 27.2.10 | MIT | Internationalization core | <https://github.com/i18next/i18next> |
| `react-i18next` | 18.0.3 | MIT | React bindings for i18next | <https://github.com/i18next/react-i18next> |
| `zustand` | 5.1.0 | MIT | Client-side state store | <https://github.com/pmndrs/zustand> |
| `tailwind-merge` | 3.7.3 | MIT | Merging Tailwind CSS classes | <https://github.com/dcastil/tailwind-merge> |
| `clsx` | 2.1.1 | MIT | Conditional CSS class names | <https://github.com/lukeed/clsx> |
| `class-variance-authority` | 0.7.1 | Apache-2.0 | Component variant definitions | <https://github.com/joe-bell/cva> |
| `@radix-ui/react-slot` | 1.5.0 | MIT | Slot primitive used by shadcn/ui | <https://github.com/radix-ui/primitives> |
| `tailwindcss` | 4.3.5 | MIT | CSS build tooling; compiled CSS ships with the app | <https://github.com/tailwindlabs/tailwindcss> |

## Current Rust dependencies

Versions are from `src-tauri/Cargo.lock` on 2026-12-06. Tauri and its official
crates are dual-licensed under MIT OR Apache-2.0. This table lists
representative crates; the lockfile is the source of truth for the resolved
graph. System GUI libraries are provided by the operating system or platform
toolchain and are not redistributed by this repository.

| Component | Version | License | How it is used | Upstream / license link |
|---|---|---|---|---|
| `tauri` | 2.13.0 | MIT OR Apache-2.0 | Desktop application shell and runtime | <https://github.com/tauri-apps/tauri> |
| `tauri-build` | 2.8.0 | MIT OR Apache-2.0 | Build-time Tauri code generation | <https://github.com/tauri-apps/tauri> |
| `tauri-runtime` | 2.13.0 | MIT OR Apache-2.0 | Runtime abstraction | <https://github.com/tauri-apps/tauri> |
| `tauri-runtime-wry` | 2.13.0 | MIT OR Apache-2.0 | WebView integration | <https://github.com/tauri-apps/tauri> |
| `tauri-utils` | 2.11.0 | MIT OR Apache-2.0 | Shared Tauri utilities | <https://github.com/tauri-apps/tauri> |
| `tauri-plugin-dialog` | 2.9.0 | MIT OR Apache-2.0 | Native file-open dialog command | <https://github.com/tauri-apps/plugins-workspace> |
| `tauri-plugin-updater` | 2.14.1 | MIT OR Apache-2.0 | Signed update check/download/install with minisign verification | <https://github.com/tauri-apps/plugins-workspace> |
| `tauri-plugin-process` | 2.4.0 | MIT OR Apache-2.0 | Restart the application after installing an update | <https://github.com/tauri-apps/plugins-workspace> |
| `http-range` | 0.1.6 | MIT | Range handling for the Tauri asset protocol | <https://github.com/omerk/http-range> |
| `uuid` | 1.29.3 | Apache-2.0 OR MIT | `mtg_` meeting identifiers generated in Rust | <https://github.com/uuid-rs/uuid> |
| `wry` | 0.58.2 | MIT OR Apache-2.0 | Cross-platform WebView library | <https://github.com/tauri-apps/wry> |
| `tao` | 0.38.0 | MIT OR Apache-2.0 | Cross-platform windowing | <https://github.com/tauri-apps/tao> |
| `serde` | 1.0.229 | MIT OR Apache-2.0 | Serialization | <https://serde.rs/> |
| `serde_json` | 1.0.154 | MIT OR Apache-2.0 | JSON serialization | <https://serde.rs/> |
| `sha2` | 0.11.3 | MIT OR Apache-2.0 | Incremental SHA-256 verification of downloaded models | <https://github.com/RustCrypto/hashes> |
| `rusqlite` | 0.43.0 | MIT | Local SQLite access layer | <https://github.com/rusqlite/rusqlite> |
| `rusqlite_migration` | 2.9.0 | Apache-2.0 | Embedded schema migrations via `PRAGMA user_version` | <https://github.com/cljoly/rusqlite_migration> |
| `libsqlite3-sys` | 0.40.0 | MIT | Bundled SQLite bindings used by `rusqlite` | <https://github.com/rusqlite/rusqlite> |
| `hound` | 3.5.1 | Apache-2.0 | WAV decoding for the diarization pipeline | <https://github.com/ruuda/hound> |
| `kaldi-fbank` | 0.3.0 | Apache-2.0 | Pure-Rust Kaldi-compatible fbank features for speaker embeddings | <https://github.com/ryaningli/kaldi-fbank> |
| `realfft` | 3.5.1 | MIT | Real FFT used by `kaldi-fbank` | <https://github.com/HEnquist/realfft> |
| `rustfft` | 6.4.1 | MIT OR Apache-2.0 | FFT implementation used by `realfft` | <https://github.com/ejmahler/RustFFT> |
| `ort` | 2.0.0-rc.15 | MIT OR Apache-2.0 | Safe Rust bindings for ONNX Runtime | <https://github.com/pykeio/ort> |
| `ort-sys` | 2.0.0-rc.15 | MIT OR Apache-2.0 | Raw ONNX Runtime bindings; the runtime is loaded dynamically | <https://github.com/pykeio/ort> |
| `libloading` | 0.9.1 | ISC | Dynamic loading of the ONNX Runtime shared library | <https://github.com/nagisa/rust_libloading> |
| `ndarray` | 0.17.2 | MIT OR Apache-2.0 | Tensor construction for ONNX inputs/outputs | <https://github.com/rust-ndarray/ndarray> |
| `thiserror` | 2.0.21 | MIT OR Apache-2.0 | Typed error definitions | <https://github.com/dtolnay/thiserror> |
| `reqwest` | 0.13.5 | MIT OR Apache-2.0 | HTTP client for the OpenAI-compatible ASR endpoint | <https://github.com/seanmonstar/reqwest> |
| `rustls` | 0.23.48 | Apache-2.0 OR ISC OR MIT | TLS implementation used by the ASR client | <https://github.com/rustls/rustls> |
| `ring` | 0.17.14 | Apache-2.0 AND ISC | Cryptographic provider for rustls | <https://github.com/briansmith/ring> |
| `rustls-platform-verifier` | 0.7.1 | MIT OR Apache-2.0 | OS certificate verification for rustls | <https://github.com/rustls/rustls-platform-verifier> |
| `rustls-webpki` | 0.103.17 | ISC | Certificate validation for rustls | <https://github.com/rustls/webpki> |
| `hyper` | 1.13.0 | MIT | HTTP implementation used by reqwest | <https://github.com/hyperium/hyper> |
| `hyper-rustls` | 0.27.10 | Apache-2.0 OR ISC OR MIT | Rustls integration for hyper | <https://github.com/rustls/hyper-rustls> |
| `tokio-rustls` | 0.26.6 | MIT OR Apache-2.0 | Asynchronous rustls streams for tokio | <https://github.com/rustls/tokio-rustls> |
| `url` | 2.5.9 | MIT OR Apache-2.0 | URL parsing and endpoint construction | <https://github.com/servo/rust-url> |
| `keyring` | 4.2.0 | MIT OR Apache-2.0 | OS keychain storage for the ASR API key (TASK-020) | <https://github.com/open-source-cooperative/keyring-rs> |
| `mime` | 0.3.18 | MIT OR Apache-2.0 | Multipart content types | <https://github.com/hyperium/mime> |
| `http-body-util` | 0.1.5 | MIT | HTTP body helpers used by reqwest | <https://github.com/hyperium/http-body> |
| SQLite | bundled via `libsqlite3-sys` | Public Domain | Local database engine compiled into the app | <https://www.sqlite.org/copyright.html> |
| `tokio` | 1.54.1 | MIT | Async runtime used by Tauri | <https://github.com/tokio-rs/tokio> |
| `webkit2gtk` | 3.1.0 | MIT | Rust bindings to WebKitGTK (Linux) | <https://github.com/tauri-apps/webkit2gtk-rs> |
| `gtk` | 0.19.0 | MIT | Rust bindings to GTK (Linux) | <https://github.com/gtk-rs/gtk3-rs> |
| `glib` | 0.22.11 | MIT | Rust bindings to GLib | <https://github.com/gtk-rs/glib> |

### Linux system libraries

Linux builds link against GTK 3 and WebKitGTK, which are typically distributed
by the Linux distribution:

| Component | License | Notes |
|---|---|---|
| GTK 3 | LGPL-2.1-or-later | System library; linked dynamically |
| WebKitGTK | LGPL-2.1-or-later and BSD-2-Clause | System library; linked dynamically |
| libsoup 3 | LGPL-2.1-or-later | System library; linked dynamically |

Distributors that package MeetingMemory must preserve the notices and license
terms required by those system libraries.

## Build and test tooling

The repository also uses build-time and test-only tools that are not part of
the shipped application runtime, including Vite (MIT), TypeScript
(Apache-2.0), ESLint (MIT), Vitest (MIT), `@vitejs/plugin-react` (MIT), the
Tauri CLI (`@tauri-apps/cli`, MIT OR Apache-2.0), and `tempfile` (MIT OR
Apache-2.0) for Rust database and audio tests. `tokio` (MIT) is a direct
dev-dependency for the async ASR tests and is already part of the Tauri
runtime. Their license metadata is recorded in `package-lock.json` and
`src-tauri/Cargo.lock`.

## Development-time agent skills

`.opencode/skills/` contains agent skills adapted from
[`mattpocock/skills`](https://github.com/mattpocock/skills) by Matt Pocock
(MIT). They are development tooling and are not shipped in the application
bundle. The required copyright and permission notice is reproduced in
`.opencode/skills/legal/NOTICE.md`; adaptations are limited to file paths,
repository conventions and trigger wording.

| Component | Version / source | License | How it is used | Upstream / license link |
|---|---|---|---|---|
| Matt Pocock agent skills | `main` snapshot on 2026-12-08 | MIT | Grilling, domain modeling, deep-module design and agent-documentation skills for OpenCode | <https://github.com/mattpocock/skills> |

## Bundled runtime tools

Release builds include an LGPL ffmpeg/ffprobe pair built from the pinned source
tarball. Development builds may instead use the system tools from `PATH`.
The application never ships a GPL or nonfree ffmpeg build.

| Component | Version / source | License | How it is used | Upstream / license link |
|---|---|---|---|---|
| ffmpeg / ffprobe | 7.1.1 source, `<https://ffmpeg.org/releases/ffmpeg-7.1.1.tar.xz>` (SHA-256 `733984395e0dbbe5c046abda2dc49a5544e7e0e1e2366bba849222ae9e3a03b1`) | LGPL-2.1-or-later | Probe media metadata and normalize audio to mono 16 kHz PCM WAV | <https://ffmpeg.org/legal.html> |

Configure line (also stored in `packaging/runtime-assets.json` and in the
`ffmpeg-build-info.json` release artifact):

```text
--disable-gpl --disable-nonfree --disable-doc --disable-debug
--disable-network --disable-autodetect --enable-static --disable-shared
--disable-encoders --enable-encoder=pcm_s16le --disable-muxers
--enable-muxer=wav --enable-protocol=file
```

The build adds `--prefix=/usr` and installs into the build cache with
`DESTDIR`, so the shipped binaries contain no local build path.

LGPL compliance for the bundled build:

- no GPL or nonfree components are enabled;
- the exact source tarball is available at the URL above and is attached to
  each draft release together with this configure line and the build script
  (`scripts/lib/ffmpeg.mjs`);
- each release also attaches `ffmpeg-<version>-<target>-relink.tar.gz` with
  the static libraries, headers, ffmpeg/ffprobe object files and the exact
  `config.mak`/`config.h`, so the binaries can be relinked without rebuilding
  the whole project;
- a written offer is included in `NOTICE` and in the release notes;
- relinking instructions: unpack the relink archive, modify the library
  sources if needed, rebuild the affected `lib/*.a`, then link
  `fftools/*.o` and the static libraries with the system C compiler as
  described in the archive's `README.txt`. The build is native to each target
  triple and embeds no local build path.

## Bundled Whisper engine and downloadable models

Release builds include a static `whisper-cli` 1.9.6 built from the pinned
whisper.cpp source tarball. The engine is MIT-licensed; it is built with
`BUILD_SHARED_LIBS=OFF` and `GGML_OPENMP=OFF` and contains no local build path.
The multilingual ggml model weights are **not** in the installer: the user
downloads one explicitly from Settings, with license confirmation, size and
SHA-256 verification. Model files live only in app-data `models/asr/`.

| Component | Version / source | License | How it is used | Upstream / license link |
|---|---|---|---|---|
| whisper.cpp / `whisper-cli` | 1.9.6 source, `<https://github.com/ggml-org/whisper.cpp/archive/refs/tags/v1.9.6.tar.gz>` (SHA-256 `7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445`) | MIT | Local CPU transcription; bundled as `externalBin` | <https://github.com/ggml-org/whisper.cpp/blob/master/LICENSE> |
| Whisper ggml models | `ggml-tiny-q5_1`, `ggml-base-q5_1`, `ggml-small-q5_1`, `ggml-medium-q5_0`, `ggml-large-v3-turbo-q5_0`, `ggml-large-v3-q5_0` from `ggerganov/whisper.cpp` | MIT | Optional multilingual ASR weights; downloaded only by explicit user action | <https://github.com/openai/whisper/blob/main/LICENSE> |

Exact URLs, sizes, SHA-256 digests and the build flags are in
`packaging/runtime-assets.json`. The models are not redistributed by
MeetingMemory; the app downloads the pinned upstream files and verifies them.

## Bundled ONNX Runtime and models

The installer contains ONNX Runtime and the two base models. CAM++ and
ERes2NetV2 are **not** in the installer: they can be downloaded only after an
explicit user action, with license confirmation and SHA-256 verification.

| Component | Version / source | License | How it is used | Upstream / license link |
|---|---|---|---|---|
| ONNX Runtime | 1.23.2 shared library (official Microsoft PyPI wheel, pinned in `packaging/runtime-assets.json`) | MIT | Local inference for segmentation and embeddings; loaded dynamically with `ORT_DYLIB_PATH` | <https://github.com/microsoft/onnxruntime/blob/main/LICENSE> |
| pyannote/segmentation-3.0 | ONNX weights from `sherpa-onnx` release `speaker-segmentation-models` | MIT | Voice-activity / speaker segmentation | <https://huggingface.co/pyannote/segmentation-3.0> |
| WeSpeaker ResNet34-LM (VoxCeleb) | ONNX weights from `sherpa-onnx` release `speaker-recongition-models` | CC-BY-4.0 | Default 256-dimensional speaker embeddings | <https://huggingface.co/pyannote/wespeaker-voxceleb-resnet34-LM> |
| WeSpeaker code | upstream project | Apache-2.0 | Training/export tooling for the embedding model | <https://github.com/wenet-e2e/wespeaker> |
| CAM++ (`speech_campplus_sv_en_voxceleb_16k`) | optional download from the pinned `sherpa-onnx` release | Apache-2.0 | Optional alternative speaker embeddings | <https://www.modelscope.cn/models/iic/speech_campplus_sv_en_voxceleb_16k> |
| ERes2NetV2 (`speech_eres2netv2_sv_zh-cn_16k-common`) | optional download from the pinned `sherpa-onnx` release | Apache-2.0 | Optional alternative speaker embeddings | <https://www.modelscope.cn/models/iic/speech_eres2netv2_sv_zh-cn_16k-common> |
| sherpa-onnx | 2.0.3 (spike only) | Apache-2.0 | Reference CLI during the TASK-001 spike; not shipped | <https://github.com/k2-fsa/sherpa-onnx> |
| pyannote.audio | 4.0.7 (spike/baseline only) | MIT | Reference baseline during the TASK-001 spike; not shipped | <https://github.com/pyannote/pyannote-audio> |

Exact sizes and SHA-256 digests live in `packaging/runtime-assets.json`. The
manifest is the source of truth; this table documents the component and its
license.

### WeSpeaker / VoxCeleb attribution

The WeSpeaker ResNet34-LM weights follow the license of the VoxCeleb dataset:
Creative Commons Attribution 4.0 International (CC BY 4.0),
<https://creativecommons.org/licenses/by/4.0/>.

- Authors of the dataset: Arsha Nagrani, Joon Son Chung, and Andrew Zisserman.
- Dataset: VoxCeleb and VoxCeleb2,
  <https://www.robots.ox.ac.uk/~vgg/data/voxceleb/>.
- Papers: "VoxCeleb: a large-scale speaker identification dataset"
  (Interspeech 2017) and "VoxCeleb2: Deep Speaker Recognition"
  (Interspeech 2018).
- Changes: the model is distributed in ONNX form for local inference. This is
  a format change only; no retraining is performed. The dataset itself is not
  redistributed.
- No endorsement by the model authors, WeSpeaker, or the VoxCeleb authors is
  implied.

## Licensing rules for this project

- MeetingMemory itself is licensed under **AGPL-3.0-only**; see `LICENSE`.
- Third-party components must remain compatible with AGPL-3.0-only.
- ffmpeg must be built or obtained as an **LGPL build without GPL-only
  components**.
- New dependencies and model weights require an update to this file and, where
  attribution is required, to `NOTICE`.
- Every bundled or downloadable runtime component must keep its version,
  source URL, checksum and license in sync with
  `packaging/runtime-assets.json`.
