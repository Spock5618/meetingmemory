# TASK-008 — IMPL: импорт аудио/видео, ffmpeg и нормализация

Status: DONE
Type: IMPL (локальный импорт медиа, без ASR, диаризации, identity, UI и очереди)
Оценка: 2–3 дня
Зависимости: TASK-007 (SQLite-слой), TASK-004 (Tauri-каркас)
Приоритет: следующий после TASK-007

## Цель

Добавить локальный Rust-модуль импорта записи созвона:

- принять локальный mp3/m4a/wav/mp4/mov/webm (и другие форматы, которые
  понимает ffmpeg);
- проверить наличие аудиодорожки и прочитать длительность через `ffprobe`;
- нормализовать звук в mono/16 kHz/16-bit PCM WAV через `ffmpeg`;
- атомарно сохранить результат в app data dir (`audio/<meeting_id>.wav`);
- вернуть типизированные метаданные для создания/обновления `meetings`;
- покрыть импорт тестами на синтетическом WAV, без реальных записей.

Задача — только импорт и нормализация. ASR, диаризация, эмбеддинги,
матчинг, UI, Tauri-команды, очередь задач, retention и импорт/экспорт
транскриптов остаются следующим задачам.

## Текущее состояние

- TASK-007 выполнен: есть SQLite v1, `meetings`/`jobs` репозитории,
  `Database` в Tauri state, CI с `cargo test`.
- `src-tauri/src/lib.rs` открывает БД в app data dir и не содержит
  Tauri-команд.
- В Rust нет модуля работы с аудио; ffmpeg/ffprobe не используются.
- `ffmpeg` и `ffprobe` доступны в системе и на GitHub-hosted Ubuntu runners,
  но приложение их пока не запускает.
- Реальных аудио, видео, транскриптов, PII и путей в git нет.

Перед началом прочитать:

- `AGENTS.md` — правила, команды, безопасность;
- `PROJECT.md` §4, §5, §7, §8, §9 — архитектура, данные, приватность, CI;
- `docs/adr/0001-speaker-stack.md` §9 — лицензия ffmpeg (LGPL-сборка);
- `docs/speaker-identity.md` §2 — `meetings` и `segments`;
- `tasks/TASK-007-sqlite-schema.md` — готовый слой БД;
- `src-tauri/src/db/`, `src-tauri/src/lib.rs`, `.github/workflows/ci.yml`.

## Зафиксированные решения

- В v1 используются **системные `ffmpeg`/`ffprobe` из PATH**, а не
  забинденная библиотека. Это сознательно: TASK-008 проверяет пайплайн, а
  упаковка LGPL-сборки ffmpeg и подпись — TASK-021/TASK-022. Если бинарник
  не найден, импорт возвращает понятную ошибку, приложение не падает.
- Команды запускаются через `std::process::Command` с массивом аргументов,
  без shell. Исходный путь канонизируется, чтобы имя файла не могло стать
  аргументом ffmpeg.
- Выход — `<app_data>/audio/<meeting_id>.wav`:
  `-vn -ac 1 -ar 16000 -c:a pcm_s16le -f wav`.
- Запись атомарная: ffmpeg пишет в `<meeting_id>.wav.part`, после успешной
  проверки файл переименовывается. Существующий `audio/<meeting_id>.wav` не
  перезаписывается: это защита от потери данных. Осиротевший `.part`
  удаляется.
- `meeting_id` проверяется тем же шаблоном, что и SQLite/JSON Schema.
- Импорт не копирует исходный файл и не удаляет его; в app data остаётся
  только нормализованный WAV.
- После нормализации ffprobe повторно проверяет кодек `pcm_s16le`, 16 kHz и
  один канал. Неверный выход — ошибка, `.part` удаляется.
- Модуль не пишет в БД: он возвращает `ImportedAudio` (путь, длительность,
  исходный формат/кодек). Создание/обновление `meetings` и `jobs` делает
  вызывающий слой (TASK-009/TASK-013/TASK-015) в одной транзакции.
- `AudioImporter` создаётся в Tauri `setup` из app data dir и кладётся в
  state для будущих команд. Tauri-команд и frontend-вызовов в задаче нет.
- Ошибки ffmpeg/ffprobe не содержат абсолютных путей: stderr заменяет
  исходный/целевой путь на `<path>` и ограничивается по длине. Пути не
  логируются.
- Никаких облачных вызовов, реальных записей, PII, ключей и абсолютных
  путей в репозитории.

## Объём работ

### 1. Rust-модуль `audio`

Создать `src-tauri/src/audio/`:

- `mod.rs` — `AudioImporter`, `ImportedAudio`, `AudioTools`, `import`,
  проверка выхода и атомарная запись;
- `probe.rs` — `ffprobe` JSON → `AudioProbe` (длительность, формат, кодек,
  sample rate, каналы), поиск аудиодорожки;
- `error.rs` — `AudioError` и `AudioResult` (`Io`, `Json`, `InvalidInput`,
  `InvalidMeetingId`, `SourceNotFound`, `SourceNotFile`, `SourceEmpty`,
  `ToolMissing`, `ProbeFailed`, `NoAudioStream`, `DurationUnavailable`,
  `ToolFailed`, `OutputExists`, `InvalidOutput`);
- `mod.rs` также содержит санитайзер stderr, чтобы в ошибках не было путей.

Публичный API:

```rust
pub struct AudioImporter { /* base_dir + tools */ }

impl AudioImporter {
    pub fn new(base_dir: impl Into<PathBuf>) -> Self;
    pub fn with_tools(base_dir: impl Into<PathBuf>, tools: AudioTools) -> Self;
    pub fn audio_dir(&self) -> PathBuf;
    pub fn import(&self, source: &Path, meeting_id: &str) -> AudioResult<ImportedAudio>;
}

pub struct ImportedAudio {
    pub output_path: PathBuf,
    pub duration_ms: i64,
    pub source_format: String,
    pub source_codec: String,
}
```

### 2. Интеграция с Tauri

В `src-tauri/src/lib.rs`:

- в `setup` создать `AudioImporter::new(data_dir.clone())`;
- положить в `app.manage(...)` рядом с `Database`;
- не добавлять команды, capabilities и frontend-вызовы;
- не создавать `audio/` при старте: каталог появляется при первом импорте.

### 3. Тесты

Добавить Rust-тесты без реальных записей:

- синтетический WAV (стерео, 8 kHz, короткий тон) генерируется тестом;
- импорт создаёт mono/16 kHz/`pcm_s16le` WAV, длительность > 0;
- повторный импорт того же `meeting_id` не перезаписывает файл;
- неверный `meeting_id` отклоняется;
- отсутствующий/пустой/не-медийный файл даёт типизированную ошибку;
- ffprobe-парсер проверяется на синтетическом JSON без запуска процесса;
- ошибки не содержат абсолютных путей (проверка санитайзера);
- на машине без ffmpeg тесты с процессом помечаются skip, но чистая
  логика и парсер всё равно проверяются.

### 4. CI и документы

- В `rust-lint` job добавить `ffmpeg` в `apt-get install`, чтобы тесты
  импорта выполнялись в CI.
- Обновить `AGENTS.md`: команда проверки ffmpeg, TASK-008 — DONE,
  следующая — TASK-009.
- `PROJECT.md` §4/§6/§8/§9: фактический импорт через системный
  ffmpeg/ffprobe, app data `audio/`, CI с ffmpeg; журнал решений.
- `README.md`/`README.ru.md`: ffmpeg/ffprobe в prerequisites, что импорт
  реализован на уровне Rust, но UI ещё нет.
- `CHANGELOG.md`: импорт и нормализация в `Unreleased`.
- `THIRD_PARTY_LICENSES.md` и `NOTICE`: ffmpeg — внешняя runtime-
  зависимость, не распространяется в репозитории; LGPL-сборка и упаковка —
  TASK-021/TASK-022.
- `tasks/TASK-008-audio-import-ffmpeg.md`: статус, результат, проверки.

## Вне объёма

- ASR, диаризация, эмбеддинги, матчинг, identity.
- UI, file dialog, drag-and-drop, Tauri-команды, frontend-хранилище.
- Очередь, прогресс, ретраи, отмена — TASK-013.
- Retention, удаление аудио, cleanup — TASK-014.
- Импорт/экспорт транскриптов, субтитры, несколько дорожек.
- Бандлинг ffmpeg, лицензионная упаковка установщика, подпись.
- Извлечение кадров, видео-анализ, нормализация громкости (loudness).
- Реальные аудио, видео, имена, PII, ключи, облачные зависимости и
  абсолютные пути в git.

## Definition of Done

- [x] `AudioImporter` реализует probe, нормализацию и атомарную запись
      `audio/<meeting_id>.wav`.
- [x] Выход проверяется как mono/16 kHz/`pcm_s16le`; существующий файл не
      перезаписывается.
- [x] Неверные входы, отсутствие ffmpeg/аудиодорожки и ошибки процесса
      возвращают типизированные ошибки без абсолютных путей.
- [x] `AudioImporter` создаётся в Tauri `setup` и доступен в state; окно
      приложения по-прежнему запускается.
- [x] Тесты с синтетическим WAV проходят; CI устанавливает ffmpeg.
- [x] `npm run ci`, `cargo fmt --check`, `cargo clippy -D warnings`,
      `cargo check`, `cargo test` и `npm run tauri build -- --no-bundle`
      проходят.
- [x] `PROJECT.md`, README EN/RU, CHANGELOG, `THIRD_PARTY_LICENSES.md`,
      `NOTICE`, `AGENTS.md` и результат задачи обновлены.
- [x] В git нет реальных аудио/видео, PII, баз, эмбеддингов, ключей и
      абсолютных путей.
- [x] Сделан осмысленный коммит и push в `origin/main`; CI зелёный.

## Результат

Локальный импорт аудио/видео реализован:

- `src-tauri/src/audio/`:
  - `AudioImporter` с базовым каталогом и настраиваемыми путями
    `AudioTools`;
  - `import()` проверяет `meeting_id`, канонизирует источник, отклоняет
    отсутствующий/пустой/не-файл, вызывает `ffprobe`, пишет
    `<meeting_id>.wav.part` через `ffmpeg`, повторно проверяет выход
    (`pcm_s16le`, 16 kHz, 1 канал) и атомарно переименовывает в
    `audio/<meeting_id>.wav`;
  - существующий файл не перезаписывается (`OutputExists`);
  - `AudioError` покрывает IO/JSON, неверный ID, отсутствие инструмента,
    ошибки probe/ffmpeg, отсутствие аудио/длительности, неверный выход;
  - stderr ffmpeg/ffprobe санитизируется: известные source/temp paths
    заменяются на `<path>`, длина ограничена.
- `src-tauri/src/audio/probe.rs`: разбор `ffprobe -print_format json`
  (`duration`, `format_name`, аудиокодек, sample rate, channels), fallback на
  длительность аудиопотока, ошибки для медиа без аудио и без длительности.
- `src-tauri/src/lib.rs`: `AudioImporter::new(data_dir)` кладётся в Tauri
  state рядом с `Database`; команды, capabilities и frontend не менялись.
- CI: в Linux `rust-lint` добавлен пакет `ffmpeg`, поэтому аудиотесты
  выполняются, а не пропускаются.
- Тесты: 37 Rust-тестов, из них 10 новых — парсер ffprobe, санитайзер,
  импорт синтетического стерео WAV 8 kHz в mono 16 kHz, повторный импорт,
  неверные ID/пути/пустой файл, не-медиа файл. Интеграционные тесты
  пропускаются с сообщением, если ffmpeg/ffprobe недоступны.
- Документы: `PROJECT.md` §4/§6/§8/§9 и журнал, README EN/RU (prerequisites,
  ffmpeg, app data), CHANGELOG, `THIRD_PARTY_LICENSES.md`, `NOTICE`,
  `AGENTS.md`, это задание.

Проверено локально на Linux x64:

- `npm run ci` — lint, typecheck, 2 frontend-теста, i18n и production-сборка
  проходят;
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo check --all-targets`, `cargo test --all-targets` — проходят
  (37 тестов);
- `npm run tauri build -- --no-bundle` — release-сборка проходит;
- собранное приложение запущено с временным `XDG_DATA_HOME`: окно
  открывается, БД создаётся, каталог `audio/` при старте не создаётся
  (появляется только при импорте);
- проверки `git grep`/`git ls-files` не находят секретов, ключей, аудио,
  видео, моделей, баз и абсолютных путей. Cargo-проверки выполнены с
  временным `pkg-config` sysroot из Ubuntu-пакетов в `/tmp`; система не
  изменялась.

ASR, диаризация, эмбеддинги, матчинг, UI, Tauri-команды, file dialog,
очередь, retention, loudness-нормализация, бандлинг ffmpeg и реальные
записи в задачу не входили.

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
  что окно открывается, а БД по-прежнему создаётся;
- импортировать синтетический WAV через Rust-тест и проверить
  `ffprobe`-параметры выхода;
- убедиться, что повторный импорт не перезаписывает файл;
- после push проверить, что CI остался зелёным.

## Риски

| Риск | Митигация |
|---|---|
| ffmpeg отсутствует у пользователя | понятная ошибка `ToolMissing`; prerequisites в README; упаковка LGPL-сборки — TASK-022 |
| ffmpeg зависает на повреждённом файле | `-nostdin`, таймаут процесса — отдельное улучшение TASK-013; сейчас ошибка по exit code |
| Путь или имя файла ломает аргументы | `Command` без shell, канонизация пути, ID по шаблону |
| Битый или неполный WAV после сбоя | `.part` + проверка ffprobe + атомарный rename; `.part` удаляется |
| Утечка абсолютного пути в лог/ошибку | санитайзер stderr, пути не логируются, в git только синтетические tempdir |
| Разные версии ffmpeg дают разный stderr/кодек | проверять только стабильные поля probe; тесты на синтетическом WAV |
| Большие файлы замедляют тесты | короткий тон в тесте, реальные записи не коммитятся |
| Лицензия ffmpeg | системный бинарник не распространяется; для упаковки — только LGPL-сборка |

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md §4–§9, docs/adr/0001-speaker-stack.md §9,
docs/speaker-identity.md §2, tasks/TASK-007-sqlite-schema.md и
tasks/TASK-008-audio-import-ffmpeg.md. Выполни TASK-008: добавь Rust-модуль
audio с ffprobe-метаданными, нормализацией ffmpeg в mono 16 kHz pcm_s16le,
атомарной записью в app data dir audio/<meeting_id>.wav, типизированными
ошибками и тестами на синтетическом WAV. Подключи AudioImporter в Tauri
setup, добавь ffmpeg в CI, обнови PROJECT.md, README EN/RU, CHANGELOG,
THIRD_PARTY_LICENSES.md, NOTICE, AGENTS.md (после TASK-008 — TASK-009) и
результат задачи. Не реализуй ASR, диаризацию, матчинг, UI, Tauri-команды,
очередь, retention, импорт/экспорт и бандлинг ffmpeg; не добавляй реальные
данные, PII, секреты, абсолютные пути и облачные зависимости. Прогони
npm run ci, cargo fmt/clippy/check/test и npm run tauri build -- --no-bundle.
Проверь DoD, сделай коммит и push в origin/main.
```
