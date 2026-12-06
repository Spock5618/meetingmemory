# Security Policy

MeetingMemory is an early-stage, local-first desktop application. It handles
sensitive material by design: meeting audio, transcripts, speaker names, and
voice embeddings may all be present on a user's device.

## Supported versions

There is no stable release yet. Security fixes are applied to the `main`
branch on a best-effort basis.

| Version | Supported |
|---|---|
| `main` branch | Yes, best effort |
| Pre-release tags / snapshots | No |
| Published releases | None yet |

Once a release exists, this table will be updated with the supported release
lines. Until then, please reproduce issues against the latest `main`.

## Reporting a vulnerability

**Do not open a public GitHub issue for a suspected vulnerability.**

Use GitHub's private vulnerability reporting for this repository:

<https://github.com/Spock5618/meetingmemory/security/advisories/new>

If private reporting is unavailable, contact the maintainer through their
GitHub profile:

<https://github.com/Spock5618>

Please do not send security reports to a personal email address; none is
published for this project.

### What to include

- The affected version, tag, or commit SHA (for example `main` at `85153c0`).
- Operating system and architecture (Windows, macOS, Linux; x64/arm64).
- A clear description of the issue and its security impact.
- Reproduction steps or a minimal proof of concept.
- Expected and actual behavior.
- Sanitized logs or screenshots. Remove user names, paths, meeting titles,
  speaker names, tokens, and any real audio/transcript content.

If you need to share a proof-of-concept file, use a synthetic fixture
(`Person A`, `Person B`, a made-up meeting) and attach it through the private
advisory rather than a public issue.

## What counts as sensitive

Please treat the following as sensitive and never include them in a public
issue, pull request, or test fixture:

- **Meeting media:** recordings, audio/video excerpts, or links to them.
- **Transcripts and people:** real transcripts, speaker names, aliases, email
  addresses, phone numbers, or other personally identifiable information.
- **Voice data:** speaker embeddings, voice profiles, biometric templates, or
  model artifacts derived from real voices.
- **Credentials:** API keys, tokens, passwords, SSH/TLS private keys,
  certificates, keychain dumps, and `.env` files.
- **Local databases:** SQLite files, journals, backups, and logs containing
  meeting or speaker data.
- **Local environment:** absolute paths that reveal a user name, IDE
  configuration, or machine-specific details.
- **Supply chain:** unexpected dependency updates, build-script execution,
  model download URLs/checksums, and release/update artifacts.

## Release integrity and update signing

- Update bundles are signed with a minisign key. The application embeds only
  the public key and refuses an update whose signature does not match; an
  unsigned or tampered artifact is not installed.
- The private signing key and its password exist only in GitHub Actions
  secrets (`TAURI_SIGNING_PRIVATE_KEY`,
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`). They are never committed, written to
  `.env`, printed in logs or attached to release artifacts. The public key in
  `src-tauri/tauri.conf.json` is not sensitive.
- Releases are built by the tag-only workflow in
  `.github/workflows/release.yml`, published first as a draft, and checked for
  `.sig` files and a complete `latest.json` before a maintainer publishes them.
  The workflow does not run for fork pull requests and uses `contents: write`
  only in the publish job.
- There is no automatic downgrade. A broken release is replaced by a new patch
  version.
- Optional Windows Authenticode and macOS Developer ID/notarization
  certificates are separate from the updater signature. Their absence is not a
  vulnerability; unsigned builds may show SmartScreen or Gatekeeper warnings.
- If you suspect the signing key, a release asset or `latest.json` has been
  compromised, report it through the private advisory link above and include
  the affected tag and artifact name. Do not open a public issue with key
  material or a working exploit.

## Runtime asset integrity

- ONNX Runtime, ffmpeg/ffprobe and every model are pinned in
  `packaging/runtime-assets.json` by HTTPS URL, size and SHA-256. Binaries and
  models are never committed to git; `git ls-files` is checked for installer,
  library and model extensions.
- `npm run assets:verify` validates the manifest, rejects insecure URLs,
  duplicate ids, traversal paths, missing licenses and mismatched staged
  files. `assets:fetch` verifies the archive and the extracted file before an
  atomic rename; a mismatch leaves no partial output.
- Optional model downloads are performed by a Rust command, not by the
  WebView. Only a catalog id crosses the IPC boundary. The URL, expected
  checksum, absolute paths, upstream response body and raw errors stay in
  Rust. Redirects, time and size are bounded, the file is written to `.part`,
  hashed incrementally, fsynced and renamed without overwriting an existing
  model.
- A model file that fails SHA-256 is deleted. Symlinks, directories and paths
  outside the app-data `models/` directory are rejected. There is no automatic
  model download and no model telemetry.
- Releases are checked with `scripts/check-release.mjs`: all five platforms
  must have non-empty updater URLs/signatures and every referenced asset must
  be present. winget and Homebrew metadata is generated from the downloaded
  installers, not typed by hand.
- `WINGET_TOKEN` and `HOMEBREW_TAP_TOKEN` are optional GitHub secrets. They
  are never printed, committed or attached to artifacts. Without them the
  manifests are published as a build artifact for a manual update.
- ffmpeg is built without GPL/nonfree components. Source, configure line and
  relink information are documented in `THIRD_PARTY_LICENSES.md`; the
  `ffmpeg-build-info.json` artifact contains no local paths.

See [docs/releasing.md](docs/releasing.md) and
[docs/packaging.md](docs/packaging.md) for the operational procedure.

## Disclosure process

- Reports are handled on a best-effort basis. There is no SLA and no bug
  bounty.
- We will try to acknowledge a report, investigate it, and coordinate a fix
  and disclosure timeline with the reporter.
- Please give us reasonable time to fix the issue before publishing details.
- Credit can be given in the advisory or release notes if the reporter wants
  it; we will not publish personal contact details without permission.

## Scope notes

- The project has no cloud backend, account system, or telemetry in the core.
  A report about a third-party ASR endpoint or operating-system component
  should go to that provider unless MeetingMemory's integration is at fault.
- The current build is a scaffold and does not yet process real meetings. The
  policy still applies to any future code, documentation, fixtures, and
  packaging in this repository.
- Dependency and model license/supply-chain review is tracked separately from
  vulnerability handling; see [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
