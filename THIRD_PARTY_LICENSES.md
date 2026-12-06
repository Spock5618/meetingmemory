# Third-party licenses

This file is a manually maintained starting inventory of third-party
components used by MeetingMemory. It covers the current application scaffold
and the models and audio components planned for the local transcription
pipeline.

> **Status note.** This is not a complete legal audit of transitive
> dependencies. Components marked **not bundled yet** or **planned** are not
> part of the application build today. Automated license auditing
> (`cargo deny`, npm license checks, model checksum verification) is planned
> as a separate task. The resolved dependency graphs are in
> `package-lock.json`, `src-tauri/Cargo.lock`, and `THIRD_PARTY_LICENSES.md`
> should be updated whenever dependencies change.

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

## External runtime tools (not redistributed)

MeetingMemory invokes these tools from the user's `PATH`; they are not bundled
or redistributed by this repository. Distributors that ship ffmpeg with the
application must provide an LGPL build and the corresponding notices and
source offer.

| Component | Version / source | License | How it is used | Upstream / license link |
|---|---|---|---|---|
| ffmpeg / ffprobe | system installation; LGPL build only | LGPL-2.1-or-later | Probe media metadata and normalise audio to mono 16 kHz PCM WAV | <https://ffmpeg.org/legal.html>, source: <https://ffmpeg.org/download.html> |

## Diarization models and ONNX Runtime (not bundled yet)

**None of the components in this section are redistributed by this
repository.** They document the local pipeline from
`docs/adr/0001-speaker-stack.md`; TASK-010 uses the first two models and ONNX
Runtime when the user points the application at local files. TASK-020 added the
fixed settings catalog (WeSpeaker, CAM++, ERes2NetV2), installation checks and
explicit migration, but still does not download or bundle anything. Bundling,
model checksums and license display before download are TASK-022.

| Component | Version / source | License | Planned use | Upstream / license link |
|---|---|---|---|---|
| pyannote/segmentation-3.0 | model weights; Hugging Face | MIT | Voice-activity / speaker segmentation | <https://huggingface.co/pyannote/segmentation-3.0> |
| WeSpeaker ResNet34-LM (VoxCeleb) | model weights; Hugging Face model card | CC BY 4.0 | Default 256-dimensional speaker embeddings | <https://huggingface.co/pyannote/wespeaker-voxceleb-resnet34-LM> |
| WeSpeaker code | upstream project | Apache-2.0 | Training/export tooling for the embedding model | <https://github.com/wenet-e2e/wespeaker> |
| CAM++ (`speech_campplus_sv_en_voxceleb_16k`) | ModelScope | Apache-2.0 | Optional alternative speaker embeddings | <https://www.modelscope.cn/models/iic/speech_campplus_sv_en_voxceleb_16k> |
| ERes2NetV2 (`speech_eres2netv2_sv_zh-cn_16k-common`) | ModelScope | Apache-2.0 | Optional alternative speaker embeddings | <https://www.modelscope.cn/models/iic/speech_eres2netv2_sv_zh-cn_16k-common> |
| sherpa-onnx | 2.0.3 (spike only) | Apache-2.0 | Reference CLI during the TASK-001 spike; not shipped | <https://github.com/k2-fsa/sherpa-onnx> |
| ONNX Runtime | supplied locally; loaded dynamically | MIT | Local inference for segmentation and embeddings | <https://github.com/microsoft/onnxruntime> |
| pyannote.audio | 4.0.7 (spike/baseline only) | MIT | Reference baseline during the TASK-001 spike; not shipped | <https://github.com/pyannote/pyannote-audio> |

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
- Changes: MeetingMemory plans to convert the model to ONNX for local
  inference. The dataset itself is not redistributed.
- No endorsement by the model authors, WeSpeaker, or the VoxCeleb authors is
  implied.

## Licensing rules for this project

- MeetingMemory itself is licensed under **AGPL-3.0-only**; see `LICENSE`.
- Third-party components must remain compatible with AGPL-3.0-only.
- ffmpeg must be built or obtained as an **LGPL build without GPL-only
  components**.
- New dependencies and model weights require an update to this file and, where
  attribution is required, to `NOTICE`.
- When a planned component becomes part of the product, replace its
  "not bundled yet" status with the exact version, source, and checksum used
  in the build.
