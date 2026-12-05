# TASK-015 — IMPL: список встреч, карточка, транскрипт и запуск воркера

Status: DONE (2026-12-05)
Type: IMPL (первый пользовательский UI и Tauri-мост: импорт, список встреч,
карточка, транскрипт, проигрывание и фоновый воркер; без редактирования
спикеров и экспорта)
Оценка: 4–6 дней
Зависимости: TASK-004 (Tauri + React + i18n), TASK-007 (SQLite и
репозитории), TASK-008 (`AudioImporter`), TASK-011 (`meeting_speakers`,
`people`), TASK-012 (`segments`), TASK-013 (`queue`, `LocalPipeline`),
TASK-014 (`RetentionSettings`, `deadline_for`, `remove_audio_file`)
Приоритет: следующий после TASK-014; первый шаг фазы 2

## Цель

Дать пользователю первый сквозной сценарий работы с приложением:

- импортировать локальную запись через системный диалог или drag-and-drop;
- создать встречу в SQLite и нормализовать аудио существующим `AudioImporter`;
- запустить фоновый воркер, который выполняет `queue::run_next` в отдельном
  потоке, не блокируя WebView;
- показать список встреч со статусом, прогрессом, датой и длительностью;
- открыть карточку встречи: метаданные, спикеры, транскрипт по репликам,
  аудиоплеер и перемотку по клику на реплику;
- запускать, повторять и отменять обработку из интерфейса;
- корректно показывать встречу, у которой аудио уже удалено retention;
- отдавать во frontend только безопасные DTO: без SQL, эмбеддингов,
  абсолютных путей аудио и ключей;
- оставаться тестируемым без ASR-endpoint, ONNX Runtime, моделей и реальных
  записей.

Задача — только просмотр, импорт и запуск обработки. Экран проверки спикеров,
справочник людей, merge/split, экспорт, настройки моделей, запись с микрофона и
LLM-анализ остаются другим задачам.

## Текущее состояние

- TASK-004 создал React 19 + TypeScript + Vite + Tailwind + shadcn/ui +
  zustand + react-i18next. `src/App.tsx` — стартовый экран с переключателем
  RU/EN; других экранов, роутера и Tauri-вызовов нет.
- TASK-007 создал `Database` в Tauri state, миграцию v1 и репозитории
  `MeetingsRepo`, `SegmentsRepo`, `MeetingSpeakersRepo`, `PeopleRepo`,
  `JobsRepo`, `SettingsRepo`. `MeetingsRepo::list/get/create` уже есть,
  `audio_path` хранится как путь в БД. Генератора meeting ID нет:
  `id_sequences` содержит только `person`, `voice_profile`, `meeting_speaker`.
- TASK-008 создал `AudioImporter` в Tauri state: `import(source, meeting_id)`
  атомарно пишет `<app_data>/audio/<meeting_id>.wav`, возвращает
  `ImportedAudio { output_path, duration_ms, source_format, source_codec }` и
  не пишет в БД.
- TASK-009/TASK-010 создают `Option<AsrClient>` и `Option<Diarizer>` в
  `setup` только при заданных env-переменных. Команд и UI для них нет.
- TASK-011/TASK-012 заполняют `meeting_speakers`, `people` и `segments`;
  `SegmentsRepo::list_by_meeting` и `MeetingSpeakersRepo::list_by_meeting`
  позволяют собрать транскрипт без эмбеддингов.
- TASK-013 реализовал `queue::enqueue`, `claim_next`, `run_next`, `cancel`,
  `recover_interrupted` и `LocalPipeline`. В `setup` вызывается только
  `recover_interrupted`; фонового потока и команд нет. `run_next` синхронный и
  не должен вызываться на UI-потоке.
- TASK-014 реализовал `RetentionSettings::load`, `deadline_for` и
  `remove_audio_file`; cleanup удаляет WAV и очищает `audio_path`, но оставляет
  транскрипт и эмбеддинги.
- `src-tauri/src/lib.rs` не содержит `invoke_handler`, плагинов и
  пользовательских Tauri-команд. `src-tauri/capabilities/default.json` даёт
  только `core:default`. `tauri.conf.json` не включает asset protocol.
- В git нет реальных аудио, транскриптов, имён, PII, эмбеддингов, баз, ключей и
  абсолютных путей.

Перед началом прочитать:

- `AGENTS.md` — правила, команды, безопасность;
- `PROJECT.md` §3–§7, §9, §14 — сценарий, слои, данные, пайплайн,
  приватность, roadmap и журнал решений;
- `docs/speaker-identity.md` §1.1, §2, §6, §14 — идентификаторы, схема,
  статусы спикеров и приватность;
- `docs/adr/0002-identity-in-rust.md`, `docs/adr/0003-word-alignment-in-rust.md`,
  `docs/adr/0004-queue-in-rust.md`,
  `docs/adr/0005-audio-retention-in-rust.md` — почему тяжёлые операции живут в
  Rust;
- `tasks/TASK-004-scaffold-tauri-react.md`, `tasks/TASK-007-sqlite-schema.md`,
  `tasks/TASK-008-audio-import-ffmpeg.md`,
  `tasks/TASK-013-queue-jobs-retries.md`,
  `tasks/TASK-014-retention-audio-cleanup.md`;
- `src-tauri/src/lib.rs`, `src-tauri/src/db/`, `src-tauri/src/audio/`,
  `src-tauri/src/queue/`, `src-tauri/src/retention/`, `src/App.tsx`,
  `src/stores/`, `src/i18n/`.

## Зафиксированные решения

- **Один экран master-detail, без роутера.** Слева список встреч, справа
  выбранная карточка; на узкой ширине — список над карточкой. Выбранный
  `meeting_id` хранится в zustand. `react-router` и новые UI-библиотеки не
  добавляются: для v1 достаточно одного экрана.
- **Tauri-команды — тонкий слой над сервисами.** Код — в
  `src-tauri/src/commands/` (`dto`, `error`, `service`, `mod`). Команды только
  извлекают state и вызывают сервис; сервис работает с `Database` и
  `AudioImporter` и тестируется без Tauri runtime. SQL и типы БД во frontend не
  утекают.
- **Фоновый воркер — отдельный поток, запускается в `setup`.** Один воркер на
  приложение: `Worker` с `Condvar` для пробуждения, цикл вызывает
  `queue::run_next`. Пока job есть — цикл продолжает работу; при `Idle` ждёт
  уведомления или 1 секунду, чтобы не пропустить `next_retry_at`. Команды
  `start_meeting`/`cancel_meeting` вызывают `Worker::notify`. Параллельных
  воркеров нет.
- **Воркер создаётся после `app.manage`.** Поток получает `AppHandle` и достаёт
  `Database`, `Option<AsrClient>`, `Option<Diarizer>` из state. Если запустить
  поток раньше, `state` может ещё не существовать. Ошибка создания потока
  возвращается из `setup` и не оставляет приложение в полурабочем состоянии.
- **Meeting ID — `mtg_` + UUID v4.** Добавляется крейт `uuid` с feature `v4`;
  ID генерируется только в Rust, проверяется существующим
  `validate_meeting_id` и не приходит из frontend. Это избегает новой миграции
  `id_sequences` и коллизий при быстрых импортах. UUID не содержит времени и
  PII.
- **Импорт: файл → нормализованный WAV → строка `meetings`.** Порядок:
  1. `AudioImporter::import(source, meeting_id)`;
  2. заголовок из `file_stem`, очищенный от control-символов и обрезанный до
     200 символов; пустой — `None`;
  3. `started_at = queue::now_rfc3339()`, `duration_ms` — из `ImportedAudio`,
     статус `imported`, `language = None`, ASR-поля пустые;
  4. `audio_path` — путь нормализованного WAV из `ImportedAudio`;
     `audio_delete_after` — `retention::deadline_for(now, retention_days)` по
     `RetentionSettings::load` (default 7, `0` → `NULL`);
  5. вставка `meetings`.
  Если вставка в БД не удалась, только что созданный WAV удаляется
  best-effort через `retention::remove_audio_file`; исходный файл пользователя
  не копируется и не удаляется.
- **Импорт не создаёт job.** После успешного импорта frontend сразу вызывает
  `start_meeting`. Если запуск не удался, встреча остаётся `imported` и видна
  в списке с кнопкой запуска — не теряется ни запись, ни аудио.
- **Запуск и ретрай — одна команда `start_meeting`.** Она разрешена для
  `imported`/`failed`, проверяет наличие ASR и диаризатора, вызывает
  `queue::enqueue` и `Worker::notify`. Повторный запуск при активном job
  возвращает `job_already_active`; `ready`/`processing` —
  `meeting_not_startable`. Отдельной команды `retry` нет.
- **Отмена.** `cancel_meeting` находит активный job через
  `JobsRepo::active_for_meeting`, вызывает `queue::cancel` и `Worker::notify`.
  Нет активного job — `job_not_cancellable`. Отмена cooperative: текущий
  ASR-запрос или ONNX-проход не прерывается, это уже зафиксировано в ADR 0004.
- **DTO без путей и эмбеддингов.** `MeetingListItem`, `MeetingView`,
  `MeetingDetail`, `SpeakerView`, `SegmentView`, `JobView`,
  `RuntimeStatus` содержат только то, что нужно UI. `audio_path`,
  `embedding`, `words_json`, SQL и настройки ASR-endpoint не сериализуются.
  Текст транскрипта — локальные данные пользователя, но в тестах и git только
  синтетика.
- **Проигрывание — штатный Tauri asset protocol.** В `tauri.conf.json`
  включается `app.security.assetProtocol` со scope `$APPDATA/audio/**`.
  Команда `meeting_audio_source(id)` возвращает абсолютный путь только если
  встреча существует, `audio_path IS NOT NULL` и регулярный файл
  `audio/<id>.wav` реально есть; путь строится из проверенного `meeting_id`, а
  не из произвольного значения БД. Frontend превращает путь через
  `convertFileSrc`. Отдельный streaming-протокол не пишется: Tauri 2 отдаёт
  тело custom protocol как `Vec<u8>`, а загружать двухчасовой WAV в память
  нельзя. Asset protocol поддерживает Range и перемотку.
- **Progress — polling, без нового event bus.** UI вызывает `list_meetings`
  при монтировании и каждые 1 секунду, пока есть активный job (`pending`,
  `running` или `failed` с `next_retry_at`) или выбранная встреча в
  `processing`. Когда активных job нет, polling останавливается. Детали
  выбранной встречи обновляются тем же циклом. Отдельные Tauri events и хуки в
  `queue` не добавляются: источник истины — `jobs` и `meetings` в SQLite.
- **Runtime status без секретов.** `runtime_status` возвращает
  `asr_configured`, `diarizer_configured`, `audio_retention_days` и
  `app_version`. URL, API-ключ, пути к моделям и ORT не отдаются. Если клиент
  не настроен, UI показывает баннер, а `start_meeting` не создаёт job.
- **Нативный диалог и drag-and-drop.** Для выбора файла добавляется
  `tauri-plugin-dialog` (Rust + `@tauri-apps/plugin-dialog`) с разрешением
  `dialog:allow-open`. Drag-and-drop использует `onDragDropEvent` из
  `@tauri-apps/api/webview`, без отдельного плагина. Импортируется первый файл;
  каталоги и несколько файлов отклоняются с локализованной ошибкой.
- **Ошибки — коды, не тексты.** `UiError` сериализуется как `{ code }` со
  стабильным `snake_case`-кодом; frontend переводит код через i18n. В коде нет
  абсолютных путей, ID встречи, текста транскрипта и PII. Технический
  `jobs.error` уже санитизирован очередью и показывается только в деталях
  встречи как диагностика.
- **Новые зависимости:** `uuid` (MIT/Apache-2.0) и
  `tauri-plugin-dialog` (MIT/Apache-2.0). Обе попадают в
  `THIRD_PARTY_LICENSES.md` и `NOTICE`; `Cargo.lock` и `package-lock.json`
  обновляются. Других зависимостей нет.
- **Схема БД не меняется.** Новых миграций нет: UUID-идентификатор встречи,
  `JobsRepo::latest_for_meeting` и существующие таблицы достаточны. Индекс
  `jobs(meeting_id, id)` не добавляется: v1 работает с небольшим числом
  встреч, а отдельная миграция ради этого не нужна.

## Объём работ

### 1. Rust: DTO, ошибки и сервисы команд

Создать:

```
src-tauri/src/commands/
  mod.rs       Tauri-команды и generate_handler
  dto.rs       безопасные DTO для UI
  error.rs     UiError / UiErrorCode и маппинг ошибок
  service.rs   импорт, список, карточка, запуск, отмена, audio source, status
  tests.rs     сервисные тесты на in-memory SQLite + tempdir
```

Публичные DTO (имена полей в JSON — `camelCase`):

```rust
pub struct MeetingListItem {
    pub id: String,
    pub title: Option<String>,
    pub started_at: String,
    pub duration_ms: i64,
    pub status: MeetingStatus,
    pub language: Option<String>,
    pub audio_available: bool,
    pub job: Option<JobView>,
}

pub struct JobView {
    pub status: JobStatus,
    pub progress: f64,
    pub attempts: i64,
    pub error: Option<String>,
    pub next_retry_at: Option<String>,
    /// pending/running или failed с next_retry_at.
    pub active: bool,
}

pub struct MeetingView {
    pub id: String,
    pub title: Option<String>,
    pub started_at: String,
    pub duration_ms: i64,
    pub status: MeetingStatus,
    pub language: Option<String>,
    pub asr_provider: Option<String>,
    pub asr_model: Option<String>,
    pub audio_available: bool,
    pub audio_delete_after: Option<String>,
}

pub struct SpeakerView {
    pub local_label: String,
    pub person_id: Option<String>,
    pub name: Option<String>,
    pub status: SpeakerStatus,
    pub confidence: Option<f64>,
    pub speech_ms: i64,
    pub color: Option<String>,
}

pub struct SegmentView {
    pub start_ms: i64,
    pub end_ms: i64,
    pub local_label: String,
    pub speaker_id: Option<String>,
    pub speaker_name: Option<String>,
    pub text: String,
}

pub struct MeetingDetail {
    pub meeting: MeetingView,
    pub speakers: Vec<SpeakerView>,
    pub segments: Vec<SegmentView>,
    pub job: Option<JobView>,
}

pub struct RuntimeStatus {
    pub asr_configured: bool,
    pub diarizer_configured: bool,
    pub audio_retention_days: u32,
    pub app_version: String,
}
```

`SegmentView` намеренно не содержит `words`: для перемотки по реплике хватает
`start_ms`/`end_ms`, а полный word-level JSON увеличивает ответ и пока не нужен.
`MeetingListItem.audio_available` берётся из `meetings.audio_path IS NOT NULL`;
`meeting_audio_source` дополнительно проверяет файл.

`UiError`:

```rust
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UiErrorCode {
    InvalidMeetingId,
    MeetingNotFound,
    MeetingNotStartable,
    JobAlreadyActive,
    JobNotCancellable,
    AsrNotConfigured,
    DiarizerNotConfigured,
    SourceNotFound,
    SourceNotFile,
    SourceEmpty,
    AudioToolMissing,
    InvalidAudio,
    AudioImportFailed,
    DatabaseError,
    InternalError,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct UiError {
    pub code: UiErrorCode,
}
```

Маппинг:

- `AudioError::SourceNotFound` → `SourceNotFound`;
  `SourceNotFile` → `SourceNotFile`; `SourceEmpty` → `SourceEmpty`;
  `ToolMissing` → `AudioToolMissing`; `ProbeFailed`, `NoAudioStream`,
  `DurationUnavailable`, `InvalidOutput`, `ToolFailed` → `InvalidAudio`;
  остальные ошибки импорта → `AudioImportFailed`.
- `QueueError::MeetingNotFound` → `MeetingNotFound`;
  `MeetingNotEnqueueable` → `MeetingNotStartable`;
  `JobAlreadyActive` → `JobAlreadyActive`;
  `JobNotCancellable` → `JobNotCancellable`.
- `DbError` → `DatabaseError`; неизвестные варианты → `InternalError`.

Сервисы:

```rust
pub fn list_meetings(db: &Database) -> Result<Vec<MeetingListItem>, UiError>;
pub fn meeting_detail(db: &Database, meeting_id: &str) -> Result<MeetingDetail, UiError>;
pub fn import_meeting(
    db: &Database,
    audio: &AudioImporter,
    source: &Path,
    now: &str,
) -> Result<MeetingListItem, UiError>;
pub fn start_meeting(
    db: &Database,
    meeting_id: &str,
    now: &str,
    runtime: RuntimeStatus,
) -> Result<MeetingDetail, UiError>;
pub fn cancel_meeting(
    db: &Database,
    meeting_id: &str,
    now: &str,
) -> Result<MeetingDetail, UiError>;
pub fn audio_source(
    db: &Database,
    audio: &AudioImporter,
    meeting_id: &str,
) -> Result<Option<String>, UiError>;
pub fn runtime_status(
    db: &Database,
    asr_configured: bool,
    diarizer_configured: bool,
) -> Result<RuntimeStatus, UiError>;
```

`meeting_detail` собирает встречу, кластеры, людей и `segments` в одном
сервисном вызове, но короткими `with_conn`-замыканиями. Для каждого
`local_label` берётся `person_id`, `display_name` и `color`; эмбеддинги не
копируются в DTO.

Tauri-команды (аргументы в JS — `camelCase`):

```text
list_meetings() -> MeetingListItem[]
get_meeting(meetingId) -> MeetingDetail
import_meeting(path) -> MeetingListItem
start_meeting(meetingId) -> MeetingDetail
cancel_meeting(meetingId) -> MeetingDetail
meeting_audio_source(meetingId) -> string | null
runtime_status() -> RuntimeStatus
```

`start_meeting` проверяет настройку до `enqueue`: если ASR или диаризатор не
сконфигурированы, возвращается `AsrNotConfigured`/`DiarizerNotConfigured`, job
не создаётся. После успешного `enqueue` и `cancel` команда вызывает
`Worker::notify`.

### 2. Rust: фоновый воркер

Создать `src-tauri/src/worker/`:

```text
worker/
  mod.rs      Worker, spawn, notify, run_loop
  tests.rs    run_iteration с синтетическим PipelineExecutor
```

```rust
pub struct Worker {
    wake: Arc<(Mutex<bool>, Condvar)>,
}

impl Worker {
    /// Запускает единственный фоновый поток. Вызывать после app.manage.
    pub fn spawn(app: AppHandle) -> std::io::Result<Self>;
    pub fn notify(&self);
}
```

Цикл:

1. `now = queue::now_rfc3339()`.
2. Достать `Database`, `Option<AsrClient>`, `Option<Diarizer>` из `AppHandle`.
3. Собрать `LocalPipeline::new(asr.as_ref(), diarizer.as_ref())`.
4. Вызвать `queue::run_next(db, &pipeline, &now, RetryPolicy::default())`.
5. `RunOutcome::Idle` — ждать notify или 1 секунду.
6. Любой другой исход — сразу следующая итерация (обработать backlog).
7. `QueueError` — не паниковать, подождать 5 секунд и продолжить.

`Condvar` защищает от busy loop; таймаут 1 секунды нужен для `next_retry_at`,
когда команда не вызывается. `Worker::spawn` не должен запускаться в тестах и
не должен требовать ASR/ONNX/реальных записей. Для теста выделить
`run_iteration(db, executor, now, policy)` с `PipelineExecutor`, чтобы
проверить обработку pending job и `Idle` без Tauri.

Остановка потока не реализуется отдельной командой: поток живёт до завершения
процесса, а `recover_interrupted` при следующем старте чинит прерванный job.

### 3. Tauri: интеграция

`src-tauri/src/lib.rs`:

- `pub mod commands;`, `pub mod worker;`;
- `.plugin(tauri_plugin_dialog::init())`;
- в `setup` после `app.manage(database)`, `app.manage(audio)`,
  `app.manage(asr)`, `app.manage(diarizer)`:
  - `let worker = worker::Worker::spawn(app.handle().clone())?;`
  - `app.manage(worker);`
- `.invoke_handler(tauri::generate_handler![
    commands::list_meetings,
    commands::get_meeting,
    commands::import_meeting,
    commands::start_meeting,
    commands::cancel_meeting,
    commands::meeting_audio_source,
    commands::runtime_status,
  ])`.

`src-tauri/Cargo.toml`:

```toml
tauri-plugin-dialog = "2"
uuid = { version = "1", features = ["v4"] }
```

`src-tauri/tauri.conf.json`:

```json
"security": {
  "csp": null,
  "assetProtocol": {
    "enable": true,
    "scope": ["$APPDATA/audio/**"]
  }
}
```

`src-tauri/capabilities/default.json`: добавить `dialog:allow-open` к
`core:default`. Других разрешений не добавлять.

`package.json`: `@tauri-apps/plugin-dialog`. `Cargo.lock` и
`package-lock.json` обновляются штатными командами.

Проверить, что приложение запускается без новых env-переменных: без ASR и
диаризатора окно открывается, список пуст, импорт возможен, а запуск даёт
локализованный баннер о конфигурации.

### 4. Репозитории

`src-tauri/src/db/jobs.rs`:

- `JobsRepo::latest_for_meeting(conn, meeting_id) -> DbResult<Option<Job>>` —
  `ORDER BY id DESC LIMIT 1`. Используется списком и карточкой, чтобы показать
  прогресс, ошибку, попытки и `next_retry_at`.

Других изменений схемы и репозиториев не требуется. `MeetingsRepo::create`,
`SegmentsRepo::list_by_meeting`, `MeetingSpeakersRepo::list_by_meeting`,
`PeopleRepo::get`, `RetentionSettings::load`, `retention::deadline_for` и
`retention::remove_audio_file` переиспользуются как есть.

### 5. Frontend

Создать `src/features/meetings/`:

```text
api.ts              типизированные invoke + dialog + convertFileSrc + drag-drop
types.ts            DTO, совпадающие с Rust camelCase
useMeetingsStore.ts zustand: список, выбранная встреча, detail, loading/error
MeetingsScreen.tsx  master-detail, polling, импорт, баннер runtime status
MeetingList.tsx     список, статусы, прогресс, пустое состояние
MeetingDetail.tsx   метаданные, действия, плеер, транскрипт
TranscriptList.tsx  реплики, спикеры, клик для перемотки
AudioPlayer.tsx     <audio>, source, timeupdate, play/pause
format.ts           длительность и дата через Intl
status.ts           статусы, progress → стадия, локализованные ключи
```

Поведение:

- **Список.** Сортировка приходит из БД (`started_at DESC`). Элемент показывает
  заголовок (или «Без названия»), дату, длительность, статус, прогресс и
  количество попыток. Активная встреча выделяется; выбранная открывается
  справа. Пустое состояние объясняет импорт и показывает кнопку.
- **Импорт.** Кнопка вызывает `open()` из `@tauri-apps/plugin-dialog` с
  фильтрами mp3/m4a/wav/ogg/flac/mp4/mov/webm. После выбора — `import_meeting`,
  затем `start_meeting`, затем выбор и обновление списка. Отмена диалога —
  no-op. Drag-and-drop через `onDragDropEvent`: первый путь, каталог или
  несколько файлов отклоняются; подписка снимается при unmount. Во время
  импорта кнопка disabled, показывается индикатор.
- **Прогресс.** `progress` — число `0..1`; отображается полосой и процентом.
  `job.active` включает `pending`, `running` и `failed` с `next_retry_at`.
  Пока есть активный job, экран обновляет список и detail раз в секунду; при
  отсутствии — polling останавливается. Запросы не накладываются: повторный
  тик пропускается, если предыдущий ещё идёт. После `visibilitychange` —
  внеочередное обновление.
- **Действия.** `imported`/`failed` без активного job — «Запустить»/«Повторить»;
  активный job — «Отменить»; `ready` — только просмотр. Ошибка команды
  показывается локализованным сообщением по `code`, неизвестный код —
  общий текст. `jobs.error` показывается в раскрываемом блоке «Детали ошибки»
  только для `failed`; он уже санитизирован очередью.
- **Карточка.** Заголовок, дата, длительность, статус, список спикеров с
  именами или локальными метками, ASR-провайдер/модель, дедлайн аудио.
  Транскрипт — реплики с временем, спикером и текстом. Если транскрипта ещё
  нет — объяснение, что обработка не завершена.
- **Аудио.** `meeting_audio_source` вызывается при открытии карточки; путь
  передаётся в `convertFileSrc`, результат — в `<audio controls
  preload="metadata">`. Клик по реплике ставит `currentTime = start_ms / 1000`
  и запускает проигрывание. `timeupdate` подсвечивает активную реплику и
  ставит `aria-current`. Если source `null` — плеер скрыт, показывается
  сообщение «Аудио удалено по retention» (транскрипт остаётся доступен).
  Ошибка загрузки аудио обрабатывается так же, без падения экрана.
- **Доступность.** Кнопки и реплики — настоящие `<button>`; у прогресса
  `role="progressbar"` и `aria-valuenow`; статусные изменения объявляются через
  `aria-live="polite"`; фокус видим; все строки — из i18n.
- **Ошибки импорта.** `audio_tool_missing` объясняет, что нужен ffmpeg;
  `invalid_audio` — что файл не распознан; `source_not_found` — что файл
  исчез. Абсолютный путь в сообщение не попадает.

`src/App.tsx` становится оболочкой: заголовок, переключатель языка (сохранить
текущее поведение), `MeetingsScreen` и футер о локальности данных. Старые
стартовые тексты можно переиспользовать в пустом состоянии.

### 6. i18n

Добавить в `src/i18n/locales/ru.json` и `en.json` одинаковый набор ключей:

- `meetings.*`: заголовки, пустое состояние, импорт, «Без названия»,
  длительность, дата, попытки, дедлайн, «Спикеры», «Транскрипт»;
- `status.*`: `imported`, `processing`, `ready`, `failed`, `pending`,
  `running`, `done`, `cancelled`, стадии пайплайна;
- `actions.*`: импорт, запуск, повтор, отмена, обновление, открыть;
- `audio.*`: проигрывание, пауза, удалено, недоступно;
- `runtime.*`: ASR не настроен, диаризация не настроена, локальный режим;
- `errors.*`: все коды `UiErrorCode` + `unknown`;
- `format.*`: «без названия», единицы времени.

`npm run i18n:check` должен проходить; хардкода строк в компонентах нет.

### 7. Тесты

Rust (`commands/tests.rs`, `worker/tests.rs`), без ASR, ONNX и реальных записей:

- импорт синтетического WAV создаёт встречу, `audio/<id>.wav`, заголовок,
  длительность и `audio_delete_after` по retention; DTO не содержит пути;
- ошибка импорта не оставляет строку `meetings`; созданный WAV удаляется;
- `list_meetings` сортирует как БД, отдаёт последний job, корректно считает
  `active` для pending/running/failed с retry; `audio_available` отражает
  `audio_path`;
- `meeting_detail` собирает спикеров и реплики, подставляет имена людей,
  не сериализует эмбеддинги; неизвестный спикер остаётся с `local_label`;
- `audio_source` возвращает `None` при `audio_path = NULL`, отсутствующем файле
  и для неизвестной встречи; не отдаёт путь вне `audio/`;
- `start_meeting` без ASR/диаризатора не создаёт job; для `imported` создаёт
  pending; повторный запуск — `job_already_active`; `ready` —
  `meeting_not_startable`; `failed` можно перезапустить;
- `cancel_meeting` отменяет pending/running, возвращает встречу в `imported`;
  без активного job — `job_not_cancellable`;
- `runtime_status` отражает настройки и не содержит URL/ключей/путей;
- worker `run_iteration` обрабатывает pending job синтетическим executor и
  возвращает `Idle` на пустой очереди;
- `UiError` сериализуется только с `code`, не содержит пути/PII.

Тесты импорта с ffmpeg помечаются skip, если инструменты недоступны, как в
TASK-008.

Frontend (Vitest + Testing Library), с mock `invoke`, `open`,
`convertFileSrc` и `onDragDropEvent`:

- пустое состояние и кнопка импорта; успешный импорт вызывает
  `import_meeting` и `start_meeting`, выбирает встречу;
- список отображает статусы, прогресс, дату и длительность; ошибка загрузки
  показывает локализованный текст;
- выбор встречи загружает detail, показывает спикеров и реплики;
- «Запустить»/«Отменить» вызывают команды и обновляют состояние;
- клик по реплике выставляет `currentTime` и вызывает `play`; активная реплика
  подсвечивается (мок `HTMLMediaElement`);
- отсутствие аудио показывает сообщение retention, транскрипт остаётся;
- переключение RU/EN меняет строки и сохраняется; `App.test.tsx` обновлён;
- drag-and-drop каталога/нескольких файлов отклоняется.

### 8. Документы

- `docs/adr/0006-ui-commands-and-worker.md` — почему UI-мост и воркер в Rust,
  почему polling вместо event bus, почему asset protocol вместо custom
  streaming, почему DTO без путей/эмбеддингов;
- `PROJECT.md` §4 (слои, команды, воркер), §5 (DTO, отсутствие утечек), §6
  (импорт → запуск → пайплайн), §7 (asset scope и приватность), §9 (статус,
  следующая задача), §14 (журнал решений);
- README EN/RU — что уже работает: импорт, список, карточка, транскрипт,
  проигрывание, запуск/отмена; как задать ASR/diarization env; retention
  оставляет транскрипт;
- `CHANGELOG.md` — запись в `Unreleased`;
- `THIRD_PARTY_LICENSES.md`, `NOTICE` — `uuid`, `tauri-plugin-dialog`;
- `AGENTS.md` — TASK-015 DONE, следующая TASK-016, ссылка на это задание;
- этот файл — статус, результат, проверки, handoff.

## Вне объёма

- Экран проверки спикеров: прослушивание вырезки, подпись имени, подтверждение
  матча — TASK-016.
- Раздел «Люди», алиасы, объединение людей — TASK-017.
- Merge/split кластеров, отмена матча, повторный прогон после ручных изменений,
  split после удаления аудио — TASK-018.
- Экспорт `transcript.json` и Markdown — TASK-019.
- Онбординг, настройки ASR/диаризации, выбор моделей, изменение
  `audio_retention_days`, массовый пересчёт дедлайнов — TASK-020.
- Запись с микрофона/системного звука; только импорт существующих файлов.
- Редактирование текста транскрипта, поиск, саммари, решения, задачи, LLM.
- Удаление встреч, людей, профилей и аудио из UI; повторный импорт той же
  встречи.
- Параллельные воркеры, chunking длинных записей, прогресс внутри ASR/ONNX,
  прерывание текущего HTTP/ONNX-прохода.
- Кастомный streaming-протокол, ручной парсинг Range, загрузка WAV в память.
- Автообновление, установщики, подпись, winget/brew.
- Реальные аудио, транскрипты, имена, PII, ключи, эмбеддинги, базы и
  абсолютные пути в git.

## Definition of Done

- [x] Импорт через диалог и drag-and-drop создаёт нормализованный
      `audio/<meeting_id>.wav` и строку `meetings`; исходный файл не копируется
      и не удаляется; заголовок очищен; дедлайн retention проставлен.
- [x] При ошибке импорта встреча не остаётся в БД, а созданный WAV удаляется.
- [x] Воркер запускается один раз в `setup` после `app.manage`, обрабатывает
      pending/retry job в отдельном потоке и не блокирует UI.
- [x] `start_meeting`/`cancel_meeting` меняют очередь, будят воркер и
      возвращают актуальный detail; без ASR/диаризатора job не создаётся.
- [x] Список показывает встречи, статус, прогресс, дату и длительность;
      обновляется раз в секунду только при активном job.
- [x] Карточка показывает метаданные, спикеров, транскрипт и аудиоплеер;
      клик по реплике перематывает и подсвечивает её.
- [x] Удалённое retention аудио показывает понятное сообщение, транскрипт
      остаётся доступным.
- [x] DTO не содержат `audio_path`, эмбеддингов, SQL, URL и ключей; asset
      protocol ограничен `$APPDATA/audio/**`; `UiError` содержит только код.
- [x] RU/EN покрывают все строки, `npm run i18n:check` проходит.
- [x] Rust- и frontend-тесты покрывают импорт, список, detail, запуск, отмену,
      audio source, ошибки и worker iteration; реальные данные не нужны.
- [x] `npm run ci`, `cargo fmt --check`, `cargo clippy -D warnings`,
      `cargo check`, `cargo test`, `npm run tauri build -- --no-bundle`
      проходят.
- [x] `PROJECT.md`, README EN/RU, CHANGELOG, ADR 0006,
      `THIRD_PARTY_LICENSES.md`, `NOTICE`, `AGENTS.md` и результат задачи
      обновлены.
- [x] В git нет реальных аудио, транскриптов, моделей, эмбеддингов, PII, баз,
      ключей и абсолютных путей.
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

Дополнительно:

- запустить собранное приложение с временным `XDG_DATA_HOME` и без ASR env:
  окно открывается, список пуст, баннер «ASR не настроен» виден, импорт
  работает, запуск блокируется;
- импортировать синтетический WAV, убедиться, что появилась встреча, аудио
  лежит в `<app_data>/audio/`, а UI показывает статус и прогресс;
- проверить, что при активном job кнопка «Отменить» возвращает встречу в
  `imported`, а повторный запуск снова ставит job;
- после успешного прогона (синтетический executor в тесте или настроенный
  локальный endpoint) открыть карточку, кликнуть реплику и проверить
  перемотку;
- удалить `audio/<id>.wav` и очистить `audio_path` в тестовой БД, убедиться,
  что карточка показывает сообщение retention, а транскрипт остаётся;
- проверить, что `meeting_audio_source` не отдаёт путь для неизвестной встречи
  и файла вне `audio/`;
- проверить, что в ответах команд нет абсолютных путей и эмбеддингов.

## Риски

| Риск | Митигация |
|---|---|
| Синхронный `run_next` блокирует UI | отдельный поток воркера, один job за раз, UI только через команды и polling |
| Два воркера или повторный claim | ровно один `Worker` в state, атомарный `claim_ready`, уведомление только после `enqueue`/`cancel` |
| Воркер не просыпается к `next_retry_at` | `Condvar` с таймаутом 1 с; notify при старте/отмене |
| Ошибка воркера превращается в busy loop | при `QueueError` пауза 5 с, ошибка не содержит путей |
| Импорт оставляет файл без строки в БД | при ошибке вставки WAV удаляется best-effort; orphan-скан retention как второй рубеж |
| Утечка абсолютного пути в WebView | DTO без `audio_path`; единственный source-команд строит путь из `meeting_id`; asset scope `$APPDATA/audio/**` |
| Asset protocol открывает лишние файлы | scope только на каталог `audio/`; source проверяет `audio_path`, регулярный файл и существование |
| Долгий WAV грузится в память | используется встроенный asset protocol с Range, а не custom protocol с `Vec<u8>` |
| Огромный список и запросы N+1 | `latest_for_meeting` по одному job на встречу; v1 рассчитан на небольшое число встреч; polling только при активной работе |
| Polling накладывает запросы | флаг in-flight, пропуск тика; остановка при отсутствии активных job и при unmount |
| Устаревший ответ перетирает выбранную встречу | сверять `meeting_id` с текущим `selectedId`, игнорировать устаревшие ответы |
| Нет ASR/диаризатора, job падает после ретраев | `runtime_status`, баннер и guard в `start_meeting`; job не создаётся |
| Отмена не прерывает текущий ASR/ONNX | cooperative cancel уже зафиксирован в ADR 0004; UI честно показывает «Отмена после стадии» |
| Ошибки содержат PII/пути | `UiError` только с кодом; `jobs.error` санитизирован очередью; тесты на сериализацию |
| Новые зависимости ломают лицензии | `uuid` и `tauri-plugin-dialog` под MIT/Apache-2.0; обновить NOTICE и THIRD_PARTY_LICENSES |
| Расхождение Rust/TS DTO | `camelCase`-сериализация, типы в `types.ts`, тесты на ключевые поля |
| Импорт PII из имени файла | заголовок только локально, очищается и обрезается; в git и тестах синтетика |
| Модели/ONNX/ASR требуются для тестов | сервисные тесты на in-memory SQLite и синтетическом WAV; worker — на fake executor |

## Этапы выполнения

1. DTO, `UiError`, сервисы, `JobsRepo::latest_for_meeting` и Rust-тесты
   импорта/списка/detail/запуска/отмены/audio source.
2. `Worker`, интеграция в `lib.rs`, плагин dialog, asset protocol,
   capabilities и тест `run_iteration`.
3. Frontend API/types/store, список, импорт, drag-and-drop, polling и баннер
   runtime status.
4. Карточка, спикеры, транскрипт, аудиоплеер, перемотка, i18n и
   frontend-тесты.
5. ADR 0006, PROJECT/README/CHANGELOG/AGENTS/лицензии, ручные проверки,
   полный CI, результат и коммит.

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md §3–§7/§9/§14, docs/speaker-identity.md
§1.1/§2/§6/§14, docs/adr/0002-identity-in-rust.md,
docs/adr/0003-word-alignment-in-rust.md, docs/adr/0004-queue-in-rust.md,
docs/adr/0005-audio-retention-in-rust.md, tasks/TASK-007-sqlite-schema.md,
tasks/TASK-008-audio-import-ffmpeg.md, tasks/TASK-013-queue-jobs-retries.md,
tasks/TASK-014-retention-audio-cleanup.md и
tasks/TASK-015-meetings-list-worker.md.
Выполни TASK-015: первый UI и Tauri-мост. Добавь безопасные DTO и команды
list_meetings/get_meeting/import_meeting/start_meeting/cancel_meeting/
meeting_audio_source/runtime_status, фоновый Worker с queue::run_next в
отдельном потоке, импорт через tauri-plugin-dialog и drag-and-drop, asset
protocol для проигрывания WAV, список встреч с прогрессом, карточку,
транскрипт с именами спикеров и перемотку по клику, RU/EN, тесты, ADR 0006 и
документы. Не добавляй экран проверки спикеров, людей, merge/split, экспорт,
настройки моделей, запись с микрофона, LLM, реальные данные, PII, секреты,
облачные зависимости и абсолютные пути. Не отдавай во frontend audio_path,
эмбеддинги, SQL и ключи. Работай этапами из файла задачи, после каждого этапа
обновляй «Состояние (handoff)» и коммить. Прогони npm run ci, cargo
fmt/clippy/check/test и сборку Tauri.
```

## Результат (2026-12-05)

Реализовано:

- Rust `commands/`: `dto.rs`, `error.rs`, `service.rs`, `mod.rs`, `tests.rs`.
  Безопасные camelCase-DTO, `UiError { code }`, сервисы импорта, списка,
  карточки, запуска, отмены, audio source и runtime status; Tauri-команды и
  `generate_handler` в `lib.rs`.
- Rust `worker/`: единственный поток с `Condvar`, `Worker::spawn/notify`,
  `run_iteration` и тестами на синтетическом executor.
- `JobsRepo::latest_for_meeting`.
- Tauri: `tauri-plugin-dialog`, feature `protocol-asset`, asset scope
  `$APPDATA/audio/**`, `dialog:allow-open`, `uuid` для `mtg_`-ID.
- Frontend `src/features/meetings/`: типы, API, zustand-store, список,
  карточка, транскрипт, плеер, форматирование, статусы, polling, drag-and-drop,
  баннер runtime status и локализованные ошибки.
- RU/EN i18n на весь новый UI; `format.*`, `status.*`, `errors.*`,
  `runtime.*`, `audio.*`.
- ADR 0006, обновлены `PROJECT.md`, README EN/RU, CHANGELOG,
  `THIRD_PARTY_LICENSES.md`, `NOTICE`, `AGENTS.md`.

Проверки:

```text
npm run ci                                         — passed
cargo fmt --all -- --check                         — passed
cargo clippy --all-targets -- -D warnings          — passed
cargo check --all-targets                          — passed
cargo test --all-targets                           — 211 passed, 1 ignored
npm run tauri build -- --no-bundle                 — passed
```

Дополнительно: release-бинарник запускался с пустым `XDG_DATA_HOME` и без
ASR/диаризация-env; приложение стартовало, создало SQLite в app-data и не
завершилось с ошибкой (headless smoke). Интерактивная проверка окна, импорта
синтетического WAV и перемотки в GUI не выполнялась в этой сессии; эти
сценарии покрыты сервисными и frontend-тестами.

Локальная сборка в этой среде использовала стабы
`PKG_CONFIG_PATH=/tmp/mm-pkgconfig` и `LIBRARY_PATH=/tmp/mm-lib`, потому что
системные dev-пакеты GTK/WebKitGTK не установлены; CI использует настоящие
пакеты.

## Состояние (handoff)

```text
Этап: 5 (готово)
Сделано: этапы 1–5; TASK-015 DONE.
Осталось: TASK-016 (проверка спикеров), TASK-017 (люди),
  TASK-018 (merge/split), TASK-019 (экспорт), TASK-020 (настройки и модели).
Следующий шаг: TASK-016 — экран проверки спикеров: прослушать вырезку,
  подписать имя, подтвердить матч. Использовать существующие
  MeetingSpeakersRepo::update_link, PeopleRepo и history.
```
