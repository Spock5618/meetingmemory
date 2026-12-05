# TASK-013 — IMPL: очередь задач, прогресс, ретраи

Status: DONE
Type: IMPL (persistent-очередь и пайплайн; без UI, Tauri-команд и фонового
цикла)
Оценка: 2–3 дня
Зависимости: TASK-007 (`jobs`, `meetings.status`), TASK-008 (`audio`),
TASK-009 (`AsrClient`/`Transcription`), TASK-010 (`Diarizer`/`Diarization`),
TASK-011 (`register_diarization`), TASK-012 (`align_transcription`,
`persist_alignment`)
Приоритет: следующий после TASK-012

## Цель

Добавить Rust-модуль `queue`, который:

- ведёт persistent-очередь обработки встречи в SQLite: один активный
  `pipeline` job на встречу;
- проводит job через стадии `preparing → transcribing → diarizing → matching
  → aligning → done` и сохраняет coarse-grained прогресс;
- ретраит упавшие прогоны с экспоненциальной задержкой и ограничением попыток;
- поддерживает cooperative-отмену между стадиями;
- восстанавливает `running` job'ы после падения/перезапуска;
- синхронизирует `jobs.status` и `meetings.status` в одной транзакции;
- связывает существующие модули в один пайплайн, не добавляя Tauri-команд,
  UI и постоянного фонового цикла;
- остаётся тестируемым без ASR-endpoint, ONNX Runtime, моделей и реальных
  записей.

## Текущее состояние

- TASK-007 создал таблицу `jobs` (`type`, `meeting_id`, `status`, `progress`,
  `error`, `attempts`, `next_retry_at`, `created_at`, `updated_at`),
  `JobsRepo` и статусы `pending`/`running`/`done`/`failed`/`cancelled`.
  Цикл очереди был оставлен TASK-013.
- TASK-008–TASK-012 реализовали импорт, ASR, локальную диаризацию, матчинг и
  выравнивание, но не связывали их: `register_diarization` отклоняет повторную
  регистрацию, `persist_alignment` идемпотентен.
- `meetings.status` ограничен `imported`/`processing`/`ready`/`failed`.
- `src-tauri/src/lib.rs` объявляет `align`, `asr`, `audio`, `db`, `diarize`,
  `identity`; модуля `queue` нет.
- Tauri setup открывает БД и создаёт `Option<AsrClient>`/`Option<Diarizer>` по
  env; Tauri-команд и UI для пайплайна нет.
- Реальных аудио, транскриптов, имён, PII и абсолютных путей в git нет.

Перед началом прочитать:

- `AGENTS.md` — правила, команды, безопасность;
- `PROJECT.md` §4–§6, §9 — слои, пайплайн, схемы, roadmap;
- `docs/speaker-identity.md` §2.1–§2.2, §9 — `jobs`, идемпотентность,
  выравнивание;
- `docs/adr/0002-identity-in-rust.md`,
  `docs/adr/0003-word-alignment-in-rust.md`;
- `tasks/TASK-007-sqlite-schema.md`, `tasks/TASK-009-asr-adapter.md`,
  `tasks/TASK-010-diarization.md`,
  `tasks/TASK-011-embeddings-registry-matching.md`,
  `tasks/TASK-012-word-alignment.md`;
- `src-tauri/src/db/jobs.rs`, `src-tauri/src/db/meetings.rs`,
  `src-tauri/src/asr/`, `src-tauri/src/diarize/`,
  `src-tauri/src/identity/`, `src-tauri/src/align/`.

## Зафиксированные решения

- **Реализация — Rust `src-tauri/src/queue/`.** Очередь пишет в SQLite,
  использует Rust-типы стадий и нужна фоновому пайплайну; причины и
  альтернативы — `docs/adr/0004-queue-in-rust.md`. `src/core/jobs/` не
  создаётся.
- **Один активный job на встречу.** Активными считаются `pending`, `running` и
  `failed` с непустым `next_retry_at`. Повторный `enqueue` возвращает
  `JobAlreadyActive`.
- **`enqueue` принимает `imported` и `failed`.** `ready` и `processing` без
  активного job отклоняются `MeetingNotEnqueueable`; восстановление после
  падения — отдельный `recover_interrupted`, а не догадка в `enqueue`.
- **`attempts` считает начатые прогоны.** `claim_next` атомарно переводит job
  в `running`, увеличивает `attempts`, сбрасывает `progress` в 0 и ставит
  встрече `processing`. Максимум по умолчанию — 3 попытки.
- **Backoff.** После неудачи при `attempts < max_attempts` job получает
  `failed` и `next_retry_at = now + 30s * 2^(attempts-1)` с потолком 30 минут.
  После исчерпания — `failed` без `next_retry_at`, встреча `failed`. Ошибка
  обрезается до 500 символов и очищается от control-символов.
- **Прогресс — по стадиям.**
  `preparing 0.00`, `transcribing 0.05`, `diarizing 0.45`,
  `matching 0.80`, `aligning 0.90`, `complete 1.00`. Прогресс не может
  уменьшаться в рамках одного прогона; при ретрае он сбрасывается вместе с
  новым claim.
- **Отмена cooperative.** `cancel` переводит `pending`, `running` или ждущий
  ретрая job в `cancelled`, очищает `next_retry_at` и возвращает встречу из
  `processing` в `imported`. `stage` перед каждой стадией проверяет статус и
  возвращает `JobCancelled`; текущий ASR-запрос или ONNX-проход не
  прерывается. `done`/`cancelled` отменить нельзя.
- **Восстановление.** `recover_interrupted` находит `running` job'ы при старте
  приложения. Если попытки остались — `failed` с `next_retry_at = now`; если
  нет — терминальный `failed`. Встреча переводится в `processing` или
  `failed` соответственно. Tauri setup вызывает только восстановление; воркер
  запускается позже (TASK-015).
- **Пайплайн.** `transcribing` вызывает `AsrClient::transcribe`,
  `diarizing` — `Diarizer::diarize`; после ASR в `meetings` сохраняются
  `asr_provider`, `asr_model` и язык (если провайдер его вернул). `matching`
  вызывает `register_diarization`, `aligning` — `align_transcription` и
  `persist_alignment`.
- **Идемпотентность ретрая.** Если у встречи уже есть кластеры, матчинг
  пропускается, а для выравнивания берутся turn'ы из `meeting_speakers`.
  `persist_alignment` заменяет `segments` одной транзакцией. Падение между
  регистрацией и выравниванием не создаёт дублей `spk_`/`vp_`/`ms_`.
- **Тестируемость.** `PipelineExecutor` скрывает ASR и диаризацию; тесты
  подставляют синтетические `Transcription`/`Diarization`.
  `LocalPipeline` — реальная реализация поверх настроенных клиентов.
- **`Debug` и ошибки без данных.** Ошибки очереди содержат job/meeting ID и
  статусы, но не текст, слова, пути, эмбеддинги и PII. `jobs.error` хранит
  только санитизированный `Display`.
- **Tauri-команды, state, capabilities и frontend не меняются.** В `lib.rs`
  добавляется `pub mod queue` и вызов `recover_interrupted` в setup.
- Новых зависимостей и изменений лицензий нет.

## Объём работ

### 1. Модуль и типы

```
src-tauri/src/queue/
  mod.rs        константы, PipelineStage, RetryPolicy, публичный API
  lifecycle.rs  enqueue, claim_next, stage, complete, fail, cancel, recover
  pipeline.rs   PipelineExecutor, LocalPipeline, execute
  runner.rs     run_next и RunOutcome
  time.rs       RFC 3339 UTC, backoff-совместимое сложение
  error.rs      QueueError, PipelineError
  tests.rs      unit/integration тесты
```

Публичный API:

```rust
pub const JOB_TYPE_PIPELINE: &str = "pipeline";
pub const DEFAULT_MAX_ATTEMPTS: i64 = 3;
pub const DEFAULT_RETRY_BASE_DELAY_MS: i64 = 30_000;
pub const DEFAULT_RETRY_MAX_DELAY_MS: i64 = 1_800_000;

pub enum PipelineStage { Preparing, Transcribing, Diarizing, Matching, Aligning }
pub struct RetryPolicy { pub max_attempts, pub base_delay_ms, pub max_delay_ms }

pub fn enqueue(db, meeting_id, now) -> QueueResult<Job>;
pub fn claim_next(db, now, policy) -> QueueResult<Option<Job>>;
pub fn stage(db, job_id, stage, now) -> QueueResult<Job>;
pub fn complete(db, job_id, now) -> QueueResult<Job>;
pub fn fail(db, job_id, error, now, policy) -> QueueResult<FailureOutcome>;
pub fn cancel(db, job_id, now) -> QueueResult<Job>;
pub fn recover_interrupted(db, now, policy) -> QueueResult<usize>;
pub fn run_next(db, executor, now, policy) -> QueueResult<RunOutcome>;
```

`LocalPipeline::new(Option<&AsrClient>, Option<&Diarizer>)` реализует
`PipelineExecutor`; отсутствие клиента даёт типизированную ошибку, которую
очередь ретраит и в итоге сохраняет как `failed`.

### 2. Lifecycle

- `enqueue`: проверить встречу и её статус, отсутствие активного job, создать
  `NewJob` с `progress = 0`, `attempts = 0`, `created_at = now`.
- `claim_next`: `JobsRepo::claim_ready` одним `UPDATE ... RETURNING`; обновить
  `meetings.status = processing`.
- `stage`: требовать `running`; при `cancelled` — `JobCancelled`; писать
  `progress = max(current, stage.progress())`.
- `complete`: в транзакции `jobs.status = done`, `progress = 1`, ошибка
  очищается, `meetings.status = ready`.
- `fail`: в транзакции записать `failed`, санитизированный `error`,
  `attempts`, `next_retry_at`; выбрать `processing`/`failed` для встречи.
- `cancel`: в транзакции `cancelled`, `next_retry_at = NULL`, встреча
  `imported`, если была `processing`.
- `recover_interrupted`: все `running` → `failed` с `next_retry_at = now` или
  без него; встреча синхронизируется. Одна транзакция.

### 3. Пайплайн

- `Preparing`: загрузить встречу, проверить `audio_path` и существование файла.
- `Transcribing`: `PipelineExecutor::transcribe`; сохранить ASR-метаданные.
- `Diarizing`: `PipelineExecutor::diarize`.
- `Matching`: если `MeetingSpeakersRepo::has_clusters` ложно —
  `register_diarization`; иначе пропустить и взять сохранённые turn'ы.
- `Aligning`: `align_transcription` и `persist_alignment`.
- `run_next`: claim → execute → complete; при ошибке — `fail`; при отмене не
  перезаписывать `cancelled` job.

### 4. Репозитории

`src-tauri/src/db/`:

- `JobsRepo::list_by_status(conn, status)`;
- `JobsRepo::active_for_meeting(conn, meeting_id)`;
- `JobsRepo::claim_ready(conn, now)` — атомарный claim;
- `MeetingsRepo::update_asr_metadata(conn, id, provider, model, language)` —
  `language = COALESCE(...)`, чтобы не стирать язык встречи.

### 5. Интеграция

- `src-tauri/src/lib.rs`: `pub mod queue;`.
- В Tauri setup после открытия БД: `recover_interrupted(&database,
  &now_rfc3339(), RetryPolicy::default())?`.
- Tauri state, команды, capabilities и frontend не меняются.
- Приложение запускается без новых env-переменных; ASR/ONNX по-прежнему
  опциональны.

### 6. Тесты

Политика и время:

- прогресс стадий монотонен, значения зафиксированы;
- backoff 30 с → 60 с → … и потолок; невалидная политика отклоняется;
- RFC 3339 round-trip, високосный год, границы суток, невалидные строки.

Lifecycle:

- `enqueue` создаёт `pending`; дубль активного job и `ready`/`processing`
  отклоняются; после отмены можно поставить заново;
- claim ставит `running`, увеличивает `attempts` и `processing`;
- стадии двигают прогресс, регресс отклоняется, `complete` даёт `done`/`ready`;
- `fail` планирует ретрай, затем исчерпывает попытки и переводит встречу в
  `failed`;
- `cancel` возвращает `imported`, стадии после отмены дают `JobCancelled`;
- `recover_interrupted` возвращает `running` в очередь или завершает
  `failed`, если попытки исчерпаны;
- ошибка job'а очищается от control-символов и обрезается.

Пайплайн (in-memory SQLite, синтетические данные):

- полный прогон пишет `segments`, кластеры, ASR-метаданные и `ready`;
- повторный прогон при существующих кластерах не дублирует `meeting_speakers`;
- падение `transcribe`/`diarize` ретраится, затем проходит;
- исчерпание попыток даёт `failed`;
- отмена во время `transcribe` не пишет `segments` и оставляет job
  `cancelled`;
- отсутствие `audio_path`/файла даёт `failed` без пути в `jobs.error`.

### 7. Документы

- `docs/adr/0004-queue-in-rust.md` — почему очередь в Rust;
- `PROJECT.md` §4 (слои, очередь), §5 (`jobs`), §6 (пайплайн), §9 (статус),
  журнал решений;
- `docs/speaker-identity.md` §2.2 — идемпотентность ретрая;
- README EN/RU — очередь и пайплайн без UI;
- `CHANGELOG.md` — записи в `Unreleased`;
- `AGENTS.md` — TASK-013 DONE, следующая TASK-014;
- этот файл — результат и handoff.

## Вне объёма

- UI, Tauri-команды, экран прогресса и запуск воркера из интерфейса —
  TASK-015.
- Retention аудио и cleanup — TASK-014.
- Merge/split/unmatch и повторный прогон после ручных изменений — TASK-018.
- Экспорт `transcript.json`/Markdown — TASK-019.
- Параллельные воркеры, chunking длинных записей, отмена HTTP/ONNX внутри
  стадии.
- Ручной выбор ASR-провайдера, keychain, бандлинг моделей/ffmpeg.
- Реальные аудио, транскрипты, имена, PII и абсолютные пути.

## Definition of Done

- [x] `jobs` переживают перезапуск: `running` восстанавливается, `attempts` и
      `next_retry_at` соблюдаются.
- [x] Один активный job на встречу; `enqueue` не создаёт дублей.
- [x] Стадии обновляют прогресс; `complete`/`fail`/`cancel` синхронизируют
      `meetings.status` одной транзакцией.
- [x] Ретраи с backoff и ограничением попыток; ошибка санитизирована.
- [x] Отмена между стадиями не оставляет новых `segments`.
- [x] Пайплайн связывает ASR, диаризацию, identity и align; повторный прогон
      не дублирует кластеры.
- [x] `LocalPipeline` использует настроенные клиенты, тесты — синтетический
      executor.
- [x] `Debug` и ошибки не содержат текста, путей, эмбеддингов и PII.
- [x] `npm run ci`, `cargo fmt --check`, `cargo clippy -D warnings`,
      `cargo check`, `cargo test`, `npm run tauri build -- --no-bundle`
      проходят.
- [x] `PROJECT.md`, README EN/RU, CHANGELOG, ADR 0004,
      `docs/speaker-identity.md`, `AGENTS.md` и результат задачи обновлены.
- [x] В git нет реальных аудио, транскриптов, моделей, эмбеддингов, PII,
      баз, ключей и абсолютных путей.
- [x] Сделан осмысленный коммит; CI зелёный.

## Проверка

```bash
npm ci
npm run ci
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path src-tauri/Cargo.toml --all-targets
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
npm run tauri build -- --no-bundle
git status --short
git diff --check
git grep --cached -nE '(ghp_|github_pat_|sk-|AKIA|BEGIN .*PRIVATE KEY)'
git ls-files | grep -E '\.(wav|mp3|m4a|flac|ogg|mp4|mov|webm|onnx|sqlite|sqlite3|db|pem|key|p12|pfx|jks)$'
```

ASR-endpoint, ONNX Runtime, модели и реальные записи для тестов TASK-013 не
нужны: пайплайн проверяется на синтетических `Transcription`/`Diarization`,
очередь — на `Database::open_in_memory`.

## Риски

| Риск | Митигация |
|---|---|
| Два воркера забирают один job | `claim_ready` одним `UPDATE ... RETURNING`, один connection mutex |
| Падение между регистрацией и выравниванием создаёт дубли | при существующих кластерах матчинг пропускается, `segments` заменяются |
| Ретрай бесконечно повторяет одну ошибку | `max_attempts`, backoff, терминальный `failed` |
| Отмена не прерывает долгий ASR/ONNX | cooperative между стадиями, документированное ограничение |
| `running` job остаётся навсегда после краха | `recover_interrupted` в старте приложения |
| Ошибка job'а содержит путь/PII | типизированные ошибки, санитизация, тесты |
| `meetings.status` расходится с job | переходы job+meeting в одной транзакции |
| Синхронный `run_next` блокирует UI | запускать в отдельном потоке, UI-воркер — TASK-015 |

## Этапы выполнения

1. `time`, ошибки, `PipelineStage`/`RetryPolicy` и unit-тесты.
2. Репозитории `jobs`/`meetings` и lifecycle с тестами.
3. `PipelineExecutor`, `LocalPipeline`, `execute`, `run_next` и тесты.
4. Интеграция в `lib.rs`, восстановление при старте.
5. Документы, ADR 0004, результат, полный CI.

## Результат

TASK-013 выполнен 2026-12-05.

Сделано:

- Rust-модуль `src-tauri/src/queue/`: `time` (канонический RFC 3339 UTC без
  новой зависимости), `lifecycle` (enqueue/claim/stage/complete/fail/cancel/
  recover), `pipeline` (`PipelineExecutor`, `LocalPipeline`, порядок стадий),
  `runner` (`run_next`), `error` (типизированные ошибки без путей и текста).
- `jobs` переживают перезапуск: `claim_next` атомарно берёт `pending`/готовый
  к ретраю job, `recover_interrupted` возвращает `running` после падения.
- Один активный `pipeline` job на встречу; `attempts` считает начатые прогоны,
  ретраи идут с backoff 30 с → 60 с → … до 30 мин, после трёх попыток job и
  встреча — `failed`.
- Прогресс по стадиям `preparing 0.00 → transcribing 0.05 → diarizing 0.45 →
  matching 0.80 → aligning 0.90 → done 1.00`; переходы job и
  `meetings.status` в одной транзакции.
- Cooperative-отмена между стадиями; `cancelled` job не перезаписывается,
  встреча возвращается в `imported`.
- Пайплайн: ASR → сохранение `asr_provider`/`asr_model`/языка → диаризация →
  регистрация (или переиспользование существующих кластеров) → выравнивание →
  замена `segments`.
- `LocalPipeline` использует `Option<AsrClient>`/`Option<Diarizer>`; тесты
  используют синтетический `PipelineExecutor` и не требуют моделей.
- Tauri setup вызывает `recover_interrupted`; команд, UI и постоянного
  воркера нет.
- Документы: ADR 0004, PROJECT §4–§6/§9, `docs/speaker-identity.md` §2.2,
  README EN/RU, CHANGELOG, AGENTS.

Проверки:

- `cargo test --all-targets` — 180 тестов прошли, 1 ignored (реальные
  модели).
- `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`,
  `cargo check` — зелёные.
- `npm run ci` — зелёный.
- `npm run tauri build -- --no-bundle` — собрано.
- `git diff --check` — без ошибок.
- В git нет аудио, моделей, эмбеддингов, PII, БД, ключей и абсолютных путей.

Commit: `3fc126e93ff0bdc30ac42ce42853bf8d89d8e531`

## Состояние (handoff)

```text
Этап: 5 (документы, проверки, результат)
Коммит: 3fc126e93ff0bdc30ac42ce42853bf8d89d8e531
Сделано: queue/time/lifecycle/pipeline/runner/error, DB-методы claim/list/
  active/ASR-метаданные, восстановление в Tauri setup, тесты, ADR 0004 и
  обновлённые документы.
Проверено: cargo fmt/clippy/check/test; npm run ci; tauri build --no-bundle.
Осталось: TASK-014 (retention аудио + cleanup); TASK-015 (UI и запуск
  воркера); TASK-018 (merge/split/unmatch); TASK-019 (экспорт).
Следующий шаг: начать TASK-014.
```

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md §4–§6/§9, docs/speaker-identity.md §2/§6/§9,
docs/adr/0002-identity-in-rust.md, docs/adr/0003-word-alignment-in-rust.md,
docs/adr/0004-queue-in-rust.md, tasks/TASK-007-sqlite-schema.md,
tasks/TASK-008-audio-import-ffmpeg.md, tasks/TASK-009-asr-adapter.md,
tasks/TASK-010-diarization.md, tasks/TASK-011-embeddings-registry-matching.md,
tasks/TASK-012-word-alignment.md и tasks/TASK-013-queue-jobs-retries.md.
Выполни TASK-014: retention аудио и cleanup. Не выходи за рамки задания, не
трогай meeting-worker, не добавляй реальные данные, PII, секреты, облачные
зависимости и абсолютные пути. Работай этапами из файла задачи, после каждого
этапа обновляй «Состояние (handoff)» и коммить. Обнови PROJECT.md, README
EN/RU, CHANGELOG, AGENTS.md и результат задачи; проверь npm run ci, cargo
fmt/clippy/check/test и сборку Tauri.
```
