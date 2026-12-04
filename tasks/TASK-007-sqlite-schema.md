# TASK-007 — IMPL: SQLite-схема, миграции и репозитории

Status: DONE
Type: IMPL (локальное хранилище, без ASR, диаризации, identity-матчинга и UI)
Оценка: 2–3 дня
Зависимости: TASK-002 (модель данных), TASK-004 (Tauri-каркас),
TASK-006 (OSS-упаковка)
Приоритет: следующий после TASK-006

## Цель

Поднять локальную SQLite-базу v1 и Rust-слой доступа к ней:

- версионированные миграции;
- схема всех таблиц v1 из `docs/speaker-identity.md` §2;
- типизированные репозитории для людей, голосовых профилей, кластеров
  встреч, истории связей, встреч, сегментов, jobs и настроек;
- аллокатор ID `spk_XXXX` / `vp_XXXX` / `ms_XXXX`;
- инициализация базы при старте Tauri в app data dir;
- тесты, включая ограничения целостности и append-only историю.

Задача — только хранилище. ASR, диаризация, эмбеддинги как вычисления,
матчинг, UI, импорт и экспорт остаются следующим задачам.

## Текущее состояние

- TASK-006 выполнен: есть README/LICENSE/политики, CI зелёный, TASK-007 —
  следующая задача.
- `src-tauri/src/lib.rs` содержит только `tauri::Builder::default().run(...)`.
- В `src-tauri/Cargo.toml` нет SQLite-зависимостей; в
  `src-tauri/capabilities/default.json` только `core:default`.
- `docs/speaker-identity.md` §2 описывает SQLite v1; `PROJECT.md` §5 —
  общую модель; `docs/core-identity.md` и `docs/schemas/` — контракты.
- В `src/core/` пока только README-заглушки; бизнес-логики нет.
- Реальных аудио, транскриптов, PII, баз и эмбеддингов в git нет.

Перед началом прочитать:

- `AGENTS.md` — правила, команды, безопасность;
- `PROJECT.md` §4, §5, §7, §8, §9 — стек, данные, приватность, roadmap;
- `docs/speaker-identity.md` §1–§6 и §14 — сущности, схема, статусы,
  приватность;
- `docs/core-identity.md` — типы и границы `core/identity`;
- `docs/schemas/README.md`, `docs/schemas/registry.schema.json` — инварианты
  реестра;
- `tasks/TASK-004-scaffold-tauri-react.md`,
  `tasks/TASK-005-ci-scaffold.md`, `tasks/TASK-006-oss-docs.md` — что уже
  сделано;
- `package.json`, `src-tauri/Cargo.toml`, `.github/workflows/ci.yml`.

## Зафиксированные решения

- Драйвер: **`rusqlite` с feature `bundled`**, миграции —
  **`rusqlite_migration`**. SQLite компилируется в приложение, системная
  библиотека не требуется.
- `tauri-plugin-sql` **не используем**: доступ к БД должен оставаться в Rust,
  а не в WebView. Это осознанное уточнение первоначальной строки
  `PROJECT.md` §4; обновить её при выполнении.
- Одно соединение на процесс в `std::sync::Mutex<Connection>` внутри
  Tauri state. Для v1 этого достаточно: запись и чтение идут из Rust, UI пока
  не обращается к БД. Пул/асинхронность — отдельное решение, если появится
  тяжёлая параллельная очередь.
- Путь к БД: `app.path().app_data_dir()/meetingmemory.sqlite3`, каталог
  создаётся при старте. Абсолютный путь не логируется, не экспортируется и
  не коммитится.
- PRAGMA при открытии: `foreign_keys = ON`, `journal_mode = WAL`,
  `busy_timeout = 5000`, `synchronous = NORMAL`.
- Миграции встроены в бинарник через `include_str!`; файлы лежат в
  `src-tauri/migrations/`. Номер схемы хранится в `PRAGMA user_version`.
  Миграция идемпотентна: повторный запуск не меняет схему.
- Время не читается внутри репозиториев. `created_at`/`updated_at`/`at`
  передаёт вызывающий код, чтобы поведение было детерминированным и
  тестируемым. Никаких `Utc::now()` в репозиториях.
- ID людей, профилей и кластеров выдаёт `id_sequences`; формат —
  `spk_0001`, `vp_0001`, `ms_0001`, минимум 4 цифры, ID не переиспользуются.
  ID встречи приходит извне и проверяется по шаблону из схемы.
- Эмбеддинги хранятся как BLOB: `f32` little-endian, длина строго
  `dim * 4`. Вектор L2-нормализуется до записи вызывающим кодом; репозиторий
  проверяет длину, конечность значений и `dim`.
- JSON-колонки (`aliases_json`, `turns_json`, `candidates_json`,
  `superseded_by_json`, `words_json`, `payload_json`) сериализуются через
  `serde_json`; в коде используются типизированные структуры, а не «сырые»
  `Value`, где это возможно.
- `speaker_link_history` — append-only. Триггеры запрещают `UPDATE` и
  `DELETE`; изменения связей и запись истории выполняются в одной транзакции.
- Настройки identity хранятся в `settings`; значения — JSON-текст. Дефолты
  соответствуют `docs/speaker-identity.md` §4. `active_model` не заполняется
  до интеграции модели (TASK-010/TASK-011), репозиторий возвращает
  `Option<EmbeddingModel>`.
- Никаких команд Tauri и изменений frontend в этой задаче. База
  инициализируется в `setup`, но UI её пока не использует.
- Никаких реальных данных, PII, ключей, аудио, эмбеддингов и облачных
  зависимостей.

## Объём работ

### 1. Зависимости

Добавить в `src-tauri/Cargo.toml`:

- `rusqlite` с `bundled`;
- `rusqlite_migration`;
- `serde` с `derive`;
- `serde_json`;
- `thiserror` для типизированных ошибок БД.

Версии — актуальные стабильные, зафиксировать в `Cargo.lock`. Обновить
`THIRD_PARTY_LICENSES.md` (MIT/Apache-2.0) и при необходимости `NOTICE`.
`rusqlite` содержит SQLite (public domain); отразить это в инвентаризации.

### 2. Схема v1

Создать `src-tauri/migrations/0001_init.sql`:

| Таблица | Назначение | Ключевые ограничения |
|---|---|---|
| `meetings` | метаданные встречи | PK `id`; `duration_ms >= 0`; статус из фиксированного набора |
| `people` | люди и алиасы | PK `id`; `aliases_json` JSON-массив; `merged_into` self-FK |
| `voice_profiles` | голосовые профили | PK `id`; FK `person_id`; `embedding BLOB`, `dim`, `model`, `model_version`; статус |
| `meeting_speakers` | кластеры спикеров встречи | PK `id`; FK `meeting_id`, `profile_id`, `person_id`; `UNIQUE(meeting_id, local_label)` |
| `speaker_link_history` | история связей | PK `id`; только INSERT; JSON payload; ссылки на кластер/человека — логические, без каскадных FK |
| `segments` | сегменты транскрипта | PK `id`; FK `meeting_id`; `end_ms > start_ms`; `words_json` |
| `jobs` | очередь обработки | PK `id`; FK `meeting_id`; `progress` 0..1; `attempts >= 0` |
| `settings` | настройки | PK `key`; JSON-текст |
| `id_sequences` | счётчики ID | PK `entity`; `next_value >= 1` |

Требования:

- Все внешние ключи включены; для удаления встречи использовать
  `ON DELETE CASCADE` для `segments`/`jobs`/`meeting_speakers`, для
  ссылок на людей/профили — `RESTRICT` или `SET NULL` с учётом мягкого
  удаления из спецификации.
- `speaker_link_history` не должен иметь каскадных FK на
  `meeting_speakers`/`people`: история должна переживать удаление связанных
  сущностей, а `ON DELETE SET NULL` конфликтует с append-only триггером.
  Хранить `meeting_speaker_id`/`person_id` как логические ссылки.
- Индексы: `voice_profiles(person_id, status)`,
  `voice_profiles(model, model_version, dim, status)`,
  `meeting_speakers(meeting_id)`, `speaker_link_history(meeting_speaker_id)`,
  `segments(meeting_id, start_ms)`, `jobs(status, next_retry_at)`,
  `meetings(started_at)`.
- `CHECK` для статусов `people`/`voice_profiles`/`meeting_speakers`/`jobs`,
  `link_source`, `quality`, `progress`, `attempts`, `start_ms/end_ms`.
- Триггеры `speaker_link_history_no_update` и
  `speaker_link_history_no_delete` с `RAISE(ABORT, ...)`.
- Сиды `settings` из §4: `score_auto=0.80`, `margin_auto=0.10`,
  `score_review=0.70`, `min_speech_match_ms=10000`,
  `min_speech_profile_ms=30000`, `min_speech_auto_ms=120000`,
  `quality_profile_min=0.55`, `quality_auto_min=0.60`,
  `max_profiles_per_person=8`, `top_candidates=3`. `active_model` не
  заполнять.
- `id_sequences` инициализировать записями `person`, `voice_profile`,
  `meeting_speaker` со значением `1`.

Если фактическая схема отличается от `docs/speaker-identity.md` §2
(например, `settings.value_json` или `id_sequences`), обновить спецификацию,
не оставляя расхождения.

### 3. Rust-модуль `db`

Создать `src-tauri/src/db/`:

- `mod.rs` — `Database`, `open`, `open_in_memory`, `with_conn`,
  `schema_version`, pragmas;
- `migrations.rs` — встроенные миграции;
- `error.rs` — `DbError` (`Sqlite`, `Migration`, `Json`, `InvalidData`,
  `LockPoisoned`, ...);
- `codec.rs` — BLOB ↔ `Vec<f32>`, JSON helpers, проверка `dim`;
- `ids.rs` — аллокатор и форматирование ID;
- `models.rs` — `Person`, `VoiceProfile`, `MeetingSpeaker`,
  `SpeakerLinkEvent`, `Meeting`, `Segment`, `Job`, `IdentitySettings`,
  `EmbeddingModel`, `Candidate`, `TimeRange`, `Word`;
- `people.rs`, `profiles.rs`, `meeting_speakers.rs`, `history.rs`,
  `meetings.rs`, `segments.rs`, `jobs.rs`, `settings.rs` — репозитории.

Публичный API репозиториев — типизированный; SQL не утекает в команды или
frontend. Все write-операции, затрагивающие несколько таблиц, выполняются в
одной транзакции. Ошибки не теряют исходную причину.

### 4. Репозитории

Минимальный набор операций:

- **PeopleRepo**: создать человека (ID из аллокатора), получить, список,
  обновить `display_name`/`aliases`/`notes`/`color`, мягко удалить,
  пометить `merged_into`. Каскадная логика merge — не здесь.
- **VoiceProfilesRepo**: создать профиль (ID из аллокатора), получить,
  список по человеку, список активных профилей по модели/версии/dim,
  сменить статус (`active`/`stale`/`rejected`), проставить `rejected_at`.
- **MeetingSpeakersRepo**: создать кластер (ID из аллокатора), получить,
  список по встрече, обновить связь (`profile_id`, `person_id`,
  `confidence`, `runner_up`, `margin`, `candidates`, `status`,
  `link_source`), добавить `superseded_by`. Изменение связи пишет
  `SpeakerLinkEvent` в ту же транзакцию.
- **HistoryRepo**: append-only `append`, `list_by_meeting_speaker`,
  `list_recent`. Проверять, что `UPDATE`/`DELETE` невозможны.
- **MeetingsRepo**: создать/получить/список, обновить статус и
  `audio_delete_after`.
- **SegmentsRepo**: вставить/заменить сегменты встречи пачкой, получить
  список по встрече.
- **JobsRepo**: создать, получить, список ожидающих/повторных, обновить
  `status`, `progress`, `error`, `attempts`, `next_retry_at`. Цикл очереди —
  TASK-013.
- **SettingsRepo**: прочитать/записать `IdentitySettings` с проверкой
  инвариантов из §4; `active_model` — `Option<EmbeddingModel>`.

Не реализовывать пороги, скоринг, merge/split, выбор «новый/существующий» —
это TASK-011/018. Репозитории только сохраняют и читают решения, которые
передаст `core/identity`.

### 5. Интеграция с Tauri

В `src-tauri/src/lib.rs`:

- импортировать `tauri::Manager`;
- в `.setup(...)` получить `app.path().app_data_dir()`, создать каталог,
  открыть `Database`, применить миграции, положить в `app.manage(...)`;
- не добавлять Tauri-команды, capabilities и frontend-вызовы;
- при ошибке открытия БД приложение должно завершиться с понятной ошибкой,
  а не работать с неинициализированным состоянием.

Проверить, что `npm run tauri dev` по-прежнему открывает окно, а файл БД
создаётся в app data dir (путь не логировать).

### 6. Тесты

Добавить Rust-тесты (in-memory и/или временный файл), синтетические данные
только `Person A/B/C`:

- миграции применяются один раз, `schema_version = 1`, все таблицы есть;
- `foreign_keys = ON`, нарушение FK отклоняется;
- ID аллоцируются последовательно, с padding, без переиспользования;
- BLOB-кодек: round-trip `Vec<f32>`, ошибка при `len != dim * 4`,
  отклонение `NaN`/`inf`;
- CRUD человека и профиля, статусы профиля;
- кластер + обновление связи + запись истории в одной транзакции;
- триггеры запрещают update/delete истории;
- дефолты и валидация `IdentitySettings`;
- CRUD встречи, сегментов и jobs; каскадное удаление связанных строк;
- повторное открытие файловой БД не ломает данные.

Тесты не должны содержать реальных имён, записей, эмбеддингов или путей.

### 7. CI и документы

- Добавить `cargo test --manifest-path src-tauri/Cargo.toml --all-targets` в
  `rust-lint` job `.github/workflows/ci.yml` (после `cargo check`), чтобы
  тесты БД проверялись в CI.
- Обновить `AGENTS.md`: команда `cargo test`, текущая задача TASK-007,
  после выполнения — TASK-008.
- `PROJECT.md` §4: заменить предварительный `tauri-plugin-sql` на
  `rusqlite` в Rust; §5 — уточнить фактическую схему/`id_sequences`, если
  нужно; §8 — отметить появление локального слоя БД.
- `docs/speaker-identity.md` §2: синхронизировать таблицы и ограничения с
  миграцией.
- `README.md`/`README.ru.md`: SQLite теперь реализован как локальный слой
  хранения; ASR/диаризация/ONNX/ffmpeg по-прежнему планируются.
- `CHANGELOG.md`: запись о слое БД в `Unreleased`.
- `THIRD_PARTY_LICENSES.md`: `rusqlite`, `rusqlite_migration`, `thiserror`,
  `serde`, `serde_json`, SQLite.
- `tasks/TASK-007-sqlite-schema.md`: статус, результат, проверки.

## Вне объёма

- ASR, ffmpeg, ONNX, диаризация, вычисление эмбеддингов.
- Матчинг, пороги, merge/split/unmatch, миграция моделей — TASK-011/018.
- UI, Tauri-команды, frontend-хранилище, экраны встреч.
- Импорт/экспорт, retention/cleanup, backup/restore, шифрование БД.
- Очередь задач с воркерами и ретраями — TASK-013.
- `tauri-plugin-sql`, миграции между версиями модели, восстановление
  повреждённой БД.
- Релизные сборки, установщики, подпись, GitHub Releases.
- Реальные аудио, транскрипты, имена, PII, ключи, эмбеддинги и облачные
  зависимости.

## Definition of Done

- [x] `rusqlite` (bundled) и `rusqlite_migration` добавлены; `Cargo.lock`
      обновлён; лицензии отражены.
- [x] `0001_init.sql` создаёт все таблицы v1, индексы, `CHECK`-ограничения и
      append-only триггеры; миграция идемпотентна.
- [x] `PRAGMA foreign_keys`, WAL, busy timeout и synchronous настроены;
      `schema_version` доступен.
- [x] `Database` инициализируется в Tauri `setup` в app data dir; окно
      приложения по-прежнему запускается.
- [x] Репозитории покрывают людей, профили, кластеры, историю, встречи,
      сегменты, jobs и настройки; ID-аллокатор работает.
- [x] Изменения связей и история пишутся транзакционно; историю нельзя
      изменить или удалить.
- [x] BLOB-кодек проверяет `dim`, конечность значений и round-trip.
- [x] Rust-тесты проходят; `cargo test` добавлен в CI.
- [x] `npm run ci`, `cargo fmt --check`, `cargo clippy -D warnings`,
      `cargo check`, `cargo test` и `npm run tauri build -- --no-bundle`
      проходят.
- [x] `PROJECT.md`, `docs/speaker-identity.md`, README EN/RU, CHANGELOG,
      `THIRD_PARTY_LICENSES.md`, `AGENTS.md` и результат задачи обновлены.
- [x] В git нет реальных аудио, транскриптов, PII, баз, эмбеддингов, ключей
      и абсолютных путей.
- [x] Сделан осмысленный коммит и push в `origin/main`; CI зелёный.

## Результат

Локальный SQLite-слой v1 реализован:

- `src-tauri/Cargo.toml`: `rusqlite` 0.43 с `bundled`, `rusqlite_migration`
  2.9, `serde`, `serde_json`, `thiserror`; `tempfile` — только для тестов.
  `Cargo.lock` обновлён, SQLite компилируется в бинарник.
- `src-tauri/migrations/0001_init.sql`: таблицы `meetings`, `people`,
  `voice_profiles`, `meeting_speakers`, `speaker_link_history`, `segments`,
  `jobs`, `settings`, `id_sequences`; индексы из задания; `CHECK` для ID,
  локальных меток, JSON-колонок, статусов, `quality`, `progress`, `attempts`,
  диапазонов и длины эмбеддинга; `UNIQUE(meeting_id, local_label)`; сиды
  identity-настроек и счётчиков ID.
- `speaker_link_history` append-only: триггеры `speaker_link_history_no_update`
  и `speaker_link_history_no_delete` вызывают `RAISE(ABORT)`. История хранит
  логические ссылки без каскадных FK, чтобы переживать удаление сущностей.
- `src-tauri/src/db/`: `Database` (одно соединение в `Mutex`, pragmas
  `foreign_keys=ON`, WAL, `busy_timeout=5000`, `synchronous=NORMAL`,
  `schema_version`), встроенные миграции, `DbError`, кодек
  эмбеддингов/JSON, аллокатор `spk_`/`vp_`/`ms_`, типизированные модели и
  репозитории `PeopleRepo`, `VoiceProfilesRepo`, `MeetingSpeakersRepo`,
  `HistoryRepo`, `MeetingsRepo`, `SegmentsRepo`, `JobsRepo`, `SettingsRepo`.
- `MeetingSpeakersRepo::update_link` и `set_superseded` пишут изменение связи
  и `SpeakerLinkEvent` в одной транзакции; при ошибке откатывается всё.
- `SettingsRepo` валидирует пороги §4, хранит `active_model` как
  `Option<EmbeddingModel>` (до интеграции модели — `None`).
- `src-tauri/src/lib.rs`: `Database` открывается в Tauri `setup` в
  `app_data_dir()/meetingmemory.sqlite3`, каталог создаётся, состояние
  передаётся через `app.manage`; Tauri-команд и frontend-изменений нет.
- Тесты: 27 Rust-тестов (миграции идемпотентны, все таблицы и
  `user_version=1`, FK включены и нарушение отклоняется, монотонные ID,
  BLOB round-trip/`dim`/NaN, CRUD людей/профилей, транзакционная связь +
  история, запрет UPDATE/DELETE истории, дефолты и валидация настроек,
  каскады встречи, повторное открытие файловой БД, синтетические
  `Person A/B/C`).
- `.github/workflows/ci.yml`: в `rust-lint` добавлен
  `cargo test --manifest-path src-tauri/Cargo.toml --all-targets`.
- Документы синхронизированы: `PROJECT.md` §4/§5/§8 и журнал решений,
  `docs/speaker-identity.md` §2.1, README EN/RU, CHANGELOG,
  `THIRD_PARTY_LICENSES.md`, `NOTICE`, `AGENTS.md`.

Проверено локально на Linux x64:

- `npm run ci` — lint, typecheck, 2 frontend-теста, i18n и production-сборка
  проходят;
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo check --all-targets`, `cargo test --all-targets` — проходят
  (27 тестов);
- `npm run tauri build -- --no-bundle` — release-сборка проходит;
- собранное приложение запущено с временным `XDG_DATA_HOME`: окно
  открывается, файл `meetingmemory.sqlite3` создаётся в app data dir,
  `PRAGMA user_version = 1`, все таблицы, оба триггера, 10 настроек и три
  счётчика на месте; путь нигде не логируется и в git не попадает;
- проверки `git grep`/`git ls-files` не находят секретов, ключей, аудио,
  моделей, баз и абсолютных путей. На машине нет установленных
  `-dev`-пакетов Tauri, поэтому cargo-проверки выполнены с временным
  `pkg-config` sysroot из Ubuntu-пакетов в `/tmp`; система не изменялась.

ASR, диаризация, вычисление эмбеддингов, матчинг, merge/split/unmatch, UI,
Tauri-команды, импорт/экспорт, retention, очередь с воркерами, `tauri-plugin-sql`
и миграция моделей в задачу не входили.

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

- открыть окно `npm run tauri dev` и убедиться, что БД создаётся;
- проверить `PRAGMA user_version` и наличие всех таблиц;
- попробовать `UPDATE`/`DELETE` строки истории и убедиться, что триггер
  отклоняет операцию;
- проверить, что `id_sequences` не выдаёт повторный ID после перезапуска;
- после push убедиться, что CI остался зелёным.

## Риски

| Риск | Митигация |
|---|---|
| `rusqlite` bundled увеличивает время сборки и размер бинарника | зафиксировать версию, кэш Cargo в CI, `--no-bundle` для проверки |
| Миграция применена частично / схема повреждена | транзакция на миграцию, тесты, `user_version`, не менять уже выпущенные миграции |
| Несовпадение BLOB-формата и `dim` | явный little-endian кодек, round-trip тесты, проверка `len == dim * 4` |
| История связей изменена или удалена | append-only триггеры + тест на `UPDATE`/`DELETE` |
| Блокировка соединения при параллельных запросах | одно соединение под `Mutex`, WAL, busy timeout; пул — отдельное решение |
| Путь к БД недоступен на Windows/macOS/Linux | использовать `app_data_dir`, создавать каталог, не хардкодить пути |
| Схема разошлась с docs | обновлять `docs/speaker-identity.md` и проверять инварианты тестами |
| Секреты/реальные данные в тестах | только синтетические `Person A/B/C`, проверки `git grep`/`git ls-files` |
| Тесты БД замедляют CI | in-memory SQLite, минимальные фикстуры, отдельный шаг `cargo test` |

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md §4–§9, docs/speaker-identity.md §1–§6 и §14,
docs/core-identity.md, docs/schemas/README.md и
tasks/TASK-007-sqlite-schema.md. Выполни TASK-007: добавь rusqlite (bundled)
и rusqlite_migration, создай SQLite-схему v1 (meetings, people,
voice_profiles, meeting_speakers, speaker_link_history, segments, jobs,
settings, id_sequences), Rust-репозитории, кодек эмбеддингов, аллокатор ID
spk/vp/ms и инициализацию БД в Tauri setup в app data dir. Добавь
append-only триггеры для истории, тесты и шаг cargo test в CI. Не реализуй
ASR, диаризацию, матчинг, UI, Tauri-команды, импорт/экспорт и retention; не
добавляй реальные данные, PII, секреты, абсолютные пути и облачные
зависимости. Обнови PROJECT.md §4/§5/§8, docs/speaker-identity.md §2,
README EN/RU, CHANGELOG, THIRD_PARTY_LICENSES.md, AGENTS.md (после TASK-007 —
TASK-008) и результат задачи. Прогони npm run ci, cargo fmt/clippy/check/test
и npm run tauri build -- --no-bundle. Проверь DoD, сделай коммит и push в
origin/main.
```
