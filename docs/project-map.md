# Карта проекта MeetingMemory

<a id="toc"></a>
## Содержание

[Продукт](#product) · [Статус](#status) · [Стек](#stack) ·
[Репозиторий](#repo-map) · [Данные](#data) · [Пайплайн](#pipeline) ·
[Frontend](#frontend) · [Команды](#commands) · [Правила](#agent-rules) ·
[Безопасность](#security) · [Подводные камни](#pitfalls) ·
[С чего начать](#start-here) · [Обслуживание](#gaps)

<a id="product"></a>
## 1. Что это за продукт

MeetingMemory — локальное десктоп-приложение (Tauri 2), которое превращает
запись созвона в структурированный транскрипт с **устойчивыми личностями
спикеров**: один и тот же человек получает один глобальный ID `spk_XXXX` во
всех записях, независимо от встречи и ASR-провайдера.

Главный принцип: ценность не в транскрипции, а в локальном реестре голосов и
слое матчинга. Поэтому диаризация и эмбеддинги — локальные и «наши», ASR —
заменяемый чёрный ящик, а анализ (саммари, решения) в v0.1 отсутствует:
готовые `transcript.json` и `transcript.md` отдаются агентам пользователя.
В приложении нет и не планируется подписок, тарифов, аккаунтов, биллинга,
платных гейтов и телеметрии.

<a id="status"></a>
## 2. Статус и дорожная карта

Продукт — early pre-release: опубликованного релиза ещё нет, версия в
`package.json`/`Cargo.toml`/`tauri.conf.json` — `0.1.0`.

Сделано (подробности — `CHANGELOG.md`, `tasks/ROADMAP-STATE.md`, `tasks/`):

- TASK-001…TASK-022, включая TASK-020b, TASK-021, TASK-022c (локальный
  Whisper) и TASK-022g (ONNX Runtime 1.23.2 / `api-23`);
- UX-001 (пере-разбиение спикеров), UX-010 (приклейка коротких кластеров),
  UX-009 (переобработка/удаление встречи), UX-013 (анимация карточки),
  UX-002 (именование через «Люди»), UX-003 (атрибуция слов, перекрытия,
  сходство и кандидаты в транскрипте, `transcript.json` v2).

Сейчас действует **режим UX-итераций**: пользователь проверяет живое
приложение и свободно описывает проблемы; агент ведёт
`tasks/UX-000-feedback-log.md`, сам присваивает ID, приоритет и статус.

Источники истины:

- `tasks/ROADMAP-STATE.md` — очередь, статусы, коммиты, ручные проверки;
- `tasks/UX-000-feedback-log.md` — журнал UX-замечаний;
- `AGENTS.md` — правила агента и указатели на остальные источники;
- `PROJECT.md` §9 — продуктовая дорожная карта.

Следующая работа — `TASK-028` (P0, автоматическая идентичность): он поглощает
UX-020 (диагностика и quality-фикс диаризации). После него по UX: `UX-012`
(retention), `UX-018`, `UX-014`, `UX-015`. `UX-003` и `UX-019`/`UX-021`
проверены и влиты в `main` (merge `45c7298`); `UX-004`/`UX-005`/`UX-006`/
`UX-008` закрыты как устаревшие, остаток — `TASK-028`, шаг 4.
После UX —
`TASK-022d` (ASR по API),
`TASK-022e` (MCP read-only), `TASK-022f` (MCP write и внешний ASR),
`TASK-022b` (release smoke), `TASK-023` и `TASK-024` (v0.1.0).

На 2026-12-08 в `ROADMAP-STATE.md` зафиксировано: `main` — merge `eb52645`,
CI зелёный, 143 frontend-теста и 441 Rust-тест. Это снимок, а не постоянная
величина.

<a id="stack"></a>
## 3. Стек и системные требования

**Frontend:** React 19, TypeScript 5.9, Vite 8, Tailwind CSS 4,
shadcn/ui (`components.json`, стиль `new-york`), zustand 5, react-i18next 27,
Vitest 5 + Testing Library, jsdom. Алиасы `@/*` → `src/*`, `@core/*` →
`src/core/*`.

**Backend:** Rust stable, edition 2024, Tauri 2. Ключевые крейты:
`rusqlite` 0.43 (`bundled`), `rusqlite_migration` 2.9, `ort` 2.0.0-rc.15 с
`load-dynamic` + `api-23`, `hound`, `kaldi-fbank`, `keyring` 4, `reqwest` 0.13
(`rustls-no-provider`), `sha2`, `uuid` v4, `tauri` с `protocol-asset`.

**Требования для сборки из исходников:**

- Node.js `>=24` (`.nvmrc` — `24`);
- Rust stable с `rustfmt` и `clippy` (`rust-toolchain.toml`);
- `ffmpeg` и `ffprobe` в `PATH` для dev-импорта и части Rust-тестов;
- системные зависимости Tauri 2. Debian/Ubuntu:
  `libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev
  libssl-dev libayatana-appindicator3-dev librsvg2-dev ffmpeg`.

Релизные сборки не требуют системного ffmpeg: в бандл попадают статические
`meetingmemory-ffmpeg`/`meetingmemory-ffprobe`, ONNX Runtime и базовые модели.

<a id="repo-map"></a>
## 4. Карта репозитория

### Верхний уровень

| Путь | Что там | Когда идти |
|---|---|---|
| `AGENTS.md` | Правила агента (по-английски, ради стоимости контекста) и указатели: карта, статус, домен, команды, безопасность | Первым делом в новом чате |
| `GLOSSARY.md` | Язык предметной области: канонические термины и `_Avoid_`-синонимы | При формулировке задач, UI-текстов и тестов |
| `PROJECT.md` | Полный продуктовый план: архитектура, данные, алгоритмы, roadmap | Перед задачей и при проектировании |
| `README.md`, `README.ru.md` | Пользовательское описание, установка, настройки | Для внешнего контекста |
| `CHANGELOG.md` | История изменений по задачам | Перед релизом и при описании изменений |
| `CONTRIBUTING.md` | Стиль, тесты, DCO | Перед коммитом |
| `SECURITY.md` | Политика безопасности и приватности | При работе с чувствительными данными |
| `docs/` | ADR (индекс — `docs/adr/README.md`), карта команд, спецификации идентичности, схемы, упаковка, релиз | См. ниже |
| `tasks/` | Одна задача — один файл, очередь и UX-журнал; шаблон — `tasks/TEMPLATE.md` | Перед любой задачей |
| `spike/` | Одноразовые PoC и Python-скрипты | Только для исследования, не для продукта |
| `scripts/` | Node-скрипты сборки, проверок, упаковки | При изменении CI/релизов/resources |
| `packaging/` | Манифест runtime-ресурсов, winget и Homebrew | При изменении бандлинга/релизов |
| `src/` | React/TypeScript frontend; локальные правила — `src/AGENTS.md` | UI-задачи |
| `src-tauri/` | Rust-ядро, Tauri-конфиги, миграции, capabilities; локальные правила — `src-tauri/AGENTS.md` | Rust-задачи, данные, пайплайн |
| `.github/workflows/` | CI и release | При изменении проверок/публикации |
| `.opencode/` | Агенты, команды (`/roadmap`, `/grill`, `/grill-with-docs`, `/handoff`, `/architecture-review`) и скилы в `skills/` | При оркестрации и работе с доменными документами |
| `data/` | Локальные аудио/эталоны, **игнорируется git** | Только локальные эксперименты |

### `src/` — frontend

| Путь | Что там |
|---|---|
| `src/App.tsx` | Корневой экран: шапка, RU/EN, навигация Meetings/People/Settings, onboarding, update banner, глобальный опрос активных встреч и тосты завершения **Обработки** |
| `src/main.tsx` | Точка входа React, импорт i18n и стилей |
| `src/components/ui/` | Примитивы shadcn/ui (`button.tsx`), модальная оболочка подтверждений (`modal.tsx`: backdrop, панель `max-w-lg`, `role="dialog"`, Escape при `!busy`, клик по backdrop не закрывает) и свой тостер (`toast.tsx`) |
| `src/features/meetings/` | Список встреч, карточка, транскрипт, плеер, проверка и правка спикеров, импорт/экспорт/переобработка/удаление |
| `src/features/people/` | Справочник голосов, карточка человека, алиасы, слияние/удаление, применение имени |
| `src/features/settings/` | Настройки ASR, локальные модели, retention, папка входящих записей, авто-экспорт, пороги идентичности, диагностика, onboarding |
| `src/features/updates/` | Проверка/установка обновлений, прогресс, баннер; raw updater не покидает модуль |
| `src/i18n/` | `index.ts`, `locales/ru.json`, `locales/en.json` |
| `src/lib/` | `utils.ts` (cn), `people-refresh.ts` (кросс-стор обновление) |
| `src/stores/useAppStore.ts` | Глобальный view и язык; view не персистится |
| `src/stores/useToastStore.ts` | Стек тостов (до 4): `push`, `dismiss`, `pause`/`resume`, таймеры 5 с / 8 с и остаток после паузы |
| `src/core/` | Заглушки `README.md`; реализации нет — см. §13 |
| `src/test/setup.ts` | Настройка Vitest/Testing Library |

### `src-tauri/src/` — Rust-ядро

| Модуль | За что отвечает | Ключевые точки |
|---|---|---|
| `lib.rs` | Сборка Tauri: плагины, setup, миграции, runtime, worker, список команд | `run()`, `AppPaths` |
| `main.rs` | Точка входа бинарника | вызов `meetingmemory_lib::run()` |
| `runtime.rs` | Управляемый ASR/диаризатор без перезапуска, поиск ORT dylib, pipeline lock | `Runtime::build`, `configure_ort_dylib` |
| `audio/` | Импорт, ffprobe/ffmpeg, нормализация в mono/16 kHz WAV | `AudioImporter::import` |
| `asr/` | ASR-адаптер OpenAI-совместимого API, локальный Whisper, каталог моделей, probe `/models` | `AsrClient`, `LocalAsrClient`, `catalog` |
| `diarize/` | Локальная диаризация: fbank, pyannote segmentation, WeSpeaker embeddings, AHC, gate | `Diarizer`, `apply_speech_gate` |
| `identity/` | Реестр, матчинг, ручные решения, люди, merge/split/unmatch, миграция модели | `register_diarization`, `match_cluster`, `people`, `clusters` |
| `align/` | Назначение слов/сегментов turn'ам и запись `segments` | `align_transcription`, `persist_alignment` |
| `queue/` | `jobs`, стадии, прогресс, ретраи, отмена, восстановление | `enqueue`, `run_next`, `LocalPipeline` |
| `retention/` | Дедлайны и удаление нормализованного WAV | `cleanup`, `deadline_for` |
| `voices/` | **Примеры голоса**: чистые окна 3–8 с из `exclusive_turns`, категории качества, WAV + JSON-манифест в `voices/<person_id>/`, ленивое досоздание и замена устаревших | `create_for_meeting`, `ensure_for_person`, `prune_meeting_clusters`, `slice_wav` |
| `export/` | `transcript.json` v2 и детерминированный Markdown; авто-экспорт в папку (`auto.rs`) | `build_export`, `write_export`, `export_meeting_to_directory` |
| `settings/` | Настройки, keychain, каталог моделей, скачивание | `AppSettings`, `save_asr`, `models` |
| `watch/` | Сканирование папки входящих записей: фильтры, отпечаток содержимого, защита от параллельного скана | `fingerprint`, `scan_directory`, `resolve_watched_path`, `ScanGate` |
| `commands/` | Тонкий Tauri-слой, безопасные DTO и коды ошибок | `commands/mod.rs`, `dto.rs`, `service.rs` |
| `worker/` | Один фоновый поток: очередь + retention раз в 6 часов | `Worker::spawn`, `run_iteration` |
| `db/` | SQLite-соединение, репозитории, миграции, модели | `Database::open`, `migrations::apply` |

### `scripts/`, `docs/`, `tasks/`, `spike/`, `packaging/`

| Путь | Назначение |
|---|---|
| `scripts/dev-local.mjs` | `npm run dev:local`: env ORT/models/whisper + `tauri dev` |
| `scripts/check-i18n.mjs`, `scripts/check-version.mjs` | Сверка ключей RU/EN и SemVer в трёх файлах |
| `scripts/fetch-runtime-assets.mjs`, `scripts/verify-runtime-assets.mjs` | Скачивание/сборка и проверка runtime-ресурсов |
| `scripts/build-ffmpeg.mjs`, `scripts/lib/ffmpeg.mjs`, `scripts/lib/whisper.mjs` | Сборка LGPL ffmpeg и whisper.cpp 1.9.6 |
| `scripts/package-ffmpeg-relink.mjs`, `scripts/lib/ffmpeg-relink.mjs` | LGPL relink-архивы |
| `scripts/check-release.mjs`, `scripts/build-release-report.mjs`, `scripts/render-packaging.mjs` | Проверка draft-релиза, winget/Homebrew |
| `scripts/tests/` | Vitest-тесты скриптов |
| `docs/adr/0001…0013` + `docs/adr/README.md` | ADR и их индекс с addendum'ами |
| `docs/project-map.md`, `docs/commands.md` | Карта проекта и карта Tauri-команд/DTO/ошибок |
| `docs/core-identity.md`, `docs/speaker-identity.md` | Спецификации идентичности |
| `docs/agents/domain.md` | Как читать `GLOSSARY.md` и ADR, правила их обновления |
| `docs/schemas/` | JSON Schema `transcript`/`registry` + синтетические примеры |
| `docs/packaging.md`, `docs/releasing.md` | Упаковка, ключи, workflow, публикация, откат |
| `tasks/ROADMAP-STATE.md`, `tasks/UX-000-feedback-log.md` | Очередь и UX-журнал |
| `tasks/TASK-*.md`, `tasks/UX-*.md` | Задания с DoD, проверкой и промптом |
| `spike/` | Python/ONNX-замеры, `RESULTS.md`, `asr-engine/`; в продукт не переносится |
| `packaging/runtime-assets.json`, `packaging/winget/`, `packaging/homebrew/` | Пины ресурсов и шаблоны манифестов |

### Конфиги Tauri

- `src-tauri/tauri.conf.json` — окно 1100×720, dev-порт 1420, updater,
  `assetProtocol` со scope `$APPDATA/audio/**` и `$APPDATA/voices/**`;
- `src-tauri/tauri.release.conf.json` — базовые модели и `externalBin`
  (`meetingmemory-ffmpeg`, `meetingmemory-ffprobe`, `meetingmemory-whisper`);
- `tauri.release.linux.conf.json` — ORT в resources, targets AppImage/deb/rpm;
- `tauri.release.windows.conf.json` — ORT в resources, targets nsis/msi;
- `tauri.release.macos.conf.json` — ORT как framework, targets dmg/app;
- `src-tauri/capabilities/default.json` — только `core:default`,
  `dialog:allow-open`, `updater:allow-check`,
  `updater:allow-download-and-install`, `process:allow-restart`.

<a id="data"></a>
## 5. Данные: SQLite, файлы, секреты, экспорт

### SQLite

БД: `<app_data_dir>/meetingmemory.sqlite3`, одно соединение
`rusqlite::Connection` в `std::sync::Mutex`. Включены `foreign_keys = ON`,
`journal_mode = WAL`, `busy_timeout = 5 s`, `synchronous = NORMAL`. Схема
встроена в бинарник, версия — `PRAGMA user_version` (сейчас **7**). Правило:
применённые миграции не редактировать, только добавлять новую.

Таблицы (`src-tauri/migrations/0001_init.sql`):

| Таблица | Назначение |
|---|---|
| `meetings` | Встреча: заголовок, время, длительность, статус, язык, ASR-провенанс, `audio_path`, `audio_delete_after`, модель/версия диаризации |
| `people` | Человек: имя, алиасы JSON, заметки, цвет, мягкое удаление, слияние |
| `voice_profiles` | Голосовой профиль: эмбеддинг, модель/версия/dim, источник, речь, качество, статус |
| `meeting_speakers` | Кластер встречи: `local_label`, turn'ы, эмбеддинг, качество, матч, кандидаты, статус |
| `speaker_link_history` | Append-only аудит связей (UPDATE/DELETE запрещены триггерами) |
| `segments` | Реплики: время, `local_label`, текст, `words_json` |
| `jobs` | Очередь: тип, статус, прогресс, ошибка, попытки, `next_retry_at` |
| `settings` | Пары `key`/`value_json`; JSON-текст |
| `watched_files` | Папка входящих записей (UX-015): `fingerprint` (SHA-256), имя, локальный путь, размер, mtime, статус `new`/`imported`/`ignored`, `meeting_id` |
| `id_sequences` | Монотонные счётчики `person`/`voice_profile`/`meeting_speaker` |

Миграции:

- `0002_speaker_samples.sql` — `meeting_speakers.samples`;
- `0003_meeting_provenance.sql` — `meetings.diarization_model`,
  `meetings.diarization_version`;
- `0004_meeting_person_name_hidden.sql` — таблица
  `meeting_person_name_hidden(meeting_id, person_id, hidden_at)`;
- `0005_speaker_attribution.sql` — `meeting_speakers.exclusive_turns_json`,
  `meeting_speakers.active_turns_json`, `segments.speakers_json` (UX-003);
- `0006_profile_speech_10s.sql` — порог речи профиля 10 с;
- `0007_watched_files.sql` — таблица `watched_files` и индекс по статусу
  (UX-015).

Ключевые настройки идентичности по умолчанию: `score_auto = 0.80`,
`margin_auto = 0.10`, `score_review = 0.70`,
`min_speech_match_ms = 10000`, `min_speech_profile_ms = 10000`,
`min_speech_auto_ms = 120000`, `quality_profile_min = 0.55`,
`quality_auto_min = 0.60`, `max_profiles_per_person = 8`,
`top_candidates = 3`.

### Файлы в app data

| Путь | Что |
|---|---|
| `meetingmemory.sqlite3` | База |
| `audio/<meeting_id>.wav` | Нормализованный mono/16 kHz/16-bit PCM WAV |
| `audio/<meeting_id>.wav.part` | Временный файл импорта; orphan старше 24 ч удаляется |
| `models/<file>.onnx` | Опциональные скачанные модели эмбеддингов (CAM++, ERes2NetV2) |
| `models/asr/<id>.bin` | Скачанные Whisper-модели |
| `models/asr/<id>.verified` | Кэш-маркер успешной SHA-256-проверки |
| `voices/<person_id>/manifest.json` | Версионированный JSON с до трёх **Примерами голоса**; без эмбеддингов и путей в DTO |
| `voices/<person_id>/<example_id>.wav` | Чистый WAV 3–8 с; retention не удаляет, удаляется вместе с **Человеком** |

`audio_path` в БД — путь к нормализованному WAV; WebView его не получает.
Команда `meeting_audio_source` пересобирает путь из проверенного `meeting_id`
и отдаёт только регулярный файл внутри `audio/`. **Примеры голоса** лежат в
`voices/` и отдаются командой `voice_example_source` по проверенным
`person_id`/`example_id`.

### Retention

`src-tauri/src/retention/`: режимы `keep | after_processing | days`, по
умолчанию **не удалять**. Старые значения читаются совместимо (`N > 0` →
`days`, отсутствие/`0` → `keep`); в `days` допустимо `1..=3650`. Удаляется
только нормализованный WAV у встреч в `ready`/терминальном `failed` без
активного job; `meetings.audio_path` становится `NULL`, `audio_delete_after`
остаётся аудитом. В `after_processing` — точечное удаление после успешного
`ready`. Транскрипт, `segments`, эмбеддинги, люди, профили, история и каталог
`voices/` с **Примерами голоса** не меняются. Cleanup также убирает
осиротевшие `.wav` и старые `.wav.part`, игнорируя symlink, каталоги
и незнакомые имена; `keep` его не отключает. Вызывается в `setup` и раз в
6 часов из worker.

### Секреты

API-ключ ASR — только OS keychain через `keyring`:
service `io.github.spock5618.meetingmemory`, account `asr_api_key`
(`src-tauri/src/settings/secret.rs`). В SQLite, DTO, логи, ошибки и `Debug`
ключ не попадает. В WebView отдаётся только `apiKeySet`.

### Экспорт

`src-tauri/src/export/` пишет в выбранный пользователем каталог:

- `<meeting_id>.transcript.json` — схема v2, `snake_case`, `version: 2`,
  `exported_at` в каноническом UTC, `generator`, `meeting`, `speakers`,
  `segments`; у реплики есть `speakers[]`, `overlap` и `status`
  (`ok`/`unknown_speaker`/`unintelligible`);
- `<meeting_id>.transcript.md` — детерминированный рендер из того же
  снимка, RU/EN, блоками «время, спикер(ы) со сходством, текст», без
  `exported_at` и `generator`.

`transcript.speakers[].id` стабилен между встречами; deprecated-поле
`person_id` удалено в v2. `name = null` — нормальное состояние
неподписанного спикера. У реплики может быть лучший кандидат с
`similarity`, `suggested = true` и `below_threshold`; «Не определён» остаётся
только без кандидата. `status`:
`auto`/`confirmed`/`new` имеют `id`, `needs_review`/`unknown`/`rejected` —
`id = null`, `superseded` в экспорт не попадает. В файлах нет путей, аудио,
эмбеддингов, SQL, URL ASR и ключей.

Папка входящих записей (UX-015) — `watch/`: в настройках хранится
`import_dir` (ключ `settings`), сканируется только выбранная папка без
рекурсии (расширения `mp3`, `m4a`, `wav`, `ogg`, `flac`, `mp4`, `mov`, `webm`;
пропускаются скрытые, `.part`/`.tmp`/`.crdownload`, symlink, не-обычные файлы и
файлы, изменённые меньше 10 секунд назад). Отпечаток — SHA-256 всего файла до
2 МиБ, иначе SHA-256 от `size + первые 1 МиБ + последние 1 МиБ` (смена
содержимого в середине большого файла не меняет отпечаток — известное
ограничение). Новые файлы попадают в таблицу `watched_files` и в блок
«Входящие»; «Распознать» импортирует и ставит job, «Добавить» — только
импортирует, «Пропустить» ставит `ignored`; повторно файл не предлагается,
переименование не создаёт дубль. Автоматический импорт/запуск не делается.
Ожидающие (`new`) строки исчезнувших файлов удаляются при сканировании,
при смене/очистке папки — старые ожидающие строки; `imported`/`ignored`
остаются навсегда. Пути хранятся только в локальной БД и не попадают в
логи, ошибки и DTO;
`import_from_watch` проверяет, что файл всё ещё внутри папки и отпечаток
совпадает (`watch_file_changed`).

Авто-экспорт (UX-014) — `export/auto.rs`: после `ready` и после
переименования/merge/split/unmatch/видимости имени перезаписывает
`YYYY-MM-DD HH-MM — <title> — <meeting_id>.md/.json` в настроенную папку;
сбой приходит событием `auto-export-failed` (`{ meetingId, code }`, без
путей). Настройки — ключи `settings`: `export_dir`, `export_auto`,
`export_locale`; при удалении встречи заметки в папке остаются.

Схемы и примеры: `docs/schemas/transcript.schema.json`,
`docs/schemas/registry.schema.json`, `docs/schemas/examples/*.json`.
Инварианты вне JSON Schema перечислены в `docs/schemas/README.md`;
ссылочная целостность проверяется Rust-тестами экспорта.

<a id="pipeline"></a>
## 6. Поток обработки записи

```
import → ffmpeg normalize → queue job → ASR → diarize → identity match
       → align words → segments/transcript → review/people → export
```

1. **Импорт.** `commands::import_meeting` (`spawn_blocking`) →
   `service::import_meeting` → `AudioImporter::import`. `ffprobe` проверяет
   файл, `ffmpeg` без shell нормализует (`-vn -ac 1 -ar 16000 -c:a pcm_s16le
   -f wav`) через `.wav.part` с атомарным rename. Создаётся `mtg_` + UUID v4,
   строка `meetings` и дедлайн retention.
2. **Очередь.** `start_meeting` → `queue::enqueue` → `Worker::notify` →
   `queue::run_next`. Стадии: `preparing → transcribing → diarizing →
   matching → aligning`, внутренние контрольные точки прогресса
   0/5/45/80/90 %, успех — `done` и `meetings.status = ready`. UI показывает
   **Стадии** и таймер, процент не выводит (UX-007). Ошибка — до 3 попыток
   с задержкой 30 с → … до 30 мин.
3. **ASR.** `LocalPipeline::transcribe`:
   - локальный `LocalAsrClient` запускает `meetingmemory-whisper` без shell,
     читает JSON из stdout, не сохраняет stderr, поддерживает отмену/таймаут,
     компенсирует ведущую тишину;
   - `AsrClient` шлёт multipart в OpenAI-совместимый `/audio/transcriptions`,
     принимает `verbose_json`, не следует редиректам; `http` только loopback,
     удалённый endpoint требует согласия.
   Провайдер/модель пишутся в `meetings.asr_provider/asr_model`.
4. **Диаризация.** `Diarizer::diarize`: kaldi-fbank → pyannote
   segmentation-3.0 через ONNX Runtime → эксклюзивные сегменты → эмбеддинги
   WeSpeaker ResNet34-LM (или выбранной модели) → AHC cosine average linkage
   (`cluster_threshold = 0.5`) → `apply_speech_gate`: слияние крупных
   (0.80/0.10), приклейка коротких (0.60/0.10), остаток — `SPK_UNKNOWN`.
   Центроид основного кластера не пересчитывается.
5. **Матчинг.** `identity::register_diarization` одной транзакцией пишет
   `meeting_speakers`, `people`, `voice_profiles`, историю. `match_cluster`:
   auto при score ≥ 0.80 и margin ≥ 0.10, review при score ≥ 0.70, иначе
   новый человек/unknown; учитываются речь, качество, stale-профили и
   модель/версия/dim.
6. **Выравнивание.** `align::align_transcription_attributed` берёт слова ASR,
   без word timestamps — `AsrSegment`. Единица идёт в turn с максимальным
   перекрытием (tie-break: раньше `start_ms`, меньше `local_label`, порядок
   входа), без перекрытия — snap до 1000 мс. Слово атрибутируется
   `active_turns` коротких окон; смена набора спикеров или начало
   перекрытия рвёт реплику, пауза до 700 мс склеивает. `persist_alignment`
   заменяет `segments` транзакцией.
   До перехода в `ready` пайплайн best-effort создаёт **Примеры голоса**
   (`voices::create_for_meeting`): ошибка нарезки не валит задачу.
7. **Проверка/люди.** UI: прослушать вырезку, назначить/создать/переименовать
   человека, unknown, merge/split/unmatch, добавить профиль. При merge/split
   люди и профили автоматически не создаются.
8. **Экспорт.** `export_meeting` собирает снимок, проверяет согласованность,
   пишет `<id>.transcript.json` + `.md` и возвращает только имена файлов.

<a id="frontend"></a>
## 7. Frontend

### Экраны и навигация

`App.tsx` держит три вида (`AppView`): `meetings`, `people`, `settings`.
Отдельного экрана Updates нет: обновления — это `UpdateBanner` в шапке и
`UpdaterSection` внутри Settings. Первый запуск показывает `Onboarding`
(privacy → ASR → models → retention → done), если
`settings.onboardingCompleted = false`. `App` также загружает список встреч и
ведёт глобальный опрос активной **Обработки** (1 с + `visibilitychange`) на
любом экране; тост готовности/терминальной ошибки показывается только на
переходе из активного состояния. Глобальный `Toaster` смонтирован рядом с
`Onboarding` и показывает тосты результата Встреч, Справочника голосов и
сообщения о завершении **Обработки**.

- **Meetings** (`src/features/meetings/`): `MeetingsScreen` — master-detail.
  `MeetingList` — карточки со статусом и информером **Стадий**;
  `MeetingDetail` — карточка, сводка `SpeakerSummary`, транскрипт, плеер,
  запуск/отмена, переобработка, удаление, экспорт;
  `SpeakerReview`/`SpeakerRow`/`SpeakerSearch` и диалоги
  `MergeSpeakersDialog`, `SplitSpeakerDialog`, `UnmatchSpeakerDialog` —
  экран проверки и подписи, сейчас не рендерится (убран в UX-017, остаток —
  `TASK-028`, шаг 4); `ReprocessMeetingDialog`, `DeleteMeetingDialog`,
  `NewPersonForm`; `AudioPlayer`, `TranscriptList`, `OtherVoicesRow`.
- **People** (`src/features/people/`): `PeopleScreen`, `PeopleList`,
  `PersonDetail`, `PersonForm`, `AliasEditor`, `ApplyNameDialog`,
  `MergePersonDialog`, `DeletePersonDialog`.
- **Settings** (`src/features/settings/`): `SettingsScreen`, `AsrForm`,
  `LocalWhisperSection`, `ModelsSection`, `RetentionSection`,
  `ImportFolderSection`, `ExportSection`, `IdentitySection`, `DiagnosticsSection`,
  `Onboarding`.
- **Updates** (`src/features/updates/`): `UpdateBanner`,
  `UpdateProgressView`, `UpdaterSection`; raw `Update`, `rawJson`, URL и
  подпись остаются внутри `api.ts`, release notes очищаются и рендерятся как
  plain text.

### Сторы (zustand)

| Файл | Состояние |
|---|---|
| `src/stores/useAppStore.ts` | `view`, `language`; view не персистится, язык — в `localStorage` |
| `src/features/meetings/useMeetingsStore.ts` | Список, выбранная встреча, detail, audioUrl, runtime, прогресс, импорт, экспорт, переобработка, удаление, действия со спикерами; результаты и ошибки действий уходят в `useToastStore`, опрос списка/детали молчаливый |
| `src/features/people/usePeopleStore.ts` | Список/карточка человека, поиск, merge/update/delete, счётчики запросов; успехи и ошибки уходят в `useToastStore` |
| `src/features/settings/useSettingsStore.ts` | `SettingsView`, ASR, retention, identity, миграция модели, onboarding |
| `src/features/updates/useUpdateStore.ts` | Статус проверки/скачивания/установки, прогресс, dismissedVersion |

`src/lib/people-refresh.ts` связывает сторы: после изменения людей карточка
встречи обновляется, не теряя выбранную запись.

### Слой API

Каждый feature имеет `api.ts` — тонкие обёртки над `invoke` из
`@tauri-apps/api/core` и типами из `types.ts`. Tauri-команды возвращают
`camelCase`-DTO; аргументы передаются как `meetingId`, `localLabel`,
`personId`, `deleteSpeakers` и т.п. Ошибки приходят как `{ code }` и
маппятся в `ErrorCode`; текст для пользователя берётся из i18n, а не из
backend.

Отдельно: `plugin-dialog` (`open`) для выбора файла/папки,
`convertFileSrc` для asset protocol, `Channel` для прогресса скачивания
моделей, `plugin-updater`/`plugin-process` для обновлений.

### i18n

`src/i18n/index.ts`: RU/EN, `fallbackLng: "en"`, ключ хранения
`meetingmemory.language`, автодетект по `navigator.language`. Словари —
`src/i18n/locales/ru.json` и `en.json`. `npm run i18n:check` падает, если
наборы ключей различаются; добавлять строку нужно сразу в оба файла.

<a id="commands"></a>
## 8. Команды и проверки

### Из `package.json`

```bash
npm ci                  # установка по lockfile
npm run dev             # Vite dev-сервер, порт 1420 (без Tauri)
npm run dev:local       # tauri dev + ORT/models/whisper из staging
npm run build           # tsc -b && vite build
npm run lint            # ESLint, --max-warnings 0
npm run lint:fix        # ESLint --fix
npm run typecheck       # tsc --noEmit
npm run test            # vitest run
npm run i18n:check      # сверка ключей RU/EN
npm run version:check   # SemVer в package.json/Cargo.toml/tauri.conf.json + тег
npm run assets:fetch -- --target <triple> [--only models,ort,ffmpeg,whisper]
npm run assets:verify   # манифест, staged-файлы, ORT/api, запрещённые файлы в git
npm run assets:clean    # удалить staging и кэши
npm run ffmpeg:relink -- --target <triple>
npm run packaging:render -- --report <json> --out <dir>
npm run release:check -- --release-dir <dir>
npm run ci              # lint → typecheck → test → i18n → version → assets → build
npm run tauri dev       # окно MeetingMemory
npm run tauri build -- --no-bundle
```

Важно: `npm run ci` включает `assets:verify`; CI-джоб `frontend` повторяет его
шаги без `version:check`, поэтому перед коммитом запускай его целиком.

### Rust

```bash
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path src-tauri/Cargo.toml --all-targets
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
ffmpeg -version
```

`cargo test` требует `ffmpeg`/`ffprobe` для части audio-тестов. Тесты
реальных моделей/движка помечены `#[ignore]` и запускаются вручную; CI их не
выполняет.

### Локальный запуск

```bash
npm ci
npm run assets:fetch -- --target x86_64-unknown-linux-gnu
npm run dev:local
```

`dev:local` подставляет `ORT_DYLIB_PATH`,
`MEETINGMEMORY_DIARIZATION_SEGMENTATION_MODEL`,
`MEETINGMEMORY_DIARIZATION_EMBEDDING_MODEL` и `MEETINGMEMORY_WHISPER`, если
файлы уже staged. Без них приложение откроется, но диаризация/локальный ASR
будут недоступны. Релизные бандлы собираются только на контрольных точках.

### CI и release

`.github/workflows/ci.yml` (push в `main`, PR, ручной запуск):

- `frontend`: Node 24, `npm ci`, lint, typecheck, test, i18n, assets:verify,
  build;
- `rust-lint`: Tauri-зависимости + ffmpeg, fmt, clippy, check, test;
- `tauri-build`: Linux, `tauri build --no-bundle`;
- `platform-check`: `cargo check` на Windows, Linux arm64, macOS arm64/x64.

`.github/workflows/release.yml` (тег `v*` или ручной запуск):

- `verify` — полный `npm run ci` и Rust-проверки;
- `publish` — матрица Windows x64, Linux x64/arm64, macOS arm64/x64;
  `assets:fetch`, `tauri-action` в draft, затем `ffmpeg:relink`;
- `verify-release`, `packaging`, опциональные `publish-winget` и
  `publish-homebrew`.

### Что работает без Tauri

Без Tauri работают `npm run lint`, `typecheck`, `test`, `i18n:check`,
`version:check`, `assets:verify`, `build` и frontend-only `npm run dev`.
Команды `invoke` в браузере не выполняются, поэтому импорт, обработка,
настройки и экспорт требуют окна Tauri.

<a id="agent-rules"></a>
## 9. Правила работы агента

- **Одна задача — один файл** в `tasks/`; не выходить за рамки задачи и не
  делать попутных рефакторингов.
- Перед задачей читать `PROJECT.md` и `docs/adr/`; для идентичности —
  `docs/speaker-identity.md` и `docs/core-identity.md`.
- **Spike-код** — только в `spike/`, в продуктовый код не переносить.
- **`meeting-worker` не трогать вообще** (он используется только как
  источник идей/эталон, read-only).
- **Никаких облачных зависимостей в ядре**; ASR-провайдера не выбирать
  директивно — подходит любой OpenAI-совместимый endpoint.
- **Нет платных функций**: без подписок, тарифов, аккаунтов, биллинга,
  шлюзов оплаты и учёта минут; все функции доступны бесплатно.
- Не менять схему БД, пайплайн диаризации/матчинга и формат экспорта, если
  это не входит в задачу. Применённую миграцию не редактировать — добавлять
  новую.
- **UX-режим**: пользователь описывает проблему свободным текстом; агент
  ведёт `tasks/UX-000-feedback-log.md`, присваивает ID/приоритет/статус,
  фиксирует коммит. Крупная тема — отдельный `tasks/UX-0NN-*.md`; при
  переполнении чата — раздел `Handoff` с готовым промптом.
- **Ветки и коммиты**: партия правок — `ux/<область>`; задача — `task/<id>`
  от `main`. Коммит только с DCO: `git commit -s` (`Signed-off-by`).
  `main` остаётся рабочим; UX-партии не смешиваются с release smoke.
- **Оркестрация**: `/roadmap` → primary `roadmap-orchestrator` ведёт задачи
  по одной, делегирует реализацию `task-implementer`, проверяет diff через
  read-only `task-reviewer`, сам запускает CI и коммитит. `DONE` ставится
  только после ручной проверки пользователем и зелёного CI на `main`.
- Перед коммитом: `git status --short`, `git diff --cached --stat`,
  `git diff --check`, grep секретов и `git ls-files` на запрещённые
  расширения. `git add -f` для игнорируемых данных запрещён.

<a id="security"></a>
## 10. Безопасность и PII

В git **не попадают**:

- ключи, токены, пароли, SSH/TLS-ключи, сертификаты, дампы keychain,
  `.env`, `credentials.*`;
- реальные аудио/видео, записи созвонов, вырезки, транскрипты;
- имена, email, телефоны и другие PII спикеров;
- эмбеддинги, голосовые профили, SQLite-базы, логи с данными;
- абсолютные пути с именем пользователя и локальные конфиги IDE.

Фикстуры и примеры — только синтетические: `Person A/B/C`, вымышленные
встречи, без реальных имён и голосов. Секреты — только OS keychain или
локальный `.env`; `.env` игнорируется.

Минимальный чек перед публикацией:

```bash
git grep --cached -nE '(ghp_|github_pat_|sk-|AKIA|BEGIN .*PRIVATE KEY|TAURI_SIGNING_PRIVATE_KEY)'
git ls-files | grep -E '\.(wav|mp3|m4a|flac|ogg|mp4|mov|webm|onnx|sqlite|sqlite3|db|pem|key|p12|pfx|jks)$'
git status --short
git diff --check
```

При случайной утечке недостаточно удалить файл: ключ нужно отозвать, данные —
удалить из истории; для публичного репозитория это критично. Процедура
релиза и подписи — `docs/releasing.md`; приватный ключ updater и пароль
хранятся только в GitHub Actions secrets, публичный ключ — в
`tauri.conf.json`.

<a id="pitfalls"></a>
## 11. Подводные камни

1. **ONNX Runtime и ABI `ort`.** Крейт `ort 2.0.0-rc.15` с фичей `api-23`
   требует ORT **1.23.x**. С 1.22 падает
   `ModelLoad("graph_optimization_level is not valid")`. Версия пинится в
   `packaging/runtime-assets.json` и `Cargo.toml`; `assets:verify` сверяет
   `apiVersion` с `api-NN` и `major.minor`. Менять только вместе.
2. **`externalBin`.** В release-конфигах имена без target-суффикса:
   `meetingmemory-ffmpeg`, `meetingmemory-ffprobe`, `meetingmemory-whisper`;
   Tauri сам добавляет/снимает суффикс target при сборке. Исходные файлы —
   `src-tauri/binaries/meetingmemory-<name>-<triple>`.
3. **Staging не в git.** `src-tauri/resources/models`, `ort`,
   `ffmpeg-build-info.json`, `src-tauri/binaries/` игнорируются. Без
   `assets:fetch`/`dev:local` приложение откроется без диаризации и локального
   ASR. Релизные конфиги не читаются при `tauri dev`, `npm run ci` и
   `cargo test`.
4. **SHA-256 и размер.** Whisper-модели и ONNX-модели проверяются по
   pinned SHA-256/size; скачивание только по действию пользователя.
   `<id>.verified` — кэш-маркер; его запись неатомарна, возможна лишняя
   перекачка валидного файла (известный minor).
5. **ffmpeg LGPL.** Сборка `--disable-gpl --disable-nonfree`, статическая,
   только `pcm_s16le`/`wav`/`file`; в бандле должны быть
   `meetingmemory-ffmpeg`/`meetingmemory-ffprobe`, а не системные
   `/usr/bin/ffmpeg`. Перед релизом проверять `strings` на отсутствие
   локального build-пути.
6. **Asset protocol.** WebView играет только `$APPDATA/audio/**` и
   `$APPDATA/voices/**`; пути строятся из проверенных `meeting_id`,
   `person_id` и `example_id`. Symlink, каталоги и файлы вне этих каталогов
   не отдаются. Не добавлять произвольный `fs` scope в capabilities.
7. **DTO и утечки.** В WebView не должны попадать `audio_path`, эмбеддинги,
   профильные векторы, SQL, URL ASR, ключи и пути к моделям. Ошибки — только
   `{ code }`. Экспорт — только имена файлов.
8. **Даты.** Время в БД — ISO 8601 UTC-строки, передаются вызывающим; схема
   и репозитории не читают часы. Сравнение `next_retry_at` —
   лексикографическое, формат должен быть каноническим.
9. **`segments` и повторный прогон.** Повторная обработка/ретрай не должен
   создавать дубли кластеров; `register_diarization` идемпотентен,
   `persist_alignment` заменяет реплики, `superseded`-кластеры не
   используются для выравнивания.
10. **Локальный Whisper.** Движок ищется как `meetingmemory-whisper` или
    `whisper-cli` рядом с бинарником/в `PATH`; `MEETINGMEMORY_WHISPER`
    переопределяет. stderr не сохраняется, stdout ограничен 32 МБ, таймаут
    по умолчанию 1 час.
11. **UI-состояние.** `useAppStore.view` намеренно не персистится; язык — в
    `localStorage`. Счётчики запросов в `usePeopleStore` защищают от гонок
    при быстром переключении.
12. **Тесты.** CI не запускает реальные ONNX/Whisper smoke-тесты
    (`#[ignore]`); изменения диаризации/движка нужно проверять вручную по
    инструкции из `ROADMAP-STATE.md`.

<a id="start-here"></a>
## 12. С чего начать новому чату

1. Прочитать `AGENTS.md`, эту карту, `GLOSSARY.md` и
   `tasks/ROADMAP-STATE.md`.
2. Найти свою задачу в `tasks/`; прочитать её раздел «Prompt для нового
   чата», DoD и «Проверка». Если файла/промпта нет — остановиться и
   попросить дописать, не выдумывать.
3. Прочитать релевантные ADR по индексу `docs/adr/README.md` и
   спецификацию: идентичность — `docs/speaker-identity.md` +
   `docs/core-identity.md`; данные — `migrations/` + `db/`; экспорт —
   `docs/schemas/`.
4. Для **frontend**: `src/App.tsx` → нужный `src/features/<area>/` →
   `api.ts` → `types.ts` → `use*Store.ts` → `src/i18n/locales/*.json` →
   существующие тесты; IPC-контракт — `docs/commands.md`.
5. Для **Rust-ядра**: `src-tauri/src/lib.rs` → модуль (`queue`, `identity`,
   `align`, `export`, …) → `db/` → `commands/service.rs`/`dto.rs` →
   `cargo test`; новые команды — по чеклисту из `docs/commands.md`.
6. Для **диаризации/идентичности**: `diarize/` (`config`, `cluster`,
   `gate`), `identity/matching.rs`, `identity/registry.rs`, ADR 0001/0002,
   `docs/speaker-identity.md` §3–§7.
7. Для **релиза/упаковки**: `docs/packaging.md`, `docs/releasing.md`,
   `packaging/runtime-assets.json`, `scripts/lib/*`, `tauri.release*.conf.json`,
   `.github/workflows/*`.
8. Для **UX-итерации**: `tasks/UX-000-feedback-log.md` → задача UX →
   `npm run dev:local` → правка → `npm run ci` + Rust-проверки → DCO-коммит
   → обновить журнал и `ROADMAP-STATE.md`.

<a id="gaps"></a>
## 13. Обслуживание документации и что ещё можно улучшить

Этот файл — живой: при изменении структуры, версий или правил обновляй его
(есть команда `/scout`, которая сверяет карту с кодом).

Уже добавлено вместе с этой картой:

- `src/AGENTS.md` и `src-tauri/AGENTS.md` — scoped-правила для frontend и
  Rust-ядра;
- `tasks/TEMPLATE.md` — единый шаблон задачи;
- `docs/adr/README.md` — индекс 15 ADR с addendum'ами и маршрутизацией;
- `docs/commands.md` — 51 Tauri-команда, DTO и 84 кода `UiErrorCode`;
- `.editorconfig` — базовый стиль (2 пробела, LF, UTF-8; Rust — 4);
- команда `/scout` — перепроверка этой карты.

Кандидаты на улучшение (не задачи, брать по необходимости):

1. **`opencode.json`** — дефолтный агент, права, форматтер. Пока права заданы
   только в frontmatter `.opencode/agents/*.md`.
2. **`npm run repo:check`** — полный grep по `git ls-files` на секреты/PII и
   запрещённые расширения. Осторожно: сами шаблоны (`ghp_`, `sk-`,
   `BEGIN ... PRIVATE KEY`) встречаются в `AGENTS.md` и этой карте, нужен
   allowlist, иначе проверка падает на документации. В `ROADMAP-STATE.md` это
   отмечено как план.
3. **DCO-проверка в CI** (`Signed-off-by` в сообщении коммита) — сейчас
   проверяется вручную.
4. **`docs/testing.md`** — какие тесты синтетические, какие `#[ignore]`, что
   требует `ffmpeg`, какие smoke-тесты запускаются только вручную.
5. **`docs/mcp.md`** — примеры конфигурации (`claude mcp add`, конфиг Codex)
   для будущих TASK-022e/022f.
6. **`PROJECT.md` §4** — исторические абзацы «Tauri-команд и UI пока нет» и
   «очередь появится в TASK-013» устарели: читать их как историю, а не как
   текущее состояние.
7. **`README.md`** — подпись к скриншоту «early scaffold» уже не отражает
   текущий UI.

