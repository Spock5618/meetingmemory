# TASK-027 — IMPL: один `Transcriber` для Распознавания речи

Status: REVIEW
Type: IMPL (рефакторинг interface без изменения поведения, схемы и экспорта)
Оценка: 2–3 дня
Зависимости: TASK-026 (отчёт `docs/architecture-review-2026-12-08.md`),
ADR 0004, 0011, 0013
Приоритет: P2 (первый батч после обзора архитектуры)

## Проблема / Цель

У **Распознавания речи** уже два реальных adapter'а: локальный
`meetingmemory-whisper` и OpenAI-совместимый HTTP-endpoint. Но choice между
ними протёк в **Пайплайн** (`queue/pipeline.rs`), `runtime.rs` и
`settings/asr.rs`: `LocalPipeline` хранит два `Option`, ветвится по ним и
сам делает `block_on`; `RuntimeState` держит два ASR-поля; `LocalPipeline`
импортирует конкретные `AsrClient`/`LocalAsrClient`.

Цель — один **seam** `Transcriber` внутри `asr/`: `LocalPipeline` и `Runtime`
знают только trait, а различие процесс/HTTP спрятано в двух adapter'ах.
Поведение, коды ошибок, формат `Transcription`, схема БД и экспорт не
меняются.

## Объём работ

- `src-tauri/src/asr/transcriber.rs` — новый модуль:
  - `trait Transcriber: Send + Sync` с `transcribe(audio, language)`,
    `cancel()` (no-op по умолчанию) и `is_local()`;
  - `TranscribeError` с вариантами `Remote(AsrError)` и
    `Local(LocalAsrError)`, чтобы сохранить стабильные коды `asr_*`;
  - adapter'ы `LocalWhisperTranscriber` и `RemoteAsrTranscriber`;
  - `from_clients(remote, local) -> Option<Arc<dyn Transcriber>>` с
    приоритетом локального adapter'а, как сейчас.
- `src-tauri/src/asr/mod.rs` — экспортировать trait, ошибку и adapter'ы.
- `src-tauri/src/queue/pipeline.rs` — `LocalPipeline` принимает
  `Option<&dyn Transcriber>`; убрать ветвление и `block_on`.
- `src-tauri/src/queue/error.rs` — `From<TranscribeError> for PipelineError`
  с сохранением вариантов `Asr`/`LocalAsr` и `stable_code`.
- `src-tauri/src/runtime.rs` — одно поле `asr: Option<Arc<dyn Transcriber>>`
  в `RuntimeState`/`RuntimeSnapshot`; `replace_asr_state` принимает готовый
  adapter; `cancel_local_asr` → `cancel_asr`; удалить неиспользуемые
  `replace_local_asr`/`replace_asr_bundle`.
- `src-tauri/src/worker/mod.rs` — передать `snapshot.asr.as_deref()` в
  `LocalPipeline`.
- `src-tauri/src/commands/service.rs` — собирать adapter через
  `asr::from_clients`; `local_asr_configured` считать через `is_local()`.
- `src-tauri/src/commands/mod.rs` — `cancel_asr()`.
- Тесты: обновить `runtime.rs`, `commands/tests.rs`; добавить поведенческий
  тест `LocalPipeline` с fake `Transcriber`; сохранить тест стабильного кода
  локальной ошибки.

## Вне объёма

- `AsrProbe` и metadata-only discovery — не трогаем.
- Скачивание/удаление моделей, `TASK-022d`, новые провайдеры.
- Изменение `PipelineExecutor` как внешнего seam'а очереди.
- Схема БД, миграции, `docs/schemas/`, формат экспорта, UI и i18n.
- Пороги, `leading_silence_ms`, таймауты и отмена — поведение сохраняется.

## Зафиксированные решения

- Термины — из `GLOSSARY.md` и `codebase-design`: **module**, **interface**,
  **seam**, **adapter**, **leverage**, **locality**.
- `PipelineExecutor` остаётся внешним seam'ом **Обработки**; `Transcriber`
  живёт внутри `LocalPipeline` и не выставляется через очередь.
- Два adapter'а уже существуют, поэтому новый seam оправдан; третьего слоя
  абстракции не добавляем.
- `TranscribeError` сохраняет разделение remote/local, чтобы
  `jobs.error` и UI по-прежнему получали `asr_model_missing`,
  `asr_engine_missing`, `asr_model_corrupt`.
- `asr_provider`/`asr_model` в `Transcription` не меняются.

## Definition of Done

- [x] `Transcriber` и два adapter'а добавлены; `LocalPipeline` не импортирует
  `AsrClient`, `LocalAsrClient`, `block_on`.
- [x] `RuntimeState` и `RuntimeSnapshot` содержат одно ASR-поле; команды и
  worker используют trait.
- [x] `PipelineError::stable_code` для локальных ошибок не изменился.
- [x] Добавлен поведенческий тест: `LocalPipeline` с fake `Transcriber`
  возвращает `Transcription`; существующие тесты очереди не переписаны ради
  нового слоя.
- [x] `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo check --all-targets`, `cargo test --all-targets` зелёные.
- [x] `npm run ci` зелёный.
- [x] Схема БД, `docs/schemas/` и формат экспорта не изменены.
- [ ] Ручная проверка локального Whisper (по желанию): `dev:local`
  распознаёт запись; smoke `real_engine_smoke` — ждёт ручной проверки.
- [ ] DCO-коммит (`git commit -s`), ветка `task/027`.

## Проверка

```bash
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path src-tauri/Cargo.toml --all-targets
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
npm run ci
```

Ручная проверка: `npm run dev:local`, импортировать синтетический/локальный
файл, убедиться, что локальный Whisper и удалённый ASR по-прежнему
запускаются, а ошибки моделей показываются теми же кодами.

## Риски

- `block_on` переезжает в `RemoteAsrTranscriber`; при вызове из async-контекста
  нужен scoped thread, иначе возможен вложенный runtime.
- `Runtime` держит `RwLock`; замена adapter'а должна остаться атомарной.
- Локальные ошибки легко потерять при унификации; тест
  `PipelineError::stable_code` обязателен.
- Откат — revert коммита; схема и данные не меняются.

## Prompt для нового чата

```text
Прочитай AGENTS.md, docs/project-map.md, GLOSSARY.md,
tasks/TASK-027-asr-transcriber-seam.md, docs/architecture-review-2026-12-08.md,
ADR 0004/0011/0013 и модули src-tauri/src/asr, queue/pipeline.rs,
runtime.rs, commands/service.rs. Добавь один seam Transcriber с адаптерами
LocalWhisperTranscriber и RemoteAsrTranscriber, переведи LocalPipeline и
Runtime на него, сохрани поведение, коды ошибок, схему и экспорт. Добавь
поведенческий тест с fake Transcriber. meeting-worker не трогать, без
платных функций, фикстуры только синтетические. Проверки: cargo
fmt/clippy/check/test и npm run ci.
```

## Handoff

Заполняется при передаче:

- что уже изменено и где;
- какие проверки зелёные;
- что осталось и какой следующий шаг.
