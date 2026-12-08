# AGENTS.md — MeetingMemory

## Навигация

Полная карта проекта — `docs/project-map.md`: структура репозитория, модули
frontend и Rust, поток обработки записи, схема БД, команды, подводные камни и
чеклист «с чего начать». Читай её перед первой задачей в новом чате, чтобы не
исследовать проект заново.

Дополнительно: `GLOSSARY.md` — язык предметной области (канонические
термины), `docs/agents/domain.md` — как читать глоссарий и ADR;
`docs/commands.md` — Tauri-команды, DTO и коды ошибок; `docs/adr/README.md` —
индекс архитектурных решений; `tasks/TEMPLATE.md` — шаблон файла задачи;
`src/AGENTS.md` и `src-tauri/AGENTS.md` — правила для соответствующей части
кода.

## Что это

Десктоп-приложение: импорт записи созвона → структурированный транскрипт с
устойчивыми личностями спикеров. Полный план — `PROJECT.md`.

## Главный принцип

Ценность продукта — не транскрипция, а сквозная идентификация спикеров:
один и тот же человек получает один `spk_XXXX` во всех записях.

Поэтому:
- диаризация и эмбеддинги — локальные и наши;
- ASR — заменяемый чёрный ящик: по умолчанию локальный Whisper
  (`whisper-cli`), альтернатива — OpenAI-совместимый API;
- анализ (саммари, решения) — не в MVP, данные отдаются агентам.

## Стек

- Tauri 2 + React 19 + TypeScript + Vite
- SQLite, все данные локально
- Rust для тяжёлого: ONNX, ffmpeg
- UI: Tailwind + shadcn/ui, zustand, react-i18next (RU + EN)
- Лицензия AGPL-3.0, contribution — DCO

## Правила

- Одна задача — один файл в `tasks/`. Не выходить за рамки задачи.
- Перед задачей читать `PROJECT.md` и `docs/adr/`.
- Spike-код — только в `spike/`, в продуктовый код не переносить.
- Никаких облачных зависимостей в ядре продукта.
- Проект `meeting-worker` не трогать вообще.
- Не выбирать ASR-провайдера: подойдёт любой локальный endpoint.

## Нет платных функций

Это постоянное ограничение проекта, а не «пока не сейчас»:

- в приложении не будет подписок, тарифов, платных версий, лицензионных
  ключей, аккаунтов, биллинга, шлюзов оплаты и учёта минут;
- все функции доступны бесплатно, без платных гейтов;
- «подписка» в обсуждениях — только внешняя подписка пользователя на
  Codex/Claude/другого агента. Приложение её не продаёт, не проверяет и не
  проксирует;
- пользователь может подключить свой API-ключ или локальную модель — это
  его прямые отношения с провайдером, в приложении платежей нет.

## Режим UX-итераций

После TASK-022 проект проверяется пользователем в живом приложении.

- Пользователь не пишет задания: он свободно описывает в чате, что не
  нравится или не работает. Агент сам ведёт `tasks/UX-000-feedback-log.md`,
  присваивает ID, приоритет, статус и фиксирует коммит.
- Мелкие правки делаются в текущем чате. Крупная тема оформляется как
  `tasks/UX-0NN-краткое-имя.md` и может занимать несколько чатов; при
  переполнении чата агент оставляет в задаче раздел `Handoff` с готовым
  промптом.
- Локальная проверка — `npm run dev:local`: Vite HMR для frontend и
  инкрементальная пересборка Rust. Релизные бандлы собираются только на
  контрольных точках, не на каждую правку.
- Одна партия правок — ветка `ux/<область>`, `npm run ci`, DCO-коммит.
  `main` остаётся рабочим; UX-партии не смешиваются с release smoke
  (TASK-022b/023/024).

## Оркестрация дорожной карты

Состояние очереди — `tasks/ROADMAP-STATE.md`. Запуск — `/roadmap`:
primary-агент `roadmap-orchestrator` ведёт задачи по одной, делегирует
реализацию `task-implementer`, проверяет diff через `task-reviewer`, сам
запускает CI и коммитит. `DONE` ставится только после ручной проверки
пользователем. Агенты лежат в `.opencode/agents/`.

## Скилы агента

Скилы — `.opencode/skills/`; происхождение и лицензия —
`.opencode/skills/legal/NOTICE.md`. Входные точки:

- `/grill` — интервью по плану или решению, без документов.
- `/grill-with-docs` — интервью, которое по ходу пишет `GLOSSARY.md` и ADR.
- `/handoff` — сжатый handoff для следующего чата.
- «не понял», «wait what» — скил `wait-what` переобъясняет по глоссарию.

`grilling` — движок интервью; `domain-modeling` и `writing-for-agents`
подхватываются при правке глоссария, ADR, `AGENTS.md` или скилов.

## Безопасность и утечки

В git **не попадают**:

- ключи, токены, пароли, SSH/TLS-ключи, сертификаты, дампы keychain,
  `.env` и любые `credentials.*`;
- реальные аудио/видео, записи созвонов, вырезки и транскрипты;
- имена, email, телефоны и другие PII спикеров;
- эмбеддинги, голосовые профили, SQLite-базы, логи с данными;
- абсолютные пути с именем пользователя и локальные конфиги IDE.

Правила:

- примеры и фикстуры — только синтетические: `Person A/B/C`, вымышленные
  встречи, без реальных имён и голосов;
- секреты — только в OS keychain или локальном `.env`; `.env` игнорируется;
- `git add -f` для игнорируемых данных запрещён;
- перед коммитом проверять `git status --short` и `git diff --cached --stat`;
- перед push проверять, что в `git ls-files` нет `data/`, аудио, моделей, БД,
  `.env` и ключей;
- при случайной утечке недостаточно удалить файл: ключ нужно отозвать, а
  данные — удалить из истории; для публичного репозитория это критично.

Минимальный чек перед публикацией:

```bash
git grep --cached -nE '(ghp_|github_pat_|sk-|AKIA|BEGIN .*PRIVATE KEY|TAURI_SIGNING_PRIVATE_KEY)'
git ls-files | grep -E '\.(wav|mp3|m4a|flac|ogg|mp4|mov|webm|onnx|sqlite|sqlite3|db|pem|key|p12|pfx|jks)$'
```

## Команды

```bash
npm ci                  # установка по lockfile
npm run dev             # Vite dev-сервер (порт 1420)
npm run build           # typecheck + production-сборка frontend
npm run lint            # ESLint flat config, падает на warnings
npm run lint:fix        # ESLint с автоисправлением
npm run typecheck       # tsc --noEmit
npm run test            # Vitest
npm run i18n:check      # сверка ключей RU/EN
npm run assets:verify   # манифест runtime-ресурсов, staged-файлы, git ls-files
npm run assets:fetch -- --target <triple>  # скачать/собрать runtime-ресурсы
npm run assets:clean    # удалить staging-ресурсы и кэши
npm run version:check   # SemVer в package.json/Cargo.toml/tauri.conf.json и тег
npm run ci              # lint + typecheck + test + i18n + version + assets + build
npm run tauri dev       # запуск окна MeetingMemory
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path src-tauri/Cargo.toml --all-targets
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
ffmpeg -version           # нужен для импорта и Rust-тестов audio
```

CI — `.github/workflows/ci.yml` (GitHub Actions): запускается на push в
`main`, на pull request и вручную. Job'ы `frontend`, `rust-lint`
(fmt/clippy/check/test, Linux CI ставит `ffmpeg`), `tauri-build` (Linux,
`--no-bundle`) и `platform-check` (Windows/macOS, `cargo check`). Права
workflow — только `contents: read`, секретов нет.
Job `frontend` в CI повторяет шаги `npm run ci`, но без `version:check`;
поэтому перед коммитом запускай локально `npm run ci` целиком.

Релиз — `.github/workflows/release.yml`: только тег `v*` или ручной запуск,
job `verify` (полный CI) и job `publish` (Windows x64, Linux x64, macOS
arm64/x64). `tauri-action` создаёт draft-релиз с подписанными `.sig` и
`latest.json`; публикация — вручную после проверки. Приватный ключ updater и
пароль — только в GitHub secrets, публичный — в `tauri.conf.json`. Процедура —
`docs/releasing.md`.

Для Linux нужны системные зависимости Tauri 2 (`libwebkit2gtk-4.1-dev`,
`libgtk-3-dev`, `libsoup-3.0-dev`, `librsvg2-dev` и т.д.) и `ffmpeg` с
`ffprobe` для импорта/тестов audio. Тесты frontend работают без Tauri.

## Текущая задача

Инженерные доработки вне UX-очереди (по запросу, не блокируют UX):
`tasks/TASK-025-docs-agent-context-pruning.md` — разгрузка `AGENTS.md`;
`tasks/TASK-026-architecture-survey.md` — обзор архитектуры под deep modules.

TASK-012 — IMPL: выравнивание слов по turn'ам — DONE. Задание —
`tasks/TASK-012-word-alignment.md`.

TASK-013 — IMPL: очередь задач, прогресс, ретраи — DONE. Задание —
`tasks/TASK-013-queue-jobs-retries.md`.

TASK-014 — IMPL: retention аудио + cleanup — DONE. Задание —
`tasks/TASK-014-retention-audio-cleanup.md`.

TASK-015 — IMPL: список встреч, карточка, транскрипт и запуск воркера —
DONE. Задание — `tasks/TASK-015-meetings-list-worker.md`.

TASK-016 — IMPL: экран проверки спикеров (вырезка + имя) — DONE. Задание —
`tasks/TASK-016-speaker-review.md`.

TASK-017 — IMPL: раздел «Люди», алиасы, объединение и дополнительный
голосовой профиль — DONE. Задание — `tasks/TASK-017-people.md`.

TASK-018 — IMPL: слияние/разделение кластеров и отмена матча — DONE. Задание —
`tasks/TASK-018-merge-split-unmatch.md`.

TASK-019 — IMPL: экспорт JSON + Markdown — DONE. Задание —
`tasks/TASK-019-export-json-markdown.md`.

TASK-020 — IMPL: онбординг, настройки и выбор моделей — DONE. Задание —
`tasks/TASK-020-onboarding-settings-models.md`.

TASK-020b — IMPL: подключение ASR и выбор модели из доступных — DONE.
Задание — `tasks/TASK-020b-asr-model-discovery.md`.

TASK-021 — IMPL: автообновление и подпись — DONE. Задание —
`tasks/TASK-021-auto-update-signing.md`.

TASK-022 — IMPL: сборки трёх платформ, arm64 Linux, бандлинг ONNX
Runtime/моделей/ffmpeg и winget/brew — DONE. Задание —
`tasks/TASK-022-platform-builds-bundling.md`.

TASK-022b — release smoke — PAUSED: Linux x64 проверен, исправлена утечка
локального build-пути в ffmpeg и добавлены LGPL relink-архивы;
кросс-платформенный smoke вернётся после TASK-022c–022f. Задание —
`tasks/TASK-022b-release-smoke.md`.

TASK-022c — IMPL: локальный Whisper и менеджер моделей — DONE. Движок —
`externalBin` whisper-cli 1.9.6, модели качаются по действию пользователя,
проверяются по SHA-256. Ручная проверка: созвон распознан в живом приложении.
Задание — `tasks/TASK-022c-local-whisper.md`, решение — ADR 0013.

TASK-022g — IMPL: ONNX Runtime 1.23.2 и `api-23` — DONE. Исправлена
несовместимость встроенного ORT 1.22 с крейтом `ort 2.0.0-rc.15`
(`graph_optimization_level is not valid`), из-за которой не работала
диаризация. Задание — `tasks/TASK-022g-ort-1.23.md`.

Сейчас действует режим UX-итераций (см. выше): пользователь проверяет
приложение и описывает проблемы, агент ведёт `tasks/UX-000-feedback-log.md`.
`UX-001` (пере-разбиение спикеров), `UX-010` (приклейка коротких кластеров
как `pyannote community-1`), `UX-009` (переобработка/удаление встречи),
`UX-013` (анимация карточки) и `UX-002` (именование через «Люди») закрыты.
Следующая по приоритету — `UX-016` (P0: удаление записи и спикеров), затем
`UX-017`/`UX-019`, `UX-018`, `UX-007` и остальные `UX-003`–`UX-008`,
`UX-011`, `UX-012`, `UX-014`, `UX-015`. После UX — TASK-022d.

TASK-022d — IMPL: ASR по API — после UX-001…UX-008. Задание —
`tasks/TASK-022d-asr-api.md`.

TASK-022e — IMPL: MCP read-only — после 022d. Задание —
`tasks/TASK-022e-mcp-read-only.md`.

TASK-022f — IMPL: MCP write и внешний ASR — после 022e. Задание —
`tasks/TASK-022f-mcp-write-external-asr.md`.

Затем TASK-023 (smoke на Win/macOS/Linux) и TASK-024 (v0.1.0). Платных
функций в проекте нет.

TASK-011 — IMPL: эмбеддинги + реестр + матчинг — DONE. Задание —
`tasks/TASK-011-embeddings-registry-matching.md`.

TASK-010 — IMPL: локальная диаризация (ONNX) — DONE. Задание —
`tasks/TASK-010-diarization.md`.

TASK-009 — IMPL: ASR-адаптер (OpenAI-compatible) — DONE. Задание —
`tasks/TASK-009-asr-adapter.md`.

TASK-008 — IMPL: импорт + ffmpeg + нормализация — DONE. Задание —
`tasks/TASK-008-audio-import-ffmpeg.md`.

TASK-007 — IMPL: SQLite-схема, миграции, репозитории — DONE. Задание —
`tasks/TASK-007-sqlite-schema.md`.

TASK-006 — DOCS: OSS-упаковка (LICENSE AGPL-3.0, NOTICE,
THIRD_PARTY_LICENSES, README EN/RU, CONTRIBUTING/DCO, SECURITY,
CODE_OF_CONDUCT, шаблоны, CHANGELOG, метаданные) — DONE. Задание —
`tasks/TASK-006-oss-docs.md`.

TASK-005 — IMPL: CI-каркас (ESLint, фиксация Node/Rust, GitHub Actions:
`frontend`, `rust-lint`, `tauri-build`, `platform-check`) — DONE. Задание —
`tasks/TASK-005-ci-scaffold.md`.

TASK-004 (скаффолд Tauri 2 + React 19 + TS + Vite +
Tailwind + shadcn/ui + zustand + react-i18next) — DONE.

TASK-001 (spike), TASK-001b (фикстуры), TASK-002 (design v1), TASK-003
(первичная проверка имени) и TASK-003b (переименование в `MeetingMemory`) —
DONE. `DecisionDeck` — историческое имя, пересмотрено в TASK-003b.
