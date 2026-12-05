# TASK-014 — IMPL: retention аудио + cleanup

Status: DONE
Type: IMPL (локальная политика хранения и удаление нормализованного аудио; без
UI, Tauri-команд и фонового таймера)
Оценка: 1–2 дня
Зависимости: TASK-007 (`meetings.audio_path`, `meetings.audio_delete_after`,
`settings`, `MeetingsRepo`), TASK-008 (`AudioImporter`, app data `audio/`),
TASK-013 (`queue`/`jobs`, каноническое UTC-время)
Приоритет: следующий после TASK-013

## Цель

Добавить Rust-модуль `retention`, который:

- хранит настройку `audio_retention_days` (по умолчанию 7 дней, `0` — не
  удалять автоматически);
- умеет посчитать дедлайн `audio_delete_after` для новой встречи;
- при старте приложения и по явному вызову удаляет нормализованный WAV,
  у которого истёк `audio_delete_after`;
- после удаления очищает `meetings.audio_path`, но сохраняет транскрипт,
  сегменты, эмбеддинги, профили, людей и историю;
- не трогает встречи, которым аудио ещё нужно пайплайну;
- убирает осиротевшие `audio/<meeting_id>.wav` и старые
  `audio/<meeting_id>.wav.part`, оставшиеся после сбоя импорта;
- безопасно работает с файловой системой: удаляет только регулярные файлы
  внутри app data `audio/`, путь строится из проверенного `meeting_id`, а не
  из `audio_path`;
- остаётся идемпотентным и тестируемым на временных каталогах и in-memory
  SQLite, без реальных записей, ffmpeg, моделей и PII.

Задача — только retention и cleanup. UI настроек, Tauri-команды, фоновый
планировщик, удаление встреч/людей/эмбеддингов, split после удаления аудио и
импорт/экспорт остаются другим задачам.

## Текущее состояние

- TASK-007 создал `meetings.audio_path` и `meetings.audio_delete_after`
  (`TEXT NULL`), `MeetingsRepo::update_audio_delete_after` и таблицу
  `settings(key, value_json)`. Значения по умолчанию есть только у ключей
  identity; `audio_retention_days` пока отсутствует.
- TASK-008 реализовал `AudioImporter`: атомарная запись
  `<app_data>/audio/<meeting_id>.wav`, `.part` при ошибке удаляется, исходный
  файл не копируется и не удаляется. Публично доступен `audio_dir()`.
  Операций удаления и очистки в модуле нет.
- TASK-013 добавил `queue`: `jobs` со статусами `pending`/`running`/`done`/
  `failed`/`cancelled`, `JobsRepo::active_for_meeting` (pending, running или
  failed с `next_retry_at`) и канонические UTC-строки
  `YYYY-MM-DDTHH:MM:SSZ`; `queue::now_rfc3339()` уже используется в
  `src-tauri/src/lib.rs`.
- `lib.rs` в `setup` открывает БД, вызывает `recover_interrupted`, кладёт в
  state `Database` и `AudioImporter`, создаёт `Option<AsrClient>`/
  `Option<Diarizer>`. Модуля `retention` нет, cleanup при старте не
  выполняется.
- Tauri-команд, capabilities и frontend-вызова для удаления аудио нет.
- Реальных аудио, транскриптов, имён, PII, абсолютных путей и баз в git нет.

Перед началом прочитать:

- `AGENTS.md` — правила, команды, безопасность;
- `PROJECT.md` §4–§7, §9 — слои, данные, пайплайн, приватность, roadmap;
- `docs/speaker-identity.md` §2, §2.1, §14 — `meetings`, инварианты,
  приватность и retention;
- `docs/adr/0002-identity-in-rust.md`, `docs/adr/0003-word-alignment-in-rust.md`,
  `docs/adr/0004-queue-in-rust.md` — почему локальные операции живут в Rust;
- `tasks/TASK-007-sqlite-schema.md`, `tasks/TASK-008-audio-import-ffmpeg.md`,
  `tasks/TASK-013-queue-jobs-retries.md`;
- `src-tauri/src/audio/`, `src-tauri/src/db/meetings.rs`,
  `src-tauri/src/db/settings.rs`, `src-tauri/src/db/jobs.rs`,
  `src-tauri/src/queue/`, `src-tauri/src/lib.rs`.

## Зафиксированные решения

- **Реализация — Rust `src-tauri/src/retention/`.** Модуль одновременно
  работает с SQLite и файловой системой, вызывается из Tauri `setup` и должен
  быть доступен фоновому слою. Причины и альтернативы —
  `docs/adr/0005-audio-retention-in-rust.md`. `src/core/retention/` не
  создаётся.
- **Схема БД не меняется.** `meetings.audio_delete_after` — авторитетный
  дедлайн встречи, `meetings.audio_path` — признак наличия аудио. После
  успешного удаления файла `audio_path = NULL`, а `audio_delete_after`
  сохраняется как аудит. Новая миграция и колонка `audio_deleted_at` не
  нужны: идемпотентность обеспечивается `audio_path IS NOT NULL`.
- **Настройка `audio_retention_days`.** JSON-число в `settings`; отсутствие
  ключа означает `7`. Допустимо `0..=3650`, где `0` полностью выключает
  автоматическое удаление по retention. Отрицательные, дробные и слишком
  большие значения — типизированная ошибка; cleanup в этом случае ничего не
  удаляет.
- **Глобальная настройка — только default для новых встреч.**
  `audio_delete_after` конкретной встречи авторитетен. Изменение настройки не
  переписывает существующие дедлайны; пер-встречный отказ —
  `audio_delete_after = NULL`. Массовый пересчёт при смене настройки — UI
  TASK-020, не TASK-014.
- **Формат времени — канонический UTC `YYYY-MM-DDTHH:MM:SSZ`**, как у
  `queue`. Сравнение — лексикографическое в SQLite; невалидный timestamp
  никогда не приводит к удалению. Для расчёта дедлайна переиспользовать
  `queue`-хелперы (`now_rfc3339`, `parse_rfc3339_ms`, `add_ms`), при
  необходимости сделав `queue::time` доступным внутри crate или вынеся чистые
  функции в общий `time`-модуль без изменения поведения.
- **Кто удаляется.** Только встречи с `audio_path IS NOT NULL`,
  `audio_delete_after IS NOT NULL` и `audio_delete_after <= now`, в статусе
  `ready` или терминальном `failed`, у которых нет активного job по правилам
  `JobsRepo::active_for_meeting`. `imported` и `processing` пропускаются:
  пайплайну ещё нужно аудио. `failed` с `next_retry_at` тоже пропускается.
- **Путь строится из `meeting_id`.** `validate_meeting_id` + имя
  `<meeting_id>.wav` внутри `audio_dir()`. Значение `audio_path` из БД не
  используется для удаления, чтобы ошибка в данных или подмена пути не
  привели к удалению произвольного файла. Абсолютные пути не попадают в
  ошибки.
- **Только регулярные файлы и только `audio/`.** Перед удалением проверить
  `symlink_metadata`: symlink, каталог и незнакомое имя пропускаются.
  Рекурсивного обхода и удаления по маске нет.
- **Порядок и идемпотентность.** Сначала удаляется файл, затем в отдельной
  транзакции очищается `audio_path`. Если файла уже нет — это успех
  (`missing`), `audio_path` очищается. Если удаление не удалось — БД не
  меняется, ошибка учитывается в отчёте, следующие встречи обрабатываются.
  Повторный запуск не удаляет ничего лишнего.
- **Осиротевшие файлы.** `audio/<valid_meeting_id>.wav`, для которого нет
  строки встречи или `audio_path IS NULL`, удаляется. `*.wav.part` удаляется
  только если имя соответствует `<valid_meeting_id>.wav.part` и файл старше
  `PARTIAL_MAX_AGE` (24 часа), чтобы не мешать активному импорту. Незнакомые
  имена, подкаталоги и symlink игнорируются.
- **Ничего, кроме аудио.** Не удаляются `segments`, `meeting_speakers`,
  `voice_profiles`, `people`, `jobs`, история, исходные файлы пользователя и
  БД. Эмбеддинги и транскрипты после retention остаются.
- **Cleanup при старте — best-effort.** Вызывается в Tauri `setup` после
  `recover_interrupted`; ошибка не прерывает запуск приложения. Tauri-команд,
  state, capabilities, frontend и фонового таймера в задаче нет.
- **Ошибки без данных.** `RetentionError` содержит meeting ID, статус и
  причину, но не абсолютные пути, текст транскрипта, эмбеддинги и PII.
  `Display`/`Debug` не печатают содержимое файлов.
- Новых зависимостей и изменений лицензий нет.

## Объём работ

### 1. Модуль и типы

```
src-tauri/src/retention/
  mod.rs        константы, RetentionSettings, CleanupReport, публичный API
  deadline.rs   deadline_for, проверка и разбор UTC-времени
  files.rs      безопасное удаление, обход audio/, orphan/partial cleanup
  error.rs      RetentionError, RetentionResult
  tests.rs      unit/integration тесты на tempdir + in-memory SQLite
```

Публичный API:

```rust
pub const DEFAULT_AUDIO_RETENTION_DAYS: u32 = 7;
pub const MAX_AUDIO_RETENTION_DAYS: u32 = 3650;
pub const PARTIAL_MAX_AGE_MS: i64 = 24 * 60 * 60 * 1_000;

pub struct RetentionSettings {
    pub audio_retention_days: u32,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CleanupReport {
    pub due: usize,
    pub deleted: usize,
    pub missing: usize,
    pub skipped: usize,
    pub failed: usize,
    pub orphans_removed: usize,
    pub partials_removed: usize,
}

/// `None`, если retention выключен (`0` дней).
pub fn deadline_for(now: &str, days: u32) -> RetentionResult<Option<String>>;

/// Прочитать настройку, удалить просроченное аудио и очистить осиротевшие
/// файлы. Ошибка верхнего уровня — только БД/настройка/невалидный `now`.
pub fn cleanup(
    db: &Database,
    audio_dir: &Path,
    now: &str,
) -> RetentionResult<CleanupReport>;
```

Допускается разделить `cleanup` на `purge_due_audio` и
`cleanup_orphans`/`cleanup_partials` с тестами по отдельности; внешний
контракт и отчёт должны остаться теми же.

### 2. Настройки и репозитории

`src-tauri/src/db/settings.rs`:

- `audio_retention_days(conn) -> DbResult<Option<u32>>` — отсутствие ключа
  возвращает `None`, битый JSON — типизированную ошибку;
- `set_audio_retention_days(conn, days)` — запись через upsert, проверка
  `0..=3650`.

`src-tauri/src/db/meetings.rs`:

- `clear_audio_path(conn, id)` — `audio_path = NULL`, ошибка `not_found` для
  неизвестной встречи;
- `list_audio_cleanup_candidates(conn, now) -> DbResult<Vec<...>>` — встречи
  по правилам выше: статус `ready`/`failed`, непустые `audio_path` и
  `audio_delete_after <= now`, `NOT EXISTS` активного job;
- `list_audio_references(conn) -> DbResult<Vec<(String, Option<String>)>>` —
  `id` и `audio_path` всех встреч для orphan-скана.

`JobsRepo::active_for_meeting` уже есть; критерий активного job в SQL должен
совпадать с ним (`pending`, `running`, `failed` + `next_retry_at`).

Чтение кандидатов и обновление `audio_path` выполнять короткими замыканиями
`Database::with_conn`, не удерживая mutex во время файловых операций.

### 3. Безопасное удаление и cleanup файлов

- `remove_audio_file(audio_dir, meeting_id) -> RetentionResult<Removal>`:
  проверить ID, собрать `audio_dir.join(format!("{meeting_id}.wav"))`,
  проверить, что родитель — именно `audio_dir`, `symlink_metadata` —
  регулярный файл, и удалить. `NotFound` — `Removal::Missing`; symlink,
  каталог и несовпадение имени — `Removal::Skipped`.
- `cleanup_orphans(db, audio_dir)`:
  - `read_dir` отсутствующего каталога — no-op;
  - `.wav` с валидным `meeting_id` и без ссылки в БД (`нет встречи` или
    `audio_path IS NULL`) — удалить;
  - `.wav.part` с валидным `meeting_id` и `modified` старше
    `PARTIAL_MAX_AGE_MS` — удалить;
  - всё остальное, включая symlink и подкаталоги, не трогать.
- Любая ошибка одного файла не прерывает общий проход; она увеличивает
  `failed`/`skipped` и не содержит пути.

### 4. Политика retention

- `deadline_for(now, days)`:
  - `days == 0` → `None`;
  - `1..=3650` → `now + days * 86_400_000` в каноническом UTC;
  - невалидный `now` или `days > MAX` → типизированная ошибка.
- `cleanup`:
  1. прочитать `audio_retention_days` (default 7), провалидировать;
  2. если `days > 0` — получить кандидатов и удалить файлы;
  3. очистить `audio_path` для удалённых и отсутствующих файлов;
  4. выполнить orphan/partial cleanup;
  5. вернуть `CleanupReport`.
- Если `days == 0`, просроченные файлы не удаляются, но orphan/partial
  cleanup выполняется: файлы без ссылки в БД всё равно бесполезны.
- `audio_path` очищается только после успешного удаления или подтверждённого
  отсутствия файла. Ошибка unlink оставляет запись для следующего запуска.

### 5. Интеграция

- `src-tauri/src/lib.rs`: `pub mod retention;`.
- В `setup`:
  - создать `let audio = AudioImporter::new(data_dir);`
  - после `recover_interrupted` вызвать
    `retention::cleanup(&database, &audio.audio_dir(), &queue::now_rfc3339())`;
  - ошибку не пробрасывать (best-effort), в вывод не попадают пути;
  - передать `audio` в `app.manage`.
- Tauri state, команды, capabilities и frontend не меняются.
- Приложение запускается без новых env-переменных и без аудио/моделей.

### 6. Тесты

Настройки и дедлайн:

- отсутствие ключа → 7; `set`/`get`; `0` выключает; `3650` допустим;
  `3651`, отрицательное и битый JSON отклоняются;
- `deadline_for` для 1/7/30 дней, переход через сутки/год/29 февраля,
  невалидный `now`, `0 → None`.

Cleanup:

- просроченный `ready`/терминальный `failed` удаляется, `audio_path = NULL`,
  `segments`/`meeting_speakers`/`voice_profiles`/`jobs`/`people` остаются;
- не просроченный, `imported`, `processing`, `pending`/`running`/ждущий
  ретрая job не удаляются;
- `audio_delete_after = NULL` не удаляется;
- отсутствующий файл очищает `audio_path` и считается `missing`;
- невалидный `audio_delete_after` не удаляет файл;
- повторный cleanup идемпотентен, отчёт не растёт.

Файловая безопасность:

- `audio_path`, указывающий за пределы `audio/`, не приводит к удалению
  внешнего файла;
- symlink и каталог с именем `<id>.wav` не удаляются;
- незнакомые имена (`notes.txt`, `other.wav`, `nested/<id>.wav`) остаются;
- осиротевший `<id>.wav` удаляется, файл со ссылкой — нет;
- свежий `.wav.part` остаётся, старый удаляется;
- ошибки/`Debug` не содержат абсолютных путей.

Тесты не требуют ffmpeg, ONNX, моделей и реальных записей: достаточно
пустых файлов с корректными именами и `Database::open_in_memory`.

### 7. Документы

- `docs/adr/0005-audio-retention-in-rust.md` — почему retention в Rust, а не
  в TS; почему `audio_path` не используется для удаления; почему нет фонового
  таймера; семантика `0` и пер-встречного дедлайна;
- `PROJECT.md` §4 (слои), §5 (данные), §6 (алгоритм retention), §7
  (приватность), §9 (статус и журнал решений);
- `docs/speaker-identity.md` §2/§14 — `audio_path = NULL` после удаления,
  retention не трогает эмбеддинги и транскрипты;
- README EN/RU — дефолт 7 дней, `0` выключает, аудио удаляется, транскрипт и
  эмбеддинги остаются, split после удаления недоступен;
- `CHANGELOG.md` — запись в `Unreleased`;
- `AGENTS.md` — TASK-014 DONE, следующая TASK-015, ссылка на это задание;
- этот файл — статус, результат, проверки, handoff.

## Вне объёма

- UI настроек, экран «хранить аудио N дней», подтверждения и Tauri-команды —
  TASK-015/TASK-020.
- Фоновый таймер/планировщик, удаление по расписанию без перезапуска.
- Удаление встреч, людей, профилей, эмбеддингов, сегментов, истории и jobs.
- Secure erase/перезапись файла, шифрование, backup/restore.
- Split кластера после удаления аудио и повторный импорт той же встречи —
  TASK-018 и TASK-015.
- Импорт/экспорт транскриптов, UI-список встреч, прогресс пайплайна.
- Удаление исходного файла пользователя, внешних файлов и файлов вне
  app data `audio/`.
- Реальные аудио, транскрипты, имена, PII, ключи, облачные зависимости и
  абсолютные пути в git.

## Definition of Done

- [x] `audio_retention_days` читается/пишется, default 7, `0..=3650`,
      невалидные значения отклоняются.
- [x] `deadline_for` считает канонический UTC-дедлайн; `0 → None`.
- [x] Просроченное аудио удаляется, `audio_path` очищается, транскрипт,
      сегменты, эмбеддинги, профили, люди и jobs сохраняются.
- [x] Встречи с активным job, `imported` и `processing` пропускаются.
- [x] Отсутствующий файл переводит запись в `audio_path = NULL`.
- [x] Удаляются только регулярные файлы внутри app data `audio/`; symlink,
      каталоги, незнакомые имена и внешние пути не затрагиваются.
- [x] Осиротевшие `.wav` и старые `.wav.part` убираются, свежие `.part` и
      файлы со ссылкой остаются.
- [x] Cleanup идемпотентен, ошибка одного файла не прерывает остальные,
      ошибки и `Debug` не содержат абсолютных путей и PII.
- [x] Cleanup вызывается в Tauri `setup` best-effort; команд, UI и таймера
      нет.
- [x] `npm run ci`, `cargo fmt --check`, `cargo clippy -D warnings`,
      `cargo check`, `cargo test`, `npm run tauri build -- --no-bundle`
      проходят.
- [x] `PROJECT.md`, README EN/RU, CHANGELOG, ADR 0005,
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

Дополнительно:

- запустить собранное приложение с временным `XDG_DATA_HOME` и проверить,
  что окно открывается, БД создаётся, а cleanup при старте не падает на
  пустом `audio/`;
- прогнать тест с временным `audio/<meeting_id>.wav` и истёкшим
  `audio_delete_after`, убедиться, что файл удалён, а `segments` и
  `meeting_speakers` остались;
- проверить, что файл с symlink/внешним `audio_path` не удаляется.

## Риски

| Риск | Митигация |
|---|---|
| Cleanup удаляет аудио, нужное пайплайну | пропуск `imported`/`processing` и любого активного job; запуск после `recover_interrupted` |
| Подмена `audio_path` удаляет произвольный файл | путь строится из проверенного `meeting_id`; `audio_path` не используется для unlink |
| Symlink или каталог с именем `<id>.wav` | `symlink_metadata`, только регулярные файлы, без рекурсии |
| Удаление свежего `.part` во время импорта | `.part` удаляется только старше 24 часов; cleanup при старте до импорта |
| БД и файл расходятся после сбоя | сначала unlink, затем `audio_path = NULL`; отсутствующий файл чинится; orphan-скан |
| Ошибка одного файла ломает весь cleanup | per-file отчёт, следующие встречи обрабатываются |
| Долгая файловая операция держит mutex БД | кандидаты читаются коротким замыканием, файлы удаляются без mutex, обновления — короткими транзакциями |
| Ошибки содержат абсолютные пути/PII | типизированные ошибки только с meeting ID, санитизация, тесты |
| `0` неожиданно удаляет старые дедлайны | `0` выключает автоудаление; при возврате ненулевого значения просроченные удаляются на следующем запуске |
| Смена глобальной настройки не влияет на старые встречи | дедлайн пер-встречный; это документировано, массовый пересчёт — TASK-020 |
| Повторный `enqueue` после удаления аудио падает | `preparing` вернёт типизированную ошибку; пользователь переимпортирует запись (TASK-015) |
| Слишком большой retention | верхняя граница 3650 дней, невалидные значения отклоняются |

## Этапы выполнения

1. Настройка `audio_retention_days`, `deadline_for`, тесты времени и границ.
2. Запросы кандидатов/ссылок, `clear_audio_path`, тесты фильтрации.
3. Безопасное удаление, orphan/partial cleanup, отчёт и тесты безопасности.
4. Интеграция в `lib.rs` (cleanup при старте), проверка запуска.
5. ADR 0005, PROJECT/README/CHANGELOG/AGENTS, результат, полный CI.

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md §4–§7/§9, docs/speaker-identity.md §2/§14,
docs/adr/0002-identity-in-rust.md, docs/adr/0003-word-alignment-in-rust.md,
docs/adr/0004-queue-in-rust.md, tasks/TASK-007-sqlite-schema.md,
tasks/TASK-008-audio-import-ffmpeg.md, tasks/TASK-013-queue-jobs-retries.md и
tasks/TASK-014-retention-audio-cleanup.md.
Выполни TASK-014: retention аудио и cleanup. Добавь Rust-модуль retention:
настройку audio_retention_days (default 7, 0 — выключено), расчёт
audio_delete_after, удаление просроченного аудио из app data audio/,
очистку audio_path без удаления транскрипта/эмбеддингов, пропуск встреч с
активным job и статусами imported/processing, безопасный orphan/partial
cleanup, отчёт и тесты на tempdir + in-memory SQLite. Вызови cleanup в Tauri
setup best-effort. Не добавляй UI, Tauri-команды, фоновый таймер, новые
зависимости, реальные данные, PII, секреты и абсолютные пути. Обнови
PROJECT.md, README EN/RU, CHANGELOG, docs/speaker-identity.md, ADR 0005,
AGENTS.md и результат задачи; прогони npm run ci, cargo
fmt/clippy/check/test и сборку Tauri. Работай этапами из файла задачи, после
каждого этапа обновляй «Состояние (handoff)» и коммить.
```

## Результат

TASK-014 выполнен 2026-12-05.

Сделано:

- Rust-модуль `src-tauri/src/retention/`: `mod.rs` (константы,
  `RetentionSettings`, `CleanupReport`, `cleanup`), `deadline.rs`
  (`deadline_for`), `files.rs` (безопасное удаление, orphan/partial cleanup),
  `error.rs` (типизированные ошибки без путей), `tests.rs`.
- `settings.audio_retention_days` читается/пишется как JSON-число; отсутствие
  ключа означает 7 дней, допустимо `0..=3650`, `0` выключает автоудаление.
  Отрицательные, дробные и битые значения отклоняются.
- `deadline_for` считает канонический UTC `now + days * 24 ч` через хелперы
  `queue::time`, корректно переходит через сутки, год и 29 февраля; при `0`
  возвращает `None`.
- `MeetingsRepo::clear_audio_path`, `list_audio_cleanup_candidates` и
  `list_audio_references` добавлены. Кандидаты — только `ready`/терминальный
  `failed`, с непустым `audio_path`, истёкшим `audio_delete_after` и без
  активного job.
- `cleanup` сначала удаляет файл, затем очищает `audio_path`; отсутствующий
  файл считается `missing` и тоже очищает ссылку. Невалидный дедлайн не
  удаляет файл. Ошибка одного файла не прерывает остальные.
- Удаляются только регулярные файлы внутри app data `audio/`; путь строится
  из проверенного `meeting_id`, а не из `audio_path`. Symlink, каталоги,
  вложенные пути и внешние файлы не затрагиваются.
- Orphan-скан удаляет `<id>.wav` без ссылки в БД и `.wav.part` старше 24
  часов; свежие `.part`, файлы со ссылкой и незнакомые имена остаются.
- Cleanup вызывается в Tauri `setup` после `recover_interrupted`
  best-effort; ошибка не прерывает запуск и не печатает пути. Tauri-команд,
  state, UI и таймера нет.
- Тесты: 16 новых на настройки, дедлайн, фильтрацию статусов/job'ов,
  идемпотентность, отсутствующий файл, symlink/каталог, внешний `audio_path`,
  orphan/partial и отсутствие путей в ошибках.
- Документы: ADR 0005, PROJECT §4–§7/§9/§14, README EN/RU, CHANGELOG,
  `docs/speaker-identity.md` §2/§14, AGENTS.

Проверки:

- `cargo test --all-targets` — 196 тестов прошли, 1 ignored (реальные модели).
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo check --all-targets` — зелёные.
- `npm run ci` — зелёный.
- `npm run tauri build -- --no-bundle` — собрано.
- Приложение запущено с временным `XDG_DATA_HOME`: окно работало до
  `timeout`, БД создана, cleanup на пустом `audio/` не упал.
- `git diff --check` — без ошибок.
- В git нет реальных аудио, транскриптов, моделей, эмбеддингов, PII, баз,
  ключей и абсолютных путей.

Commit: `d51042904ebf5aa9c9044da4f32187fd32793193`

## Состояние (handoff)

```text
Этап: 5 (документы, проверки, результат)
Коммит: d51042904ebf5aa9c9044da4f32187fd32793193
Сделано: retention/deadline/files/error/tests, настройка audio_retention_days,
  DB-методы кандидатов/ссылок/очистки, безопасный orphan/partial cleanup,
  cleanup в Tauri setup, ADR 0005 и обновлённые документы.
Проверено: cargo fmt/clippy/check/test (196 passed, 1 ignored); npm run ci;
  tauri build --no-bundle; запуск с временным XDG_DATA_HOME.
Осталось: TASK-015 (UI списка встреч и запуск воркера); TASK-018
  (merge/split/unmatch); TASK-019 (экспорт); TASK-020 (настройки и массовый
  пересчёт retention); TASK-022 (сборки).
Следующий шаг: начать TASK-015.
```
