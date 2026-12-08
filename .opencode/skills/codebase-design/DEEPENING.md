# Deepening

How to deepen a cluster of shallow modules safely, given its dependencies. Assumes the vocabulary in [SKILL.md](SKILL.md): **module**, **interface**, **seam**, **adapter**.

## Dependency categories

When assessing a candidate for deepening, classify its dependencies. The category determines how the deepened module is tested across its seam.

### 1. In-process

Pure computation, in-memory state, no I/O. Always deepenable: merge the modules and test through the new interface directly. No adapter needed.

MeetingMemory examples: `diarize::gate` (speech gate and merge rules), `identity::matching` (score and decision), `align::assign` (word-to-turn assignment), `queue::time` (backoff).

### 2. Local-substitutable

Dependencies that have local test stand-ins. Deepenable if the stand-in exists. The deepened module is tested with the stand-in running in the test suite. The seam is internal; no port at the module's external interface.

MeetingMemory examples: `Database::open_in_memory()` for SQLite; `tempfile` directories for `export`, `retention` and `audio` tests; a fake `WhisperRunner` for the local ASR process; a fake `Transcriber` once the ASR client is a single interface.

### 3. Remote but owned (Ports & Adapters)

Your own services across a network boundary (microservices, internal APIs). MeetingMemory has no owned remote services: the app is local and SQLite is in-process. Do not invent a port just because a module sits near the network.

### 4. True external (Mock)

Third-party services you don't control. The deepened module takes the external dependency as an injected port; tests provide a mock adapter.

MeetingMemory example: the OpenAI-compatible ASR endpoint in `asr::client`. The process boundary (`meetingmemory-whisper`) is local-substitutable, but the HTTP endpoint is external: inject a `Transcriber` adapter and let tests use a fake. The Tauri `invoke` bridge is also external to the frontend module: `src/features/*/api.ts` is its adapter, and Vitest mocks `@tauri-apps/api/core`.

## Seam discipline

- **One adapter means a hypothetical seam. Two adapters means a real one.** Don't introduce a port unless at least two adapters are justified (typically production + test). A single-adapter seam is just indirection.
- **Internal seams vs external seams.** A deep module can have internal seams (private to its implementation, used by its own tests) as well as the external seam at its interface. Don't expose internal seams through the interface just because tests use them.

MeetingMemory examples:

- `PipelineExecutor` is a real seam: `LocalPipeline` in production, a synthetic executor in `queue/tests.rs`.
- `SecretStore` is a real seam: OS keychain in production, in-memory store in `settings/tests.rs`.
- A new `Transcriber` is justified only because local Whisper and the HTTP API are already two adapters. Do not add a third abstraction on top of `PipelineExecutor` without a caller that varies.
- `WhisperRunner` and `Database::with_conn` are internal seams: keep them out of the public interface where possible.

## Testing strategy: replace, don't layer

- Old unit tests on shallow modules become waste once tests at the deepened module's interface exist; delete them.
- Write new tests at the deepened module's interface. The **interface is the test surface**.
- Tests assert on observable outcomes through the interface, not internal state.
- Tests should survive internal refactors, since they describe behaviour, not implementation. If a test has to change when the implementation changes, it's testing past the interface.

In this repository the interface test usually means: an in-memory SQLite database, a synthetic `Transcription`/`Diarization`, a tempdir, or a mocked `invoke`. Keep fixtures synthetic (`Person A/B/C`, invented meetings); never use real audio, names, embeddings or databases.
