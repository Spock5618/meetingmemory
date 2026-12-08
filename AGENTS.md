# AGENTS.md — MeetingMemory

Single entry point for a new chat: always-on rules and pointers. Project map —
`docs/project-map.md`, task status and queue — `tasks/ROADMAP-STATE.md`, domain
language — `GLOSSARY.md`.

## Language

- Reply to the user and write repository documents in Russian; `docs/`,
  `tasks/`, `GLOSSARY.md` and `PROJECT.md` stay Russian.
- Canonical domain terms are the Russian ones from `GLOSSARY.md`; use them in
  tasks, plans, tests and UI strings, and check the `_Avoid_` synonyms.
- This file is English on purpose: it loads into every chat, and English costs
  roughly half the tokens of the same Russian text.

## Navigation

- **Project map** — `docs/project-map.md`: structure, stack, modules, pipeline,
  database schema, pitfalls; before the first task in a new chat.
- **Status and queue** — `tasks/ROADMAP-STATE.md`: what is closed, what is next,
  branches, commits, manual checks; the only source of task status.
- **Task** — `tasks/`: its own file, DoD and «Проверка» section; template —
  `tasks/TEMPLATE.md`, UX log — `tasks/UX-000-feedback-log.md`.
- **Product plan** — `PROJECT.md`: architecture, data, roadmap; before a task
  and when designing.
- **Decisions** — `docs/adr/README.md`: index and map of which ADR to read for
  which topic.
- **Language** — `GLOSSARY.md` and `docs/agents/domain.md`: canonical terms,
  `_Avoid_` synonyms, rules for the glossary and ADRs.
- **Commands and IPC** — `docs/commands.md`: Tauri commands, DTOs, error codes;
  npm scripts — `package.json`, Rust checks — `src-tauri/AGENTS.md`.
- **Code rules** — `src/AGENTS.md` (frontend) and `src-tauri/AGENTS.md` (Rust):
  before editing that part.
- **Contribution** — `CONTRIBUTING.md`: style, tests, DCO; before committing.

## What this is

Desktop app: import a call recording → structured transcript with stable speaker
identities.

## Core principle

The value is not the transcription but cross-recording speaker identity: the
same person gets one `spk_XXXX` in every recording. So diarization and
embeddings are local and ours; ASR is a replaceable black box (local Whisper by
default, an OpenAI-compatible API as the alternative); analysis (summaries,
decisions) is not in the MVP — the data goes to the user's agents.

## Rules

- **One task, one file** in `tasks/`; stay inside the task and skip unrelated
  refactors.
- **Read the task before the code**: its DoD and «Проверка» section. No file or
  no «Prompt для нового чата» — stop and ask to add one.
- **Local, no cloud**: the product core has no cloud dependencies; ASR is any
  local or OpenAI-compatible endpoint, do not pick a provider for the user.
- **Spike code** — only in `spike/`, never into product code.
- **`meeting-worker`** — read-only reference, do not touch it at all.
- **License AGPL-3.0**, contributions under DCO (`CONTRIBUTING.md`).
- **Before committing** — run `npm run ci` in full: the `frontend` CI job
  repeats its steps without `version:check`.

## No paid features

A permanent constraint, not a "not yet":

- no subscriptions, tiers, paid versions, license keys, accounts, billing,
  payment gateways or minute metering in the app;
- every feature is free, with no paid gates;
- "subscription" in discussions means only the user's own subscription to
  Codex/Claude/another agent. The app does not sell, verify or proxy it;
- the user may plug in their own API key or local model — that is their direct
  relationship with the provider; the app has no payments.

## UX iteration mode

Active while the user is testing the live app.

- The user does not write task specs: they describe in chat what is wrong or
  broken. The agent keeps `tasks/UX-000-feedback-log.md`, assigns the ID,
  priority and status, and records the commit.
- Small fixes happen in the current chat. A large topic becomes
  `tasks/UX-0NN-краткое-имя.md` and may span several chats; when the chat fills
  up, the agent leaves a `Handoff` section with a ready prompt in the task.
- Local check — `npm run dev:local`: Vite HMR for the frontend and incremental
  Rust rebuilds. Release bundles are built only at checkpoints, not per fix.
- One batch of fixes — branch `ux/<area>`, `npm run ci`, DCO commit. `main`
  stays working; UX batches do not mix with release smoke.

## Roadmap orchestration

Launch — `/roadmap`: the `roadmap-orchestrator` primary agent drives tasks one
by one, delegates implementation to `task-implementer`, reviews the diff through
`task-reviewer`, runs CI itself and commits. A task closes only after the user's
manual check; statuses — `tasks/ROADMAP-STATE.md`. Agents live in
`.opencode/agents/`.

## Agent skills

Skills — `.opencode/skills/`; origin and license —
`.opencode/skills/legal/NOTICE.md`. Entry points:

- `/grill` — interview about a plan or decision, no documents.
- `/grill-with-docs` — an interview that writes `GLOSSARY.md` and ADRs as it
  goes.
- `/handoff` — a compact handoff for the next chat.
- `/architecture-review` — deep-module architecture survey with ranked
  candidates, before any code change.
- «не понял», «wait what» — the `wait-what` skill re-explains through the
  glossary.

`grilling` is the interview engine; `domain-modeling` and `writing-for-agents`
kick in when editing the glossary, ADRs, `AGENTS.md` or skills.

## Security and leaks

Never committed to git:

- keys, tokens, passwords, SSH/TLS keys, certificates, keychain dumps, `.env`
  and any `credentials.*`;
- real audio/video, call recordings, clips and transcripts;
- names, emails, phones and other speaker PII;
- embeddings, voice profiles, SQLite databases, logs with data;
- absolute paths with the user name and local IDE configs.

Rules:

- examples and fixtures are synthetic only: `Person A/B/C`, invented meetings,
  no real names or voices;
- secrets live only in the OS keychain or a local `.env`; `.env` is ignored;
- `git add -f` for ignored data is forbidden;
- before committing check `git status --short` and `git diff --cached --stat`;
- before pushing check that `git ls-files` has no `data/`, audio, models,
  databases, `.env` or keys;
- a leak is not fixed by deleting the file: revoke the key and remove the data
  from history; for a public repository this is critical.

Minimal check before publishing:

```bash
git grep --cached -nE '(ghp_|github_pat_|sk-|AKIA|BEGIN .*PRIVATE KEY|TAURI_SIGNING_PRIVATE_KEY)'
git ls-files | grep -E '\.(wav|mp3|m4a|flac|ogg|mp4|mov|webm|onnx|sqlite|sqlite3|db|pem|key|p12|pfx|jks)$'
```
