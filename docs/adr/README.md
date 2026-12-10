# Архитектурные решения (ADR) — индекс

ADR фиксирует одно значимое техническое решение: контекст, выбранный вариант,
рассмотренные альтернативы и последствия. В проекте действует правило:

- ADR фиксирует решение и его обоснование, а код — реализацию этого решения;
- код должен соответствовать действующему ADR; расхождение оформляется
  отдельной задачей, а не тихой правкой документа;
- изменить решение можно только новым ADR или addendum'ом к действующему,
  если исходный текст остаётся исторически верным;
- устаревший ADR не удаляется и не переписывается задним числом: он остаётся
  историей, а актуальное решение — в новом документе или addendum'е.

Файлы лежат в `docs/adr/` и нумеруются `NNNN-краткое-имя.md` (0001…0016).
Номер не переиспользуется. Ссылки из кода, задач и других документов идут по
номеру и имени файла, например `docs/adr/0002-identity-in-rust.md`.

Небольшое решение можно оформить коротко — контекст, решение и последствия в
одном-двух абзацах. Полная структура нужна там, где есть замеры, отвергнутые
варианты или addendum'ы.

Эпохи: 0001 — spike и выбор стека; 0002–0010 — перенос пайплайна и UI в Rust
(TASK-011…TASK-019); 0011–0013 — настройки, поставка и локальный ASR
(TASK-020…TASK-022c); 0014 — видимость новых голосов в «Людях» (UX-017);
0015 — примеры голоса файлами (UX-021); 0016 — атрибуция слов и перекрытия
в транскрипте (UX-003).

## Индекс

| ADR | Решение | Статус | Задача/эпоха | Суть | Ключевые модули |
|---|---|---|---|---|---|
| [0001](0001-speaker-stack.md) | Стек локальной диаризации и эмбеддингов | Принято | TASK-001/001b, TASK-010; UX-001, UX-010 | ONNX Runtime без Python: pyannote segmentation-3.0 и WeSpeaker 256 по умолчанию; намеренный over-cluster (AHC, порог 0.5) и матчинг по центроидам (0.80, margin 0.10). Короткие кластеры не сливаются автоматически; gate 10 с, приклейка 0.60, пост-слияние 0.80. | `src-tauri/src/diarize/` (`segment.rs`, `embed.rs`, `fbank.rs`, `cluster.rs`, `gate.rs`) |
| [0002](0002-identity-in-rust.md) | Матчинг и регистрация реестра в Rust | Принято | TASK-011 | `match_cluster` и `register_diarization` в одной транзакции; тройка `model`/`model_version`/`dim` берётся из `DiarizationModel`; `src/core/identity` остаётся заглушкой. | `src-tauri/src/identity/` (`math.rs`, `matching.rs`, `registry.rs`), `db/` |
| [0003](0003-word-alignment-in-rust.md) | Выравнивание слов по turn'ам в Rust | Принято | TASK-012 | Каждое слово назначается ровно одному turn'у по перекрытию; tie-break и сборка реплик; `persist_alignment` атомарно заменяет `segments`; `src/core/align` не создаётся. | `src-tauri/src/align/` (`assign.rs`, `build.rs`, `persist.rs`) |
| [0004](0004-queue-in-rust.md) | Очередь и пайплайн в Rust | Принято | TASK-013 | Источник истины — таблица `jobs`; один pipeline job на встречу; ретраи, cooperative-отмена, `recover_interrupted`; переход job'а и `meetings.status` в одной транзакции. | `src-tauri/src/queue/` (`lifecycle.rs`, `pipeline.rs`, `runner.rs`, `time.rs`) |
| [0005](0005-audio-retention-in-rust.md) | Retention аудио в Rust | Принято; addendum UX-012 | TASK-014; TASK-020; UX-012 | Удаление WAV по `meetings.audio_delete_after`; транскрипт, эмбеддинги и профили остаются; путь строится из проверенного `meeting_id`; orphan/partial cleanup; с TASK-020 — cleanup раз в 6 часов в worker. С UX-012 — дефолт «не удалять», режимы `keep/after_processing/days`, `after_processing` только на успехе; примеры голоса (UX-021) не трогаются. | `src-tauri/src/retention/` (`deadline.rs`, `files.rs`, `apply.rs`) |
| [0006](0006-ui-commands-and-worker.md) | UI-команды, фоновый воркер и безопасные DTO | Принято | TASK-015 | Тонкие Tauri-команды над сервисами; DTO в `camelCase` без `audio_path`, эмбеддингов и SQL; один `Worker` на OS-потоке; прогресс polling'ом; аудио через asset protocol со scope `$APPDATA/audio/**`. | `src-tauri/src/commands/` (`dto.rs`, `service.rs`), `worker/`, `lib.rs` |
| [0007](0007-speaker-review-in-rust.md) | Ручная проверка спикеров в Rust | Принято | TASK-016 | `assign`/`new`/`rename`/`unknown` в `identity/manual.rs`; вырезка — диапазон существующего аудио (до 8 с); профиль создаётся только по гейтам; `meeting_speakers.samples` добавлен миграцией v2. | `src-tauri/src/identity/manual.rs`, `commands/` |
| [0008](0008-people-directory-in-rust.md) | Справочник людей в Rust | Принято | TASK-017 | Поиск, merge, удаление и дополнительный профиль в `identity/people.rs`; алиасы переносятся при merge; tombstone исключён из поиска; лимит профилей; удаление человека обезличивает кластеры, но сохраняет транскрипт. | `src-tauri/src/identity/people.rs`, `db/people.rs`, `db/profiles.rs` |
| [0009](0009-cluster-edits-in-rust.md) | Ручные правки кластеров в Rust | Принято | TASK-018 | Merge/split/unmatch в `identity/clusters.rs`; split пересчитывает эмбеддинги из WAV через `Diarizer::embed_ranges`; правки запрещены при активном job (`meeting_busy`); транскрипт переподписывается вместе с кластерами. | `src-tauri/src/identity/clusters.rs`, `diarize/embed.rs`, `align/reassign.rs` |
| [0010](0010-export-in-rust.md) | Экспорт `transcript.json` и Markdown в Rust | Принято | TASK-019 | Сборка из одного снимка БД; JSON ровно по схеме v1; `generator` из сохранённого провенанса; `superseded` исключён; запись `.part` + rename; экспорт запрещён во время job. | `src-tauri/src/export/` (`transcript.rs`, `markdown.rs`, `files.rs`), `docs/schemas/` |
| [0011](0011-settings-and-models.md) | Настройки, runtime и миграция моделей | Принято | TASK-020, TASK-020b | `settings` — источник истины, env — fallback; API-ключ только в OS keychain; `Runtime` в `RwLock`; consent для удалённого ASR; смена `active_model` — явная миграция с пересчётом профилей; ASR-модели через `GET /models` (metadata-only). | `src-tauri/src/settings/` (`input.rs`, `secret.rs`, `models.rs`), `runtime.rs`, `asr/probe.rs`, `identity/migration.rs` |
| [0012](0012-packaging-runtime-assets.md) | Упаковка runtime-ресурсов, моделей и ffmpeg | Принято | TASK-022; TASK-022g (addendum) | Манифест `packaging/runtime-assets.json` с URL/размером/SHA-256; LGPL ffmpeg без GPL; бандл pyannote и WeSpeaker, альтернативные модели — по действию пользователя; пять платформ. Addendum заменил ORT 1.22/`api-22` на 1.23.2/`api-23`. | `runtime.rs`, `packaging/runtime-assets.json`, `scripts/` (`fetch-runtime-assets.mjs`, `build-ffmpeg.mjs`, `verify-runtime-assets.mjs`), `tauri.release.conf.json` |
| [0013](0013-local-asr-engine.md) | Движок локального ASR (whisper.cpp) | Принято | TASK-022c | Выбран `externalBin` статического `whisper-cli` 1.9.6, а не FFI: корректные word timestamps есть только с 1.9.6; ведущая тишина компенсируется до выравнивания; модели Whisper — по явному действию; провенанс `asr_provider = "local-whisper"`. | `src-tauri/src/asr/` (`local.rs`, `catalog.rs`), `settings/models_download.rs`, `queue/pipeline.rs` |
| [0014](0014-unmatched-cluster-gets-a-person.md) | Кластер без кандидата получает нового Человека | Принято | UX-017 | `needs_review` без кандидата при 30–120 с или низком качестве становится `new` без профиля; голос сразу виден в «Людях»; `needs_review` — только при кандидате, stale или чужой модели. | `src-tauri/src/identity/matching.rs`, `docs/core-identity.md` |
| [0015](0015-voice-examples-as-files.md) | Примеры голоса: файлы с JSON-манифестом, владелец — Человек | Принято | UX-021 | До трёх чистых WAV 3–8 с на человека по категориям качества; `voices/<person_id>/` с версионированным `manifest.json`; примеры переживают аудио и встречу, удаляются с человеком; схема БД не меняется. | `src-tauri/src/voices/`, `src-tauri/tauri.conf.json` |
| [0016](0016-transcript-speaker-attribution.md) | Транскрипт с атрибуцией слов, перекрытиями и сходством | Принято | UX-003 | Реплика — подряд идущие слова одного говорящего, разрыв на смене и перекрытии, пауза до 700 мс склеивается; несколько спикеров только при одновременной речи; показываем сходство, не вероятность; ниже `score_review` — «Не определён»; `transcript.json` v2 с `speakers[]`, `overlap`, `status`; source separation — после MVP. | `src-tauri/src/diarize/`, `align/`, `voices/`, `export/`, `docs/schemas/` |

Все 16 ADR в шапке явно фиксируют статус «принято»; других статусов
(«реализовано», «пересмотрено») в текстах нет. Наличие модуля в
`src-tauri/src/` подтверждает реализацию, но не заменяет статус ADR.

Addendum'ы не переписывают исходный текст, поэтому читать их нужно вместе с
основной частью:

| ADR | Addendum | Что меняет |
|---|---|---|
| 0001 | §15 (UX-001) | Кластеры короче `min_speech_match_ms` (10 с по умолчанию) уходят в `SPK_UNKNOWN`; гейт стоит в `queue::pipeline`. |
| 0001 | §16 (UX-010) | Приклейка коротких при 0.60 и margin 0.10; пост-слияние при 0.80 и margin 0.10; центроид и профиль не пересчитываются. |
| 0012 | §4 (TASK-022g) | ONNX Runtime 1.23.2 и feature `api-23`; macOS arm64/x64 запинены отдельно. |

## Когда какой ADR читать

- **Диаризация, эмбеддинги, пороги кластеров** — 0001, затем 0011 (каталог
  моделей и миграция `active_model`).
- **Идентичность, матчинг, регистрация `spk_`** — 0002; кластер без
  кандидата и видимость новых голосов — 0014; контракт решений —
  `docs/core-identity.md` §3.
- **Выравнивание слов по репликам** — 0003; про word timestamps локального
  ASR и компенсацию тишины — 0013.
- **Очередь, ретраи, отмена, восстановление job'ов** — 0004; как UI запускает
  и опрашивает воркер — 0006.
- **Retention и удаление аудио** — 0005; preview/apply и периодический
  cleanup — 0011.
- **UI ↔ backend, команды, DTO, asset protocol** — 0006.
- **Проверка спикеров: вырезка, assign/new/rename** — 0007; границы DTO и
  ошибок — 0006.
- **Люди, алиасы, merge людей, удаление человека** — 0008.
- **Примеры голоса: нарезка, хранение, жизненный цикл** — 0015; показ в
  «Людях» — UX-019.
- **Merge/split/unmatch кластеров** — 0009 (сначала 0002).
- **Экспорт JSON и Markdown** — 0010; формат и примеры — `docs/schemas/`.
  Атрибуция слов, перекрытия и сходство в транскрипте — 0016 (вместе с
  0003).
- **Настройки, онбординг, выбор и миграция моделей** — 0011; упаковка,
  загрузка и проверка ресурсов — 0012.
- **Упаковка ресурсов, ffmpeg, ONNX Runtime, релизные артефакты** — 0012;
  процедура — `docs/packaging.md`.
- **Локальный ASR** — 0013; настройки и загрузка моделей — 0011; стыковка с
  выравниванием — 0003.
- **MCP** — ADR пока нет: это задания `tasks/TASK-022e-mcp-read-only.md` и
  `tasks/TASK-022f-mcp-write-external-asr.md`; в существующих ADR решения по
  MCP не искать.

## Связанные документы

- `docs/speaker-identity.md` — спецификация идентичности v1: модель данных,
  пороги и правила допуска, матчинг, статусы `meeting_speakers`, merge/split/
  unmatch, смена модели, перекрытия, экспорт и приватность.
- `docs/core-identity.md` — языко-независимый контракт `core/identity`:
  типы, `matchCluster`, `mergeClusters`, `splitCluster`, `unmatch`,
  `mergePeople`, ошибки и приёмка.
- `docs/schemas/` — JSON Schema draft 2020-12 для внешних контрактов:
  `transcript.schema.json`, `registry.schema.json`, примеры и команда
  проверки (`README.md`).
- `docs/packaging.md` — манифест runtime-ресурсов, команды `assets:*`,
  integrity-правила, ONNX Runtime, LGPL ffmpeg, whisper engine/модели,
  release-конфиги, winget и Homebrew.
- `docs/releasing.md` — канал обновлений, ключи подписи, версия и тег,
  release workflow, публикация, rollback и OS-подпись.
- `PROJECT.md` — общий план: архитектура (§4), данные и схемы (§5), ключевые
  алгоритмы (§6), приватность (§7), OSS-упаковка (§8), roadmap (§9), журнал
  решений (§14).
