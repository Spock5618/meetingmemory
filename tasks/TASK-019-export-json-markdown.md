# TASK-019 — IMPL: экспорт JSON + Markdown

Status: DONE
Type: IMPL (экспорт одной встречи в `transcript.json` v1 и детерминированный
`transcript.md`; без импорта, настроек, LLM и облака)
Оценка: 3–5 дней
Зависимости: TASK-018 (`identity/clusters`, актуальные `segments`, отсутствие
`superseded` в экспорте), TASK-017 (`people`, имена и удаление людей),
TASK-016 (статусы и ручные решения), TASK-015 (UI, Tauri-мост, DTO, asset
protocol), TASK-013 (`meetings.status`, ASR-метаданные), TASK-012
(`segments`, word timestamps), TASK-011 (`meeting_speakers`, модель и версия
эмбеддингов), TASK-007 (SQLite, репозитории), TASK-002 (JSON Schema и
`docs/speaker-identity.md` §13)
Приоритет: следующий после TASK-018; пятый шаг фазы 2, завершает контракт
для агентов

## Цель

Отдать пользователю и его агенту готовый результат встречи: один
`transcript.json` и один `transcript.md` на встречу, без ручной сборки и без
облака.

- собрать `transcript.json` строго по `docs/schemas/transcript.schema.json`
  (v1): `generator`, `meeting`, `speakers`, `segments`, word timestamps и
  стабильные `spk_XXXX`;
- отрендерить `transcript.md` детерминированно **из того же JSON**: заголовок
  встречи, легенда спикеров и реплики `[ЧЧ:ММ:СС] Имя: текст`;
- поддержать RU и EN в Markdown; JSON не зависит от локали;
- не включать в файлы пути, аудио, эмбеддинги, SQL, URL ASR, ключи и
  техническую диагностику;
- исключить `superseded`-кластеры; `needs_review`/`unknown`/`rejected`
  экспортируются с `id = null`, но с заполненным `speaker_local_label`;
- писать оба файла за одну операцию в выбранный пользователем каталог,
  атомарно настолько, насколько позволяет платформа;
- запретить экспорт во время активной обработки и до готовности встречи,
  чтобы файл не оказался наполовину старым, наполовину новым;
- дать UI кнопку «Экспорт», выбор каталога через уже разрешённый
  `dialog:allow-open` и локализованные сообщения об успехе и ошибках.

Задача — только экспорт. Импорт старых `transcript.json`, субтитры, PDF,
пакетный экспорт, настройки и выбор моделей — не сюда: импорт — v0.2,
настройки — TASK-020, релиз — TASK-021…TASK-024.

## Текущее состояние

- `docs/schemas/transcript.schema.json` и
  `docs/schemas/examples/transcript.example.json` уже описывают контракт v1;
  схема проверяет форму, но не ссылочную целостность (`docs/schemas/README.md`
  §«Инварианты вне JSON Schema», пункты 1–4 и 15).
- `segments` в SQLite хранит `words_json`, а `Word` содержит `text`,
  `start_ms`, `end_ms`, `confidence`. Во frontend `SegmentView` намеренно
  **не** отдаёт слова: word timestamps остаются в Rust.
- `meeting_speakers` уже содержит `local_label`, `turns`, `speech_ms`,
  `model`, `model_version`, `dim`, `quality`, `status`, `person_id`,
  `profile_id`, `confidence`, `candidates` и `superseded_by`.
- `people.display_name` может быть `NULL`; удалённый человек физически теряет
  профили, а его кластеры обезличиваются (TASK-017), поэтому активный кластер
  не должен ссылаться на удалённого.
- `meetings` хранит `title`, `started_at`, `duration_ms`, `status`,
  `language`, `asr_provider`, `asr_model`, `audio_path`,
  `audio_delete_after`. **Модель и версия диаризации не сохраняются**:
  `Diarizer::config()` знает `segmentation_model_id` и `model_version`, но
  это runtime-состояние, которого может не быть при следующем запуске.
- `build_meeting_detail` собирает всех спикеров, включая `superseded`, и
  отдаёт `SegmentView` без слов. Для экспорта нужен отдельный сборщик:
  фильтр `superseded`, слова и `generator`.
- `src/core/render/` ещё не создан. `src/core/` содержит только README и
  заглушки схем/identity; вся продуктовая логика идентичности, очереди,
  выравнивания и правок уже живёт в Rust по ADR 0002–0009.
- `tauri-plugin-dialog` подключён с `dialog:allow-open`; `open({
  directory: true })` доступен без новых разрешений. `tauri-plugin-fs` не
  подключён, `dialog:allow-save` нет.
- Активный job уже блокирует ручные правки (`meeting_busy`), а `Database`
  держит одно соединение под мьютексом: один `with_conn`-снимок не увидит
  промежуточную запись воркера.
- `queue::time::parse_rfc3339_ms` умеет проверять канонический UTC
  `YYYY-MM-DDTHH:MM:SSZ`; отдельной зависимости для дат нет.
- В git нет реальных аудио, имён, PII, эмбеддингов, баз и абсолютных путей.

Перед началом прочитать:

- `AGENTS.md` — правила, команды, безопасность;
- `PROJECT.md` §3–§7, §9, §14 — сценарий, слои, данные, приватность,
  roadmap и журнал решений;
- `docs/speaker-identity.md` §1, §2, §6, §12, §13, §14 — сущности, статусы,
  совместимость и правила экспорта;
- `docs/schemas/README.md`, `docs/schemas/transcript.schema.json`,
  `docs/schemas/examples/transcript.example.json`;
- `docs/adr/0002-identity-in-rust.md`, `docs/adr/0006-ui-commands-and-worker.md`,
  `docs/adr/0007-speaker-review-in-rust.md`,
  `docs/adr/0008-people-directory-in-rust.md`,
  `docs/adr/0009-cluster-edits-in-rust.md`;
- `tasks/TASK-012-word-alignment.md`, `tasks/TASK-013-queue-jobs-retries.md`,
  `tasks/TASK-015-meetings-list-worker.md`,
  `tasks/TASK-016-speaker-review.md`, `tasks/TASK-017-people.md`,
  `tasks/TASK-018-merge-split-unmatch.md`;
- `src-tauri/src/db/`, `src-tauri/src/commands/`, `src-tauri/src/queue/`,
  `src-tauri/src/identity/`, `src-tauri/src/diarize/`, `src-tauri/migrations/`,
  `src/features/meetings/`, `src/i18n/locales/`.

## Зафиксированные решения

1. **Сборка экспорта и Markdown живут в Rust `src-tauri/src/export/`.**
   Причины: JSON требует `words_json` и `generator`, которые не покидают
   Rust; запись файлов должна быть атомарной и не тянуть `tauri-plugin-fs`;
   один снимок БД собирается под существующим мьютексом `Database`.
   Решение фиксируется в `docs/adr/0010-export-in-rust.md`. `PROJECT.md` §4
   обновляется: в Rust появляется `export/`, а `src/core/render/` не
   создаётся. Это осознанное уточнение исходной схемы слоёв, как в ADR 0002
   для `identity`.

2. **Формат JSON — ровно схема v1, без дополнительных полей.** Имена полей
   `snake_case`, потому что это внешний контракт, а не DTO WebView. Файл
   сериализуется с отступом 2 и завершающим переводом строки. `version = 1`,
   `exported_at` — переданный канонический UTC (`queue::now_rfc3339`), чтобы
   тест мог фиксировать время. `generator`/`meeting`/`speakers`/`segments`
   всегда присутствуют. `meeting.title` обрезается, пустая строка
   превращается в `null`; `meeting.date` — первые 10 символов валидного
   `started_at`, иначе `null`; невалидный `started_at` экспортируется как
   `null`, а не нарушает схему; `language` с недопустимым форматом — `null`;
   `duration_ms` неотрицателен.

3. **`generator` собирается из сохранённых данных, а не из runtime.**
   - `app = "MeetingMemory"`, `app_version = env!("CARGO_PKG_VERSION")`;
   - `asr` — `meetings.asr_provider` + `meetings.asr_model`,
     `version = null`; если хотя бы одно поле пустое — `asr = null`;
   - `diarization` — новые nullable-поля `meetings.diarization_model` и
     `meetings.diarization_version`, которые пайплайн пишет сразу после
     успешной диаризации. Для старых встреч без провенанса — `null`
     (схема это разрешает), догадываться по текущему `Diarizer` нельзя;
   - `embedding` — `model`/`version`/`dim` активных кластеров встречи; все
     они обязаны совпадать. Если кластеров нет, используется
     `settings.active_model`; если нет и его — `export_inconsistent`.
   - Версия ASR (`version`) в v1 не хранится, поэтому всегда `null`; это
     нормальное состояние, а не ошибка.

4. **Спикеры экспортируются только активные и детерминированно.**
   - берутся кластеры `status != superseded`; `SPK_UNKNOWN` входит как
     обычный кластер, если он есть в БД;
   - порядок — по первому turn'у, затем по `local_label` (как в UI);
   - `id` и `person_id` заполняются одним и тем же `spk_XXXX` для `auto`,
     `confirmed`, `new`; `person_id` — устаревший псевдоним `id`;
   - `name` — `people.display_name`, иначе `null`; имя не синтезируется из ID;
   - `status` — как в БД; `superseded` сюда не попадает;
   - `suggested_id` — лучший кандидат только для `needs_review`, иначе
     `null`; кандидаты уже отсортированы матчингом;
   - `confidence` — сохранённый скор; для `new`/`unknown`/`rejected` —
     `null`; для `auto` обязателен;
   - `profile_id` — только у связанных статусов; для остальных `null`;
   - `rejected` экспортируется с `id = null`, `person_id = null`,
     `profile_id = null`, `suggested_id = null` и заполненным
     `speaker_local_label`, чтобы реплики не потерялись;
   - `speakers` не больше 256 (лимит схемы); `local_label` проходит
     проверку формата.

5. **Реплики и слова экспортируются полностью и согласованно.**
   - `segments` — все реплики встречи, отсортированные по `start_ms`,
     `end_ms`, `local_label` (не по `id`, чтобы порядок не зависел от
     вставок);
   - `speaker_local_label` существует в `speakers[]`, `speaker_id` совпадает
     с `speakers[].id` для этой метки (или оба `null`); висячая метка —
     `export_inconsistent`, а не молчаливая потеря текста;
   - `text` сохраняется как есть; `words` — массив с `text`, `start_ms`,
     `end_ms`, `confidence`; без слов — пустой массив;
   - `end_ms > start_ms`; слова не выходят за границы реплики; нарушение —
     `export_inconsistent`;
   - порядок слов сохраняется; дубликаты не удаляются и не сортируются
     повторно.

6. **Проверка готовности и защита от гонок.** Экспорт разрешён только при
   `meetings.status = ready` и отсутствии активного job (`pending`,
   `running` или ждущего ретрая `failed`). Иначе — `meeting_busy` для
   активного job и `meeting_not_ready` для `imported`/`processing`/`failed`.
   Все чтения (`meeting`, `speakers`, `people`, `segments`, `settings`,
   `jobs`) делаются в одном `db.with_conn`-замыкании; файл собирается в
   памяти и только потом пишется. Это даёт согласованный снимок и не
   держит мьютекс во время записи на диск.

7. **Markdown — чистая детерминированная функция от JSON и локали.**
   `render_markdown(&TranscriptExport, ExportLocale) -> String` не читает
   часы, БД и файлы. Одинаковый JSON + локаль дают байт-в-байт одинаковый
   Markdown. Структура:
   - заголовок `# {title}`, при пустом title — локализованная заглушка;
   - метаданные: встреча (`id`), дата, длительность, язык;
   - секция спикеров: `- \`SPK_00\` — Person A (\`spk_0001\`)`; для
     неизвестных — `Неизвестный спикер (SPK_02)` / `Unknown speaker
     (SPK_02)`; для `new` без имени — `spk_XXXX`;
   - секция транскрипта: `[ЧЧ:ММ:СС] Имя: текст`, по одной реплике на
     строку, в порядке `segments`;
   - `ЧЧ:ММ:СС` — часы могут быть больше 99; минуты/секунды всегда две
     цифры;
   - переводы строк и управляющие символы в имени/тексте схлопываются в
     пробел; Markdown-спецсимволы экранируются, чтобы текст не ломал
     структуру;
   - файл заканчивается одним `\n`. Локализованные подписи (заголовки,
     «Неизвестный спикер», метаданные) задаются в `markdown.rs`; это не
     UI-i18n, потому что рендер выполняется в Rust.

8. **Запись файлов — только в выбранный каталог и только под фиксированными
   именами.** `export_meeting` получает каталог из диалога. Проверяется, что
   это существующий каталог; путь канонизируется. Имена —
   `<meeting_id>.transcript.json` и `<meeting_id>.transcript.md`, где
   `meeting_id` уже прошёл `validate_meeting_id`; никаких заголовков в имени
   файла. Существующие цели перезаписываются, но symlink, каталог или
   не-регулярный файл на месте цели — `export_directory_invalid`.
   Сначала оба файла пишутся в `<name>.part`, затем переименовываются поверх
   цели (на Windows — с предварительным удалением существующей цели); при
   ошибке `.part` удаляется best-effort. Абсолютные пути не логируются и не
   возвращаются во frontend.

9. **Результат и ошибки безопасны.** `ExportResult { json_file,
   markdown_file }` содержит только имена файлов (camelCase). Новые коды:
   `meeting_not_ready`, `export_directory_invalid`, `export_write_failed`,
   `export_inconsistent`. Существующие `meeting_not_found`, `meeting_busy`,
   `invalid_meeting_id`, `database_error` переиспользуются. `UiError`
   остаётся `{ code }`; текст ошибки файловой системы, путь и содержимое
   транскрипта не сериализуются и не логируются.

10. **Новых зависимостей и UI-библиотек нет.** Используются существующие
    `serde`, `serde_json`, `rusqlite`, `tauri-plugin-dialog`, React, zustand
    и i18next. `tauri-plugin-fs` не добавляется, `dialog:allow-save` не
    включается: каталог выбирается через уже разрешённый `open`. Новые
    миграции — только `0003_meeting_provenance.sql`.

11. **Экспорт не меняет данные.** Ни `meetings`, ни `meeting_speakers`, ни
    `segments`, ни `people`, ни `voice_profiles`, ни `jobs`, ни история не
    пишутся. Экспорт — read-only операция; повторный экспорт даёт тот же
    JSON (кроме `exported_at`) и тот же Markdown.

12. **`superseded` и висячие ссылки не прощают молча.** Если после
    merge/split/удаления человека в БД остался `superseded`-кластер или
    реплика ссылается на отсутствующую метку, экспорт завершается
    `export_inconsistent` с диагностикой только для логов (без текста
    транскрипта). Это лучше, чем отдать агенту повреждённый контракт.

## Объём работ

### 1. Провенанс диаризации: миграция и репозиторий

`src-tauri/migrations/0003_meeting_provenance.sql`:

```sql
-- Model provenance does not exist in schema v1. Old meetings get NULL.
ALTER TABLE meetings ADD COLUMN diarization_model TEXT;
ALTER TABLE meetings ADD COLUMN diarization_version TEXT;
```

`src-tauri/src/db/migrations.rs`:

- добавить `PROVENANCE_SQL` и третью миграцию в `Migrations::new`;
- обновить тесты версии схемы с 2 на 3; добавить тест, что v2-база
  апгрейдится до v3 и старые встречи получают `NULL`/`NULL`.

`src-tauri/src/db/models.rs`:

- в `Meeting` добавить `pub diarization_model: Option<String>` и
  `pub diarization_version: Option<String>`; `Debug` остаётся безопасным.

`src-tauri/src/db/meetings.rs`:

- включить новые колонки во все `SELECT` (`get`, `list`, cleanup-выборки,
  если они читают строку) и в `meeting_from_row`;
- `NewMeeting` не расширять: новые встречи создаются с `NULL`, это
  нормально;
- добавить
  `MeetingsRepo::update_diarization_metadata(conn, id, model: &str,
  version: &str) -> DbResult<()>`; пустые значения — `DbError::invalid`,
  ошибка не содержит путей; `updated_at` у встречи нет, поэтому это просто
  `UPDATE`.

`src-tauri/src/queue/pipeline.rs`:

- после `executor.diarize()` и до `register_diarization` сохранить
  `diarization.model.segmentation_model` и
  `diarization.model.model_version` через
  `MeetingsRepo::update_diarization_metadata`;
- вызов делать и при `already_registered`, чтобы повторный прогон мог
  заполнить провенанс старой встречи;
- ошибка записи провенанса — `PipelineError::Db`, как остальные записи
  стадии; она ретраится очередью.

Тесты:

- миграция v2 → v3 не трогает существующие встречи;
- `update_diarization_metadata` пишет значения и видна через `get`/`list`;
- пайплайн с синтетическим `DiarizationModel` сохраняет
  `segmentation_model`/`model_version` в `meetings`, включая повторный
  прогон с уже зарегистрированными кластерами;
- старые тесты `Meeting`/`NewMeeting` компилируются; литералы `Meeting` не
  используются, поэтому правок минимум.

### 2. Rust-модуль `export`

Создать `src-tauri/src/export/` и `pub mod export;` в `lib.rs`:

```text
export/
  mod.rs        публичные типы, build_export, write_export
  transcript.rs TranscriptExport и serde-модели схемы v1
  markdown.rs   render_markdown + экранирование/форматирование
  files.rs      проверка каталога и атомарная запись пары файлов
  error.rs      ExportError, ExportResult
  tests.rs
```

`export/transcript.rs`:

```rust
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct TranscriptExport {
    pub version: u32,                 // 1
    pub exported_at: String,
    pub generator: Generator,
    pub meeting: MeetingExport,
    pub speakers: Vec<SpeakerExport>,
    pub segments: Vec<SegmentExport>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Generator {
    pub app: String,
    pub app_version: String,
    pub asr: Option<AsrInfo>,
    pub diarization: Option<DiarizationInfo>,
    pub embedding: EmbeddingInfo,
}
```

- поля `AsrInfo { provider, model, version }`,
  `DiarizationInfo { model, version }`,
  `EmbeddingInfo { model, version, dim }`,
  `MeetingExport { id, title, date, started_at, duration_ms, language }`,
  `SpeakerExport { local_label, id, person_id, name, status, speech_ms,
  confidence, suggested_id, profile_id }`,
  `SegmentExport { start_ms, end_ms, speaker_local_label, speaker_id, text,
  words }`, `WordExport { text, start_ms, end_ms, confidence }`;
- везде `#[serde(rename_all = "snake_case")]`; `Option` сериализуется в
  `null`, пустой массив — в `[]`;
- `Debug` у `TranscriptExport`, `SpeakerExport` и `SegmentExport` ручной:
  только идентификаторы, количества и таймкоды, без `text`/`words`, чтобы
  транскрипт не попадал в логи через `{:?}`;
- `TranscriptExport` не содержит `audio_path`, `embedding`, `turns`,
  `runner_up`, `margin`, `candidates`, SQL и путей.

`export/mod.rs`:

```rust
pub fn build_export(
    db: &Database,
    meeting_id: &str,
    exported_at: &str,
) -> ExportResult<TranscriptExport>;

pub fn write_export(
    directory: &Path,
    meeting_id: &str,
    transcript: &TranscriptExport,
    locale: ExportLocale,
) -> ExportResult<ExportFiles>;
```

- `ExportLocale` — `Ru`/`En`, разбор из `"ru"`/`"en"` (неизвестное значение
  считается `En`, UI всё равно присылает только два варианта);
- `ExportFiles { json_file, markdown_file }` — только имена файлов;
- `build_export`:
  1. валидирует `meeting_id` и `exported_at` (канонический RFC 3339);
  2. в одном `db.with_conn` читает `Meeting`, последний job, активные
     кластеры (`status != superseded`), `people` для связанных,
     `segments`, `SettingsRepo::active_model`;
  3. проверяет отсутствие активного job и `status = ready`;
  4. собирает `generator` по правилам выше; проверяет единые
     `model`/`model_version`/`dim` у кластеров; при отсутствии кластеров
     берёт `active_model`;
  5. собирает `speakers` с проверкой статусов и ссылок; сортирует;
  6. собирает `segments` с проверкой меток и границ слов; сортирует;
  7. проверяет `speakers.len() <= 256`, формат `local_label`, непустые
     `spk_`/`vp_` там, где они обязаны быть;
  8. возвращает `TranscriptExport`.
- `build_export` не пишет в БД и не трогает файловую систему.

`export/error.rs`:

```rust
pub enum ExportError {
    MeetingNotFound,
    MeetingBusy,
    MeetingNotReady,
    Inconsistent(&'static str),
    InvalidDirectory,
    WriteFailed,
    Db(DbError),
}

pub type ExportResult<T> = Result<T, ExportError>;
```

- `Display`/`Debug` не содержат текста транскрипта, имён, путей и векторов;
  `Inconsistent` хранит только статическую причину для лога;
- маппинг в `UiError` — в `commands/error.rs`:
  `MeetingNotFound → meeting_not_found`, `MeetingBusy → meeting_busy`,
  `MeetingNotReady → meeting_not_ready`,
  `Inconsistent → export_inconsistent`,
  `InvalidDirectory → export_directory_invalid`,
  `WriteFailed → export_write_failed`, `Db → database_error`.

`export/markdown.rs`:

- `render_markdown(&TranscriptExport, ExportLocale) -> String` — чистая
  функция;
- отдельные помощники `render_timestamp(ms)`, `render_speaker_name`,
  `escape_markdown`, `collapse_whitespace`; они покрыты unit-тестами без БД;
- нейтральное форматирование: заголовки `##`, маркеры `-`, обратные кавычки
  вокруг `local_label`; имя и текст экранируются; переводы строк в тексте
  схлопываются в пробел;
- никаких абсолютных путей, `exported_at` и `generator` в Markdown (JSON
  остаётся источником провенанса);
- тесты: пустой title, `title = null`, имена с `* _ [ ] \`` и переводами
  строк, пустой текст реплики, часы > 99, RU/EN-подписи, отсутствие
  висячих пробелов, завершающий `\n`, побайтовая детерминированность.

`export/files.rs`:

- `validate_directory(path: &Path) -> ExportResult<PathBuf>`:
  `symlink_metadata`/`metadata`, регулярный каталог, канонизация; иначе
  `InvalidDirectory`;
- `target_path(dir, meeting_id, extension)`: только `meeting_id` из
  проверенного значения; запрет `/`, `\`, `..`, NUL и пустой строки
  повторно через `validate_meeting_id`; имена
  `<meeting_id>.transcript.json` / `.md`;
- `write_pair`:
  1. проверить цели: если существуют и являются symlink/каталогом/не
     регулярным файлом — `InvalidDirectory`;
  2. сериализовать JSON (`serde_json::to_vec_pretty`, добавить `\n`) и
     Markdown в память;
  3. записать оба `.part` (create/truncate), `sync_all` best-effort;
  4. переименовать JSON, затем Markdown поверх целей; на Windows при
     существующей цели — удалить её после успешной подготовки `.part` и
     переименовать;
  5. при ошибке удалить `.part` best-effort и вернуть `WriteFailed`;
  6. вернуть только имена файлов, не пути.
- ошибки `std::io` не оборачиваются в текст с путём; лог — только
  статический код/`io::ErrorKind`.

### 3. Команды и DTO

`src-tauri/src/commands/dto.rs`:

```rust
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    pub json_file: String,
    pub markdown_file: String,
}
```

- поля — только имена файлов; `Debug` безопасен.

`src-tauri/src/commands/service.rs`:

```rust
pub fn export_meeting(
    db: &Database,
    meeting_id: &str,
    directory: &Path,
    locale: &str,
    now: &str,
) -> Result<ExportResult, UiError>;
```

- `now` передаёт вызывающий (Tauri-команда — `queue::now_rfc3339`);
- сервис вызывает `export::build_export` и `export::write_export`;
- проверка каталога и запись — в `export`; сервис не логирует путь;
- `MeetingBusy` проверяется до записи файлов;
- экспорт синхронный: файлы небольшие, а тяжёлых вычислений нет.

`src-tauri/src/commands/mod.rs`:

```text
export_meeting(meetingId, directory, locale) -> ExportResult
```

- команда достаёт `Database` из state и вызывает сервис;
- новых permissions и плагинов нет;
- команда регистрируется в `lib.rs`.

`src-tauri/src/commands/error.rs`:

- добавить `MeetingNotReady`, `ExportDirectoryInvalid`, `ExportWriteFailed`,
  `ExportInconsistent` и `From<ExportError>`;
- коды: `meeting_not_ready`, `export_directory_invalid`,
  `export_write_failed`, `export_inconsistent`;
- `ExportError::Db` → `database_error`, остальные — по таблице выше.

### 4. Frontend

`src/features/meetings/types.ts`:

- `ExportResult { jsonFile: string; markdownFile: string }`;
- новые коды ошибок в `uiErrorCodes`: `meeting_not_ready`,
  `export_directory_invalid`, `export_write_failed`,
  `export_inconsistent`.

`src/features/meetings/api.ts`:

```ts
export async function chooseExportDirectory(): Promise<string | null>
export function exportMeeting(
  meetingId: string,
  directory: string,
  locale: "ru" | "en",
): Promise<ExportResult>
```

- `chooseExportDirectory` использует `open({ multiple: false,
  directory: true })`; отмена возвращает `null`;
- `exportMeeting` вызывает `invoke("export_meeting", { meetingId,
  directory, locale })`.

`src/features/meetings/useMeetingsStore.ts`:

- `exporting: boolean`;
- `exportResult: { meetingId: string; jsonFile: string; markdownFile: string }
  | null`;
- `exportSelected(directory: string, locale: "ru" | "en"):
  Promise<boolean>`;
  - `selectedId` обязателен; на время операции `exporting = true`,
    `error = null`, `exportResult = null`;
  - при успехе `exportResult` заполняется именем файлов и `selectedId`;
    `detail` не перезагружается — экспорт read-only;
  - при ошибке — `errorCodeFrom(error)`, результат очищается;
  - в `finally` `exporting = false`;
- при смене встречи (`selectMeeting`) `exportResult` сбрасывается, чтобы
  сообщение не показывалось на другой карточке;
- `error` остаётся общим каналом ошибок; отдельного `exportError` не
  добавлять.

`src/features/meetings/MeetingDetail.tsx`:

- кнопка «Экспорт» в строке действий рядом с «Запустить»/«Отменить»;
- кнопка доступна только для `meeting.status === "ready"` и
  `!job?.active` и `!exporting`; при `processing`/`imported`/`failed` —
  disabled с подсказкой (title/aria-describedby) о готовности; во время
  экспорта — disabled и текст «Экспорт…»;
- обработчик: `chooseExportDirectory()`; если каталог выбран —
  `exportSelected(directory, language)`, где `language` — `ru`/`en` из
  `i18n.language`;
- при успехе — сообщение `role="status"` под шапкой: «Экспортировано:
  `<jsonFile>` и `<markdownFile>`»; при ошибке errors-баннер уже показывает
  `error`;
- после смены встречи сообщение скрывается (см. store);
- никаких абсолютных путей в тексте.

`src/i18n/locales/ru.json`, `en.json`:

- `actions.export`, `actions.exporting`;
- `meetings.exportSuccess` (или `exportDone`) с интерполяцией имён файлов,
  `meetings.exportNotReady`, `meetings.exportHint`;
- `errors.meeting_not_ready`, `errors.export_directory_invalid`,
  `errors.export_write_failed`, `errors.export_inconsistent`;
- одинаковый набор ключей; `npm run i18n:check` проходит; хардкода строк
  в компонентах нет.

### 5. Тесты

Rust (`export/tests.rs`, `commands/tests.rs`, `db/`, `queue/tests.rs`):

- JSON-структура: `version = 1`, наличие `exported_at`/`generator`/
  `meeting`/`speakers`/`segments`, `snake_case`, нет лишних полей;
- `generator`: app/version, ASR из `meetings`, `asr = null` без
  provider/model, диаризация из новых полей, `embedding` из кластеров,
  fallback на `active_model`, `export_inconsistent` без модели;
- `speakers`: `superseded` исключён; порядок по первому turn'у и метке;
  `auto`/`confirmed`/`new` имеют `id = person_id` и корректный
  `profile_id`; `needs_review` имеет `suggested_id` и `id = null`;
  `unknown`/`rejected` — все ссылки `null`; `name` берётся из `people` и
  может быть `null`; `auto` без confidence/profile — `export_inconsistent`;
- `segments`: слова сохранены, порядок детерминирован, `speaker_id`
  совпадает с меткой; fallback-реплика без слов даёт `words = []`;
  висячая метка и слово вне реплики — `export_inconsistent`;
- `exported_at` используется ровно переданный; повторный `build_export`
  с тем же `now` даёт одинаковый JSON;
- статусы: `imported`/`processing`/`failed` → `meeting_not_ready`; активный
  job → `meeting_busy`; `ready` без job — успех;
- `write_export`: временный каталог, оба файла с ожидаемыми именами,
  JSON парсится и повторно проходит те же инварианты, Markdown начинается
  с заголовка и содержит реплики; повторная запись перезаписывает файлы;
  symlink/каталог на месте цели и не-каталог в аргументе —
  `export_directory_invalid`; ошибка записи не оставляет `.part`;
- Markdown: RU/EN, title `null`, экранирование, часы > 99, пустой текст,
  отсутствие `exported_at`, побайтовая детерминированность;
- DTO: `ExportResult` сериализуется в `camelCase`, содержит только имена
  файлов; `UiError` — только `code`; новые коды покрыты маппингом;
- миграция v3 и `update_diarization_metadata`; пайплайн пишет провенанс;
- тесты не требуют ONNX, ASR, реальных аудио и сети: синтетические
  `Meeting`, `MeetingSpeaker`, `Person`, `Segment` в in-memory SQLite.

Frontend (Vitest + Testing Library, mock `invoke` и `open`):

- кнопка «Экспорт» видна для `ready` и disabled для `imported`/
  `processing`/`failed`;
- клик вызывает `open` с `directory: true`; отмена не вызывает команду;
- успешный экспорт показывает сообщение с обоими именами файлов и
  очищает его при смене встречи;
- `export_directory_invalid`/`export_write_failed`/
  `export_inconsistent`/`meeting_not_ready` показываются локализованно;
- во время `exporting` кнопка disabled и повторный клик не отправляет
  второй запрос;
- `App.test.tsx` и `MeetingsScreen.test.tsx` проходят; новые ключи есть в
  RU/EN.

### 6. Документы

- `docs/adr/0010-export-in-rust.md` — почему сборка и Markdown в Rust,
  почему `src/core/render` не создаётся, как строится `generator`, почему
  `superseded` исключён, как проверяются ссылки, как пишутся файлы и
  почему экспорт запрещён во время job;
- `PROJECT.md` §4 (слой `export/`, Markdown в Rust), §5 (провенанс
  `meetings.diarization_*`, DTO `ExportResult`), §6 (правила сборки и
  рендера), §7 (приватность: нет путей/эмбеддингов/ключей), §9 (статус,
  ссылка на это задание), §14 (журнал решений — после выполнения);
- `docs/speaker-identity.md` §13 — отметить реализацию, уточнить слова в
  `segments`, `exported_at`, локаль Markdown и отсутствие
  `superseded`;
- `docs/schemas/README.md` — указать, что инварианты 1–4 и 15 проверяются
  Rust-тестами `export`; при необходимости добавить `check-jsonschema`
  в проверку;
- README EN/RU — что уже работает: экспорт `transcript.json` и
  `transcript.md` для агентов;
- `CHANGELOG.md` — запись в `Unreleased`;
- `AGENTS.md` — TASK-019 DONE, следующая TASK-020, ссылка на это задание;
- этот файл — статус, результат, проверки, handoff.

## Вне объёма

- Импорт старых `transcript.json` из `meeting-worker`, субтитры
  SRT/VTT/PDF, пакетный экспорт нескольких встреч, выбор форматов,
  копирование в буфер обмена, шаблоны Markdown.
- Настройки, онбординг, выбор моделей, изменение `audio_retention_days` и
  миграция `stale`-профилей — TASK-020.
- Экспорт `failed`/`processing` встреч и частичных данных.
- Повторный ASR, диаризация, матчинг, выравнивание или пересчёт
  `segments` во время экспорта.
- Отдача во frontend `words_json`, эмбеддингов, `audio_path`, SQL, URL ASR
  и ключей.
- LLM-анализ, саммари, решения и задачи; облачные вызовы и телеметрия.
- Новые зависимости, `tauri-plugin-fs`, `dialog:allow-save`, новые права
  capability.
- Реальные аудио, имена, PII, ключи, эмбеддинги, базы и абсолютные пути в
  git.

## Definition of Done

- [x] Для готовой встречи `export_meeting` строит `transcript.json` строго
      по схеме v1: `version`, `exported_at`, `generator`, `meeting`,
      `speakers`, `segments`, слова и стабильные `spk_XXXX`.
- [x] `superseded`-кластеры не экспортируются; `auto`/`confirmed`/`new`
      имеют `id = person_id`, `needs_review` — `suggested_id`,
      `unknown`/`rejected` — `null`-ссылки; висячие метки и битые статусы
      дают `export_inconsistent`, а не повреждённый файл.
- [x] `generator` берёт версию приложения, ASR из `meetings`, модель и
      версию диаризации из нового провенанса, модель/версию/размерность
      эмбеддингов из кластеров; старые встречи без провенанса дают
      `diarization = null`.
- [x] Markdown детерминированно рендерится из JSON на RU и EN: заголовок,
      метаданные, легенда спикеров, реплики `[ЧЧ:ММ:СС] Имя: текст`;
      переводы строк и Markdown-символы не ломают структуру.
- [x] Оба файла `<meeting_id>.transcript.json` и
      `<meeting_id>.transcript.md` пишутся в выбранный каталог; symlink,
      каталог и нерегулярный файл на месте цели отклоняются; абсолютные
      пути не покидают Rust.
- [x] Экспорт запрещён при активном job (`meeting_busy`) и для
      `imported`/`processing`/`failed` (`meeting_not_ready`); данные
      читаются одним снимком, экспорт ничего не меняет в БД.
- [x] UI: кнопка «Экспорт», выбор каталога через существующий
      `dialog:allow-open`, disabled во время экспорта и для неготовой
      встречи, локализованные успех и ошибки, сброс сообщения при смене
      встречи.
- [x] RU/EN покрывают все новые строки; `npm run i18n:check` проходит.
- [x] Rust- и frontend-тесты покрывают JSON, Markdown, файлы, ошибки, DTO,
      UI и миграцию; ONNX, ASR, сеть и реальные записи не нужны.
- [x] `npm run ci`, `cargo fmt --check`, `cargo clippy -D warnings`,
      `cargo check`, `cargo test`, `npm run tauri build -- --no-bundle`
      проходят.
- [x] ADR 0010, `PROJECT.md`, `docs/speaker-identity.md`,
      `docs/schemas/README.md`, README EN/RU, CHANGELOG, `AGENTS.md` и
      результат задачи обновлены.
- [x] В git нет реальных аудио, транскриптов, имён, PII, эмбеддингов, баз,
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

Дополнительно, на синтетической готовой встрече:

- нажать «Экспорт», выбрать каталог; убедиться, что появились
  `<meeting_id>.transcript.json` и `<meeting_id>.transcript.md`;
- проверить JSON: нет `audio_path`, `embedding`, `turns`, SQL, URL ASR,
  ключей и абсолютных путей; `person_id` совпадает с `id`; нет
  `superseded`; `speaker_local_label` у реплик существует в `speakers`;
- открыть Markdown в RU и EN: заголовок, метаданные, легенда, реплики,
  неизвестные спикеры и экранирование выглядят корректно; повторный
  экспорт даёт тот же текст;
- попробовать экспорт во время обработки и до запуска: кнопка disabled,
  команда возвращает `meeting_busy`/`meeting_not_ready`;
- выбрать каталог, где целевой файл — symlink или каталог: ошибка
  `export_directory_invalid`, файлы не повреждены;
- проверить, что экспорт не изменил `meetings.status`, `jobs`, кластеры,
  реплики, людей, профили и историю.

## Риски

| Риск | Митигация |
|---|---|
| Старые встречи не имеют модели диаризации | новые поля nullable; `diarization = null` допустим схемой; новые прогоны заполняют провенанс; догадки из runtime запрещены |
| JSON получается большим из-за слов | это контракт для агентов; слов меньше, чем аудио; pretty-print остаётся читаемым; сжатие — вне задачи |
| В БД остались висячие метки после ручных правок | экспорт проверяет ссылки и возвращает `export_inconsistent`, а не теряет текст; тесты на merge/split/delete |
| Воркер меняет встречу во время экспорта | проверка job/status и один `with_conn`-снимок; файл собирается в памяти; экспорт read-only |
| Разные модели эмбеддингов у кластеров одной встречи | проверка единой тройки `model`/`version`/`dim`; иначе `export_inconsistent`; миграция моделей — TASK-020 |
| Markdown ломается от имён/текста с разметкой | экранирование и схлопывание whitespace; unit-тесты на спецсимволы и переводы строк |
| Запись пары файлов не атомарна на Windows | оба `.part` готовятся заранее, затем переименование; при ошибке `.part` удаляется, следующий экспорт перезаписывает |
| Symlink на месте цели пишет вне каталога | проверка `symlink_metadata`; symlink/каталог/нерегулярный файл отклоняются |
| Абсолютный путь утекает в UI или лог | `ExportResult` содержит только имена; ошибки — `{ code }`; `Debug` без путей и текста |
| Пользователь экспортирует неготовую встречу | `meeting_not_ready`; UI disabled с подсказкой; тест на все статусы |

## Этапы выполнения

1. Миграция `0003_meeting_provenance.sql`, поля `Meeting`, SELECT/row
   mapping, `update_diarization_metadata`, запись провенанса в пайплайне;
   тесты миграции и пайплайна.
2. `export/transcript.rs` + `build_export`: чтение одним снимком, гейты
   `ready`/`meeting_busy`, `generator`, спикеры, реплики, проверки
   инвариантов; Rust-тесты на синтетической БД.
3. `export/markdown.rs`: RU/EN-рендер, экранирование, таймкоды,
   детерминированность; unit-тесты.
4. `export/files.rs` + `export_meeting` в сервисе/команде/DTO/ошибках;
   тесты записи, каталога, symlink и результата.
5. Frontend: `types.ts`, `api.ts`, store (`exporting`/`exportResult`),
   кнопка и сообщение в `MeetingDetail`, i18n; frontend-тесты.
6. ADR 0010, PROJECT/identity-документы/schemas README/README/CHANGELOG/
   AGENTS; ручные проверки экспорта и приватности.
7. Полный CI, проверка git на секреты/данные, результат и коммит.

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md §3–§7/§9/§14, docs/speaker-identity.md
§1/§2/§6/§12/§13/§14, docs/schemas/README.md,
docs/schemas/transcript.schema.json, docs/schemas/examples/transcript.example.json,
docs/adr/0002-identity-in-rust.md, docs/adr/0006-ui-commands-and-worker.md,
docs/adr/0007-speaker-review-in-rust.md, docs/adr/0008-people-directory-in-rust.md,
docs/adr/0009-cluster-edits-in-rust.md и tasks/TASK-018-merge-split-unmatch.md.
Выполни TASK-019: экспорт transcript.json и transcript.md. Добавь
миграцию 0003 с моделью/версией диаризации и запись провенанса в пайплайне,
Rust-модуль export (сборка JSON v1, проверки статусов/ссылок,
детерминированный Markdown RU/EN, атомарная запись пары файлов), DTO
ExportResult, команду export_meeting, выбор каталога через существующий
dialog:allow-open, кнопку «Экспорт» и локализованные сообщения, тесты,
ADR 0010 и документы. Экспортируй только ready-встречи без активного job,
исключай superseded, сохраняй words и стабильные spk_XXXX, не отдавай во
frontend audio_path, эмбеддинги, SQL, URL ASR, ключи и абсолютные пути.
Не добавляй импорт старых транскриптов, настройки, выбор моделей, LLM,
облако, tauri-plugin-fs, dialog:allow-save, реальные данные, PII и секреты.
Работай этапами из файла задачи, после каждого этапа обновляй «Состояние
(handoff)» и коммить. Прогони npm run ci, cargo fmt/clippy/check/test и
сборку Tauri.
```

## Состояние (handoff) — DONE

Реализовано:

- миграция `0003_meeting_provenance.sql` (`meetings.diarization_model`,
  `diarization_version`), поля `Meeting`, SELECT/row mapping,
  `MeetingsRepo::update_diarization_metadata` и запись провенанса в
  `queue::pipeline` после успешной диаризации (включая повторный прогон с уже
  зарегистрированными кластерами);
- Rust-модуль `src-tauri/src/export/`: `transcript.rs` (модели схемы v1),
  `mod.rs` (`build_export` из одного `with_conn`-снимка, гейты
  `ready`/`meeting_busy`, `generator`, спикеры, реплики, проверки),
  `markdown.rs` (детерминированный RU/EN-рендер), `files.rs` (каталог,
  фиксированные имена, `.part` + rename), `error.rs` (безопасные коды);
- команда `export_meeting`, DTO `ExportResult`, маппинг новых кодов
  `meeting_not_ready`/`export_directory_invalid`/`export_write_failed`/
  `export_inconsistent`;
- frontend: `chooseExportDirectory`/`exportMeeting`, `exporting`/
  `exportResult`/`exportSelected`, кнопка «Экспорт» с disabled и подсказкой,
  локализованное сообщение об успехе и ошибки, сброс результата при смене
  встречи;
- тесты: Rust `export` (21), db/migration/provenance, команды/DTO; frontend
  (экспорт, отмена диалога, disabled, ошибки, in-flight, сброс сообщения);
- ADR 0010, `PROJECT.md`, `docs/speaker-identity.md` §13,
  `docs/schemas/README.md`, README EN/RU, CHANGELOG, `AGENTS.md`.

Проверено локально:

- `npm run ci` — lint, typecheck, 49 frontend-тестов, i18n, build;
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo check --all-targets`, `cargo test --all-targets` — 298 тестов
  прошли, 1 ONNX-тест ignored;
- `npm run tauri build -- --no-bundle` — бинарник собран.

В текущем окружении не было системных GTK/WebKit dev-пакетов; для локального
прогона Rust/Tauri использованы временные `pkg-config` stub'ы, указывающие на
установленные runtime-библиотеки. В CI используются настоящие пакеты из
`.github/workflows/ci.yml`.

Следующий шаг — TASK-020 (настройки и модели).
