# Roadmap run state

Оперативное состояние для `roadmap-orchestrator`. Источник истины по продукту —
`PROJECT.md` §9; по отдельной задаче — её файл в `tasks/`.

## Предпосылки

Считаются выполненными: TASK-007–TASK-022, включая TASK-020b и TASK-021.
TASK-022c (локальный Whisper) и TASK-022g (ONNX Runtime 1.23.2) — DONE.
TASK-022b — PAUSED, возобновляется после TASK-022f. Если это не так,
остановись и сверься с `AGENTS.md`.

## Handoff — с чего продолжить (2026-12-06)

Состояние: ветка `main`, коммит `9161d4d`, **48 коммитов впереди
`origin/main`, ничего не запушено**. CI на `main` зелёный (`npm run ci`, 127
frontend-тестов, 414 Rust-тестов, `assets:verify`). Рабочее дерево чистое.

Закрыто на этой сессии: `TASK-022c`, `TASK-022g`, `UX-001` (P0).

### Следующая задача — UX-010 (P1)

Задание готово: `tasks/UX-010-speaker-count-like-original.md`. Работа не
начата, статус `NEW`.

```bash
git checkout -b ux/speaker-count
```

Решения, которые уже приняты и не пересматриваются:

- **не** поднимать порог AHC `cluster_threshold = 0.5` — диагностика UX-001
  показала, что 0.6 уже смешивает разных людей (3→2, 4→3);
- короткие кластеры приклеивать к ближайшему основному по сходству
  центроидов, с порогом **и** отрывом от второго кандидата; только «ничьё»
  уходит в `SPK_UNKNOWN`;
- пост-слияние основных кластеров с очень высоким сходством — чтобы убрать
  фрагменты 10–14 с;
- подсказка «сколько было человек» (аналог `min_speakers`/`max_speakers` в
  pyannote) — опционально, отдельным решением.

Ориентир: оригинальный проект `~/projects/meeting-worker` использует
`pyannote/speaker-diarization-community-1` целиком (только чтение, не менять).

### После UX-010

1. `UX-009` — переобработка и удаление встречи с вопросом «удалить
   эмбеддинги спикеров?» (`tasks/UX-009-reprocess-delete-meeting.md`).
2. `UX-002` — именование через «Люди» с применением имени к прошлым записям.
3. `UX-003`, `UX-004`/`UX-008`, `UX-005`, `UX-006`, `UX-007`.
4. Затем `TASK-022d`…`TASK-022f`, `TASK-022b`, `TASK-023`, `TASK-024`.

### Как проверять изменения

```bash
# приложение (подставляет движок Whisper и ORT 1.23.2)
pkill -f 'tauri dev'; pkill -f 'target/debug/meetingmemory'
npm run dev:local

# автопроверки
npm run ci
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
npm run assets:verify

# smoke диаризации на синтетике (ORT 1.23.2)
ORT_DYLIB_PATH=$PWD/src-tauri/resources/ort/libonnxruntime.so \
MEETINGMEMORY_DIARIZATION_SEGMENTATION_MODEL=$PWD/src-tauri/resources/models/pyannote-segmentation-3.0.onnx \
MEETINGMEMORY_DIARIZATION_EMBEDDING_MODEL=$PWD/src-tauri/resources/models/wespeaker-resnet34-lm.onnx \
MEETINGMEMORY_DIARIZATION_WAV=<синтетический wav> \
cargo test --manifest-path src-tauri/Cargo.toml --lib real_models_smoke -- --ignored --nocapture

# smoke Whisper
MEETINGMEMORY_WHISPER=$PWD/src-tauri/binaries/meetingmemory-whisper-x86_64-unknown-linux-gnu \
MEETINGMEMORY_WHISPER_SMOKE_MODEL=<app_data>/models/asr/whisper-small.bin \
MEETINGMEMORY_WHISPER_SMOKE_AUDIO=<wav> \
cargo test --manifest-path src-tauri/Cargo.toml --lib real_engine_smoke -- --ignored --nocapture
```

### Известные ограничения, о которых помнить

- Нет переобработки встречи (появится в UX-009): эффект любой правки
  диаризации виден только после **повторного импорта** файла; старая встреча
  не пересчитывается.
- Гейт UX-001 сворачивает кластеры с речью `< 10 с` (`min_speech_match_ms`);
  участник, сказавший меньше, попадает в «Другие голоса».
- Проверка на реальной записи (только агрегаты, локально): 47 минут, 802
  turn'а, **69 кластеров**; 4 крупных (797/738/584/457 с) — 4 реальных
  человека; 53 фрагмента по 1–5 с, 2 по 10–14 с. После гейта ~8 строк.
- Отложенные minor: ручные backend-команды (`identity/manual.rs`) формально
  допускают `SPK_UNKNOWN` (через UI недостижимо); прогресс 5% минутами
  (UX-007).
- Утечки: аудио, модели, эмбеддинги, БД и абсолютные пути в git не попадают;
  `assets:verify` ловит runtime-бинарники, полный `repo:check` — в планах.

## Очередь

| ID | Status | Зависит от | Ветка | Коммит | Автопроверки | Ручная проверка | Заметки |
|---|---|---|---|---|---|---|---|
| TASK-022c | DONE | 008, 009, 010, 011, 020, 022 | task/022c | `2c381f9`, `0f868f7`, merge `0275e5d` | зелёные на `main` | пройдена | созвон распознан; UX-замечания в `UX-000` |
| TASK-022g | DONE | 010, 022 | task/022g | `f8259cc`, `932b281`, merge `0275e5d` | зелёные на `main` | нет | ORT 1.23.2 + `api-23`; влит вместе с 022c |
| TASK-022d | TODO | 022c | | | | да | ASR по API |
| TASK-022e | TODO | 022d | | | | да | MCP read-only |
| TASK-022f | TODO | 022e | | | | да | MCP write + внешний ASR |
| TASK-022b | PAUSED | 022c–022f | | | | да | возобновить после 022f, до 023 |
| TASK-023 | TODO | 022b, 022c–022f | | | | да | финальный smoke v0.1.0 |
| TASK-024 | TODO | 023 | | | | да | публикация v0.1.0 |

## UX-очередь

| ID | Приоритет | Статус | Тема |
|---|---|---|---|
| UX-001 | P0 | DONE | Гейт + «Другие голоса», merge `75457c3`; проверено на реальной записи (69 → ~8) |
| UX-002 | P1 | NEW | Именование через «Люди», применение к прошлым записям |
| UX-003 | P1 | NEW | Фрагменты с несколькими голосами в нарезке |
| UX-004 | P1 | NEW | Экран проверки спикеров: «Разделить», сохранён/не сохранён |
| UX-005 | P2 | NEW | Несогласованный выбор человека |
| UX-006 | P1 | NEW | Список записей со статусами, компоновка карточки |
| UX-007 | P2 | NEW | Неточный прогресс (5% минутами) |
| UX-008 | P2 | NEW | Не видно, какой спикер сохранён (с UX-004) |
| UX-009 | P1 | NEW | Переобработка и удаление встречи, вопрос про эмбеддинги |
| UX-010 | P1 | NEW | Приклейка осколков к ближайшему спикеру (как pyannote community-1); задача оформлена, работа не начата |

Детали и коммиты — `tasks/UX-000-feedback-log.md`, крупная тема P0 —
`tasks/UX-001-over-clustering.md`.

## Статусы

- `TODO` — можно начинать, зависимости выполнены или явно перечислены.
- `IN_PROGRESS` — идёт работа в ветке `task/<id>`.
- `REVIEW` — автоматические проверки зелёные, ждём ручную проверку.
- `DONE` — проверено пользователем, смержено в `main`.
- `PAUSED` — временно остановлено; можно возобновить, когда зависимости готовы.
- `BLOCKED` — нужна помощь пользователя; причина записана в заметках.

## Правила

- Одна задача за раз; параллельно можно запускать только read-only ревьюера.
- Ветка `task/<id>` от `main`; слияние — `--no-ff` после ручной проверки.
- `DONE` ставится только после подтверждения пользователя и зелёного CI на
  `main`.
- После каждого перехода обновляй эту таблицу и журнал ниже.
- Если файла задачи нет или в нём нет «Prompt для нового чата» — остановись и
  попроси дописать; не выдумывай задание.
- `TASK-022b` идёт после `TASK-022f` и до `TASK-023`.

## Журнал

| Дата | Задача | Событие | Ссылка |
|---|---|---|---|
| 2026-12-06 | TASK-022c | IN_PROGRESS: ветка `task/022c`, реализация делегирована `task-implementer` | `9ffacce` |
| 2026-12-06 | TASK-022c | Spike + ADR 0013: причина расхождения таймкодов — whisper.cpp 1.8.3; выбран `externalBin` whisper-cli 1.9.6, ведущая тишина компенсируется offset'ом | `docs/adr/0013-local-asr-engine.md` |
| 2026-12-06 | TASK-022c | REVIEW: реализация в `2c381f9`, 2 раунда правок по ревью; автопроверки зелёные, ждём ручную проверку | `2c381f9` |
| 2026-12-06 | TASK-022c | Ручная проверка провалена: `asr_engine_missing` (движок не staged в dev) и `asr_model_missing` при скачанной модели — `save_asr` строит клиент до записи настроек и падает без движка | — |
| 2026-12-06 | TASK-022c | Баг исправлен в `0f868f7`: настройки пишутся до сборки клиента, ошибка движка идёт в runtime, UI обновляет runtime, `dev:local` подхватывает staged-движок; автопроверки и ревью зелёные | `0f868f7` |
| 2026-12-06 | TASK-022g | Создана задача: встроенный ORT 1.22 не грузится крейтом `ort 2.0.0-rc.15` (`graph_optimization_level is not valid`); решение — ORT 1.23.2 + `api-23` | `tasks/TASK-022g-ort-1.23.md` |

## TASK-022g — почему диаризация не работала со встроенным ORT

Воспроизведено на ручной проверке TASK-022c:

```text
# встроенный ORT 1.22 из src-tauri/resources
ModelLoad("graph_optimization_level is not valid")
# системный ORT 1.23
duration_ms=22049 turns=4 clusters=2 dim=256 segmentation_ms=473 total_ms=899  ok
```

`ort 2.0.0-rc.15` маппит `GraphOptimizationLevel::Level3` в
`ORT_ENABLE_LAYOUT = 3` (`ort-sys` rc.15), а уровень появился в ORT 1.23;
в репозитории был запинен 1.22.0 с `api-22`. CI не ловит: тест диаризации
`#[ignore]`, остальное на моках. Исправлено в TASK-022g (ORT 1.23.2 +
`api-23`, guard в `assets:verify`).

## TASK-022c — результаты автопроверок

Проверено оркестратором на ветке `task/022c` после финального раунда правок:

- `npm run ci` — exit 0 (lint, typecheck, frontend 118 tests, i18n 480
  ключей, version, assets, build);
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo check --all-targets` — exit 0;
- `cargo test --all-targets` — 403 passed, 0 failed, 2 ignored;
- `npm run assets:verify` — 4 diarization, 6 ASR-моделей, 5 ORT targets,
  whisper 1.9.6, ffmpeg 7.1.1;
- `git diff --check` — exit 0; `git ls-files` без запрещённых расширений;
  grep секретов и абсолютных путей по staged-диффу чист;
- smoke реального движка (`real_engine_smoke`, `#[ignore]`) прогнан
  исполнителем на синтетическом wav с моделью `small` — 1 passed.

## TASK-022c — ручная проверка (не выполнена)

1. Онбординг на свежих настройках: предлагается локальный Whisper и `small`;
   скачивание в шаге моделей включает локальный режим; выбор API с endpoint
   не затирается скачиванием модели.
2. Менеджер моделей: список шести моделей, скачивание `small` (~190 МБ),
   прогресс, отмена, повтор, смена активной, удаление активной; битый файл
   даёт `asr_model_corrupt`.
3. Таймкоды: синтетический wav с паузой 2 с — вторая фраза начинается
   ~4,0 с, а не ~2,0 с; ведущая тишина компенсируется; слова попадают в
   реплики, диаризация и матчинг работают.
4. Офлайн: обработка без сети с уже скачанной моделью.
5. Утечки: в логах нет URL моделей, путей и SHA-256; ошибки локализованы.
6. Регрессия API: endpoint/consent/keychain и кастомный provider сохраняются.
7. Провенанс: `asr_provider = local-whisper`, `asr_model`; старые встречи не
   перезаписаны; формат экспорта не изменился.
8. Переносится в TASK-023: сборка `externalBin` на Windows/macOS
   (CRT/libgomp), kill на Windows, RTF/RAM на слабом CPU, `large-v3`.

## TASK-022c — отложенные замечания ревью (minor, не блокеры)

- Маркер `<id>.verified` пишется неатомарно и при несовпадении объявляет
  модель corrupt без пересчёта хеша; возможна лишняя перекачка валидного
  файла.
- `docs/packaging.md` стоит уточнить: хеш проверяется при скачивании, маркер
  лишь кэширует результат для активации.
- Перекрытие `start_ms` при zero-length токене в середине слова исправлено
  частично.
- Клик по radio установленной модели в API-режиме всё ещё переключает на
  локальный режим; проверить, что это осознанный выбор пользователя.
- `UiErrorCode` содержит `asr_*` варианты без Rust-конструктора; они
  используются как строковые коды `jobs.error`.
- Doc-комментарий `settings::save_asr` всё ещё говорит, что клиент строится
  до записи в БД (верно только для API-режима).
## Журнал TASK-022g / интеграция

| Дата | Задача | Событие | Ссылка |
|---|---|---|---|
| 2026-12-06 | TASK-022g | Реализация закоммичена, smoke со встроенным ORT 1.23.2 зелёный (turns=4, clusters=2) | `f8259cc` |
| 2026-12-06 | TASK-022g | Ревью: major про host-проверку `assets:verify` (общий `dest` у arm64/x86_64) исправлен, добавлены тесты и addendum ADR 0012 | `932b281` |
| 2026-12-06 | TASK-022g | Влита в `task/022c` для ручной проверки Whisper + диаризации вместе | `c97c2cc` |

## Объединённая проверка `task/022c` + `task/022g` (Linux x64)

После merge `022g` в `022c` прогнано на одном дереве:

- `npm run ci` — exit 0, 125 frontend-тестов, i18n, assets, build;
- `cargo fmt/clippy/check` — exit 0; `cargo test --all-targets` — 404 passed, 0 failed, 4 ignored;
- `npm run assets:verify` — exit 0; `git diff --check` — exit 0;
- `real_models_smoke` со встроенным ORT 1.23.2 — `turns=4 clusters=2 dim=256`, ok;
- `real_engine_smoke` с staged `whisper-cli` и моделью `whisper-small` на том же
  файле — ok (6,07 с);
- `manual_small_model_flow_with_staged_engine` — save без модели → активация →
  транскрипция, ok.

Живое окно (`npm run dev:local`) на этом дереве ещё не проверялось
пользователем.

## Журнал UX

| Дата | Задача | Событие | Ссылка |
|---|---|---|---|
| 2026-12-06 | UX-000 | Пользователь прошёл сквозной сценарий: созвон распознан локальным Whisper. Собраны 8 замечаний, приоритеты P0–P2 | `tasks/UX-000-feedback-log.md` |
| 2026-12-06 | UX-001 | Заведена P0-задача: 4 спикера → ~50 кластеров | `tasks/UX-001-over-clustering.md` |
| 2026-12-06 | TASK-022c | DONE: слита в `main` (`merge 0275e5d`), CI на `main` зелёный | `0275e5d` |
| 2026-12-06 | TASK-022g | DONE: слита в `main` вместе с 022c | `0275e5d` |
| 2026-12-06 | UX-001 | IN_PROGRESS: ветка `ux/over-clustering`, этап диагностики | — |

| 2026-12-06 | UX-001 | REVIEW: гейт + UI в `8634135`, автопроверки и ревью зелёные; нужен повторный импорт записи пользователем | `8634135` |

| 2026-12-06 | UX-001 | Проверено на реальной записи: 69 кластеров, 4 крупных (4 человека), хвост 1–5 с; после гейта ~8 строк | — |
| 2026-12-06 | UX-009 | Заведена: переобработка и удаление встречи (`tasks/UX-009-...`) | — |
| 2026-12-06 | UX-010 | Заведена: приклейка осколков и число спикеров как в pyannote community-1 | — |

| 2026-12-06 | UX-001 | DONE: слито в `main` (`75457c3`), CI на `main` зелёный | `75457c3` |
| 2026-12-06 | UX-010 | Остановлено по просьбе пользователя: задача оформлена, ветка не начата | `tasks/UX-010-speaker-count-like-original.md` |
