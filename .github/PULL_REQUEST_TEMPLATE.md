## What changed

<!-- A short summary of the change and the user/developer problem it solves. -->

## Related task

<!-- Link the task in tasks/ or the issue, e.g. "Implements TASK-006". -->

## How it was tested

<!-- Commands run, test cases added, manual checks, screenshots (synthetic only). -->

## Checklist

- [ ] One coherent change; unrelated refactors are not mixed in.
- [ ] `npm run lint` passes.
- [ ] `npm run typecheck` passes.
- [ ] `npm run test` passes.
- [ ] `npm run i18n:check` passes; RU/EN keys are in sync.
- [ ] `npm run build` or `npm run ci` passes.
- [ ] Rust changes pass `cargo fmt --check`, `cargo clippy -- -D warnings`, and `cargo check`.
- [ ] Commits are signed off for the DCO (`git commit -s`).
- [ ] No real audio/video, transcripts, speaker names, PII, keys, databases, voice embeddings, or absolute user paths are included.
- [ ] No cloud dependency was added to the core; local-first behavior is preserved.
- [ ] `CHANGELOG.md`, documentation, and relative links are updated when needed.
- [ ] New dependencies/models are added to `THIRD_PARTY_LICENSES.md` and, when attribution is required, `NOTICE`.
