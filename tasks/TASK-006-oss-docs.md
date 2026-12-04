# TASK-006 — DOCS: OSS-упаковка и документация

Status: DONE
Type: DOCS (лицензии, README, политики, шаблоны, метаданные)
Оценка: 1–2 дня
Зависимости: TASK-005 (зелёный CI), TASK-003b (имя `MeetingMemory`)
Приоритет: следующий после TASK-005

## Цель

Подготовить публичный репозиторий к внешнему использованию и участию:

- юридически корректная лицензия AGPL-3.0 и атрибуция третьих сторон;
- README на английском и русском: что это, зачем, как собрать и запустить;
- CONTRIBUTING с локальными проверками и DCO;
- SECURITY и CODE_OF_CONDUCT;
- issue/PR-шаблоны и CHANGELOG;
- метаданные пакета, указывающие на репозиторий.

Задача — только документация и упаковка. Бизнес-логика, SQLite, ASR,
диаризация, identity, релизные сборки и подпись не входят.

## Текущее состояние

- Репозиторий: `https://github.com/Spock5618/meetingmemory`, ветка `main`,
  публичный.
- TASK-005 выполнен: CI зелёный, есть `.github/workflows/ci.yml`, ESLint,
  `.nvmrc`, `rust-toolchain.toml`.
- TASK-004 выполнен: Tauri 2 + React 19 + TypeScript + Vite, Tailwind,
  shadcn/ui, zustand, react-i18next; приложение показывает стартовый экран,
  бизнес-логики пока нет.
- `package.json` и `src-tauri/Cargo.toml` уже указывают
  `AGPL-3.0-only`.
- В репозитории есть `PROJECT.md`, `AGENTS.md`, `docs/` со спецификацией
  identity, JSON Schema и ADR 0001.
- **Нет** `README.md`, `README.ru.md`, `LICENSE`, `NOTICE`,
  `THIRD_PARTY_LICENSES.md`, `CONTRIBUTING.md`, `SECURITY.md`,
  `CODE_OF_CONDUCT.md`, `CHANGELOG.md` и issue/PR-шаблонов.
- В `.github/` есть только workflow.
- В git нет реальных записей, PII, баз, эмбеддингов и ключей.

Перед началом прочитать:

- `AGENTS.md` — правила, безопасность, команды;
- `PROJECT.md` §7, §8, §9, §13 — приватность, OSS-упаковка, roadmap,
  решения по имени;
- `docs/adr/0001-speaker-stack.md` §9 — лицензии моделей и ffmpeg;
- `tasks/TASK-004-scaffold-tauri-react.md` — что уже есть в приложении;
- `tasks/TASK-005-ci-scaffold.md` — какие проверки и workflow действуют;
- `package.json`, `src-tauri/Cargo.toml`, `docs/`.

## Зафиксированные решения

- Лицензия: **AGPL-3.0-only**. `LICENSE` — канонический текст GNU AGPL v3
  с `https://www.gnu.org/licenses/agpl-3.0.txt`, без изменений.
- Copyright: `Copyright (C) 2026 MeetingMemory contributors`; личные имена,
  email и домашние адреса в лицензионные файлы не добавлять.
- README: `README.md` — основной английский, `README.ru.md` — полный русский
  перевод. Остальные политики (`CONTRIBUTING`, `SECURITY`,
  `CODE_OF_CONDUCT`) — на английском как стандарт OSS; в `README.ru.md`
  дать краткое описание и ссылки. Полный перевод политик — не в этой задаче.
- Скриншот: один снимок текущего стартового экрана в
  `docs/assets/start-screen.png`. Только синтетический интерфейс, без имён,
  встреч, аудио и реальных данных. GIF с несуществующими сценариями не
  делать.
- SECURITY: отчёт через GitHub Security Advisories / приватный канал
  GitHub. Публичный email и PII не публиковать. Поддержка — только `main`
  до первого релиза, без SLA.
- CODE_OF_CONDUCT: Contributor Covenant 2.1; контакт — через GitHub-профиль
  мейнтейнера, без личного email.
- CONTRIBUTING: DCO, без CLA. Требуется `Signed-off-by` через
  `git commit -s`; автоматическая проверка DCO — отдельная задача после
  TASK-006.
- `NOTICE` и `THIRD_PARTY_LICENSES.md`: перечислить прямые runtime-зависимости
  и отдельно — модели/ffmpeg. Для ещё не встроенных компонентов явно писать
  `planned` / `not bundled yet`, чтобы не создавать ложного впечатления.
- CC-BY-4.0 для весов WeSpeaker ResNet34-LM (VoxCeleb) требует атрибуции:
  авторы, датасет, ссылка на лицензию. Это фиксируется в `NOTICE`.
- CHANGELOG: формат Keep a Changelog 1.1.0, SemVer. Сейчас только
  `Unreleased`; тег и версию релиза не создавать.
- Метаданные пакета: добавить в `package.json` (и, если уместно, в
  `Cargo.toml`) `repository`, `homepage`, `bugs`; имя и лицензия не меняются.
- Никаких секретов, реальных данных, абсолютных путей и облачных
  зависимостей в документации и ассетах.

## Объём работ

### 1. Лицензии и атрибуция

- Создать `LICENSE` с каноническим текстом GNU AGPL v3.
- Создать `NOTICE`:
  - copyright проекта;
  - краткое перечисление ключевых третьих сторон;
  - полная атрибуция CC-BY-4.0 для WeSpeaker ResNet34-LM (VoxCeleb);
  - ссылка на `THIRD_PARTY_LICENSES.md`.
- Создать `THIRD_PARTY_LICENSES.md`:
  - таблица: компонент, версия/источник, лицензия, как используется,
    ссылка;
  - прямые runtime-зависимости: Tauri, React, React DOM, i18next,
    react-i18next, zustand, tailwind-merge, clsx,
    class-variance-authority, Radix Slot;
  - Rust-зависимости: Tauri и его экосистема (по `src-tauri/Cargo.lock`);
  - модели и аудио-стек: pyannote segmentation-3.0 (MIT), WeSpeaker
    ResNet34-LM (CC-BY-4.0), CAM++/ERes2NetV2 (Apache-2.0),
    sherpa-onnx (Apache-2.0), ONNX Runtime (MIT), ffmpeg (LGPL-2.1+,
    только LGPL-сборка) — с пометкой, что они ещё не входят в продукт;
  - ссылки на исходные лицензии и upstream-проекты;
  - явное примечание, что это стартовая ручная инвентаризация, а
    `cargo deny`/аудит npm-лицензий будут отдельной задачей.
- Проверить, что `package.json` и `Cargo.toml` содержат
  `AGPL-3.0-only`, и что README ссылается на `LICENSE`.

### 2. README EN/RU

- `README.md` (EN) и `README.ru.md` (RU) с одинаковой структурой:
  - название, one-liner и назначение;
  - явный статус: каркас, бизнес-логики и релиза пока нет;
  - идея устойчивых `spk_XXXX` и чем это отличается от обычной
    транскрипции;
  - что планируется в v0.1 и чего не будет;
  - стек и ссылка на `PROJECT.md` / `docs/adr/0001-speaker-stack.md`;
  - screenshot стартового экрана с подписью, что это текущий каркас;
  - prerequisites: Node 24, Rust stable, системные зависимости Tauri 2;
  - запуск: `npm ci`, `npm run tauri dev`;
  - проверки: `npm run ci`, `cargo fmt --check`, `cargo clippy`,
    `cargo check`, `npm run tauri build -- --no-bundle`;
  - структура репозитория и ссылки на `docs/`;
  - contributing, security, license.
- Добавить бейджи CI и лицензии; ссылки на workflow и `LICENSE` должны быть
  относительными/работающими.
- Не обещать готовые ASR/диаризацию/экспорт и не выдавать план за
  реализованное поведение.
- Синтетический скриншот `docs/assets/start-screen.png`; проверить, что в
  кадре нет реальных имён, встреч, путей и уведомлений.

### 3. CONTRIBUTING

- Prerequisites и установка: Node 24, Rust stable, системные пакеты Tauri.
- Локальные команды: `npm ci`, `npm run dev`, `npm run lint`,
  `npm run typecheck`, `npm run test`, `npm run i18n:check`,
  `npm run ci`, `cargo fmt`, `cargo clippy`, `cargo check`.
- Правила PR:
  - одна задача — один набор изменений;
  - тесты и i18n для пользовательских строк;
  - `cargo fmt --check` и `clippy -D warnings`;
  - не добавлять секреты, реальные аудио, транскрипты, PII, базы и
    эмбеддинги;
  - не добавлять облачные зависимости в ядро;
  - обновлять `CHANGELOG.md` для заметных изменений.
- DCO: что такое, `git commit -s`, подпись `Signed-off-by`, ссылка на
  `https://developercertificate.org/`; CLA нет.
- Стиль: TypeScript strict, React-функции и хуки, русский/английский i18n,
  Rust `cargo fmt`, минимальные зависимости.
- Как предложить задачу/обсудить изменение через GitHub issues.

### 4. SECURITY и CODE_OF_CONDUCT

- `SECURITY.md`:
  - какие версии поддерживаются (pre-release, только `main`);
  - как сообщить уязвимость через GitHub Security Advisories;
  - что приложить: версия, ОС, шаги, sanitized-логи;
  - что считать чувствительным: аудио, PII, голосовые эмбеддинги, ключи,
    локальная SQLite, supply chain;
  - не открывать публичный issue до исправления;
  - best effort, без SLA и bug bounty.
- `CODE_OF_CONDUCT.md`:
  - Contributor Covenant 2.1;
  - область действия, ожидаемое поведение, enforcement;
  - контакт через GitHub-профиль мейнтейнера, без личного email;
  - ссылка на GitHub Community Guidelines.

### 5. GitHub-шаблоны и CHANGELOG

- `.github/ISSUE_TEMPLATE/bug_report.yml`:
  - версия/commit, ОС, шаги, ожидаемое/фактическое, sanitized-логи;
  - предупреждение не прикладывать реальные аудио, транскрипты, имена и
    ключи.
- `.github/ISSUE_TEMPLATE/feature_request.yml`:
  - проблема, предложение, альтернативы, влияние на приватность.
- `.github/ISSUE_TEMPLATE/config.yml`:
  - ссылки на `SECURITY.md`, `CONTRIBUTING.md`, `docs/`;
  - без пустых/несуществующих контактов.
- `.github/PULL_REQUEST_TEMPLATE.md`:
  - что изменено, как проверено, связанная задача;
  - чеклист: lint/typecheck/test/i18n/build, Rust fmt/clippy/check,
    DCO, отсутствие реальных данных и секретов, обновление docs.
- `CHANGELOG.md`:
  - Keep a Changelog 1.1.0 + SemVer;
  - `## [Unreleased]` с записями о скаффолде, CI и документации;
  - без фиктивного релиза и даты.

### 6. Метаданные и перекрёстные ссылки

- Добавить `repository`, `homepage`, `bugs` в `package.json`; при
  необходимости — `repository`/`homepage` в `src-tauri/Cargo.toml`.
- Проверить ссылки между README EN/RU, `docs/`, `CONTRIBUTING`, `SECURITY`,
  `LICENSE`, `NOTICE`, `THIRD_PARTY_LICENSES.md`, шаблонами и `CHANGELOG`.
- Убедиться, что все относительные ссылки существуют.

### 7. Документы проекта

- `AGENTS.md`: указать, что TASK-006 — DOCS и где лежит задание; после
  выполнения обновить «Текущую задачу» на TASK-007.
- `PROJECT.md` §8: при необходимости отметить, что README/LICENSE/политики
  добавлены, а автоматический лицензионный аудит и DCO-проверка — позже.
- `tasks/TASK-006-oss-docs.md`: статус и результат после выполнения.

## Вне объёма

- Бизнес-логика, SQLite, ASR, диаризация, identity, реальные экраны.
- Изменения CI, кроме добавления бейджа в README.
- Автоматическая проверка DCO, CodeQL, Dependabot, `cargo deny`, аудит
  npm-лицензий — отдельные задачи после TASK-006.
- Релизные артефакты, установщики, подпись, notarization, updater,
  GitHub Releases — TASK-021/TASK-022.
- Публикация в npm, winget, Homebrew, Flatpak, AUR и домен.
- Полный юридический аудит всех транзитивных зависимостей.
- Полный перевод `CONTRIBUTING`/`SECURITY`/`CODE_OF_CONDUCT` на русский.
- Скриншоты и GIF несуществующих экранов.

## Definition of Done

- [x] `LICENSE` содержит канонический AGPL-3.0; `package.json` и
      `Cargo.toml` согласованы с ним.
- [x] `NOTICE` и `THIRD_PARTY_LICENSES.md` добавлены; ключевые зависимости,
      модели и ffmpeg перечислены; CC-BY-4.0 атрибуция WeSpeaker есть;
      плановые компоненты помечены как ещё не встроенные.
- [x] `README.md` и `README.ru.md` добавлены, структура совпадает; статус
      «каркас» указан явно; команды запуска и проверок актуальны.
- [x] Синтетический `docs/assets/start-screen.png` добавлен; реальных
      данных, имён и путей в нём нет.
- [x] `CONTRIBUTING.md` описывает установку, проверки, стиль, PR и DCO
      (`git commit -s`); CLA нет.
- [x] `SECURITY.md` описывает приватный канал, поддерживаемые версии и
      чувствительные данные; личного email нет.
- [x] `CODE_OF_CONDUCT.md` — Contributor Covenant 2.1 с рабочим контактом.
- [x] Добавлены `bug_report.yml`, `feature_request.yml`, `config.yml`,
      `PULL_REQUEST_TEMPLATE.md`; YAML валиден.
- [x] `CHANGELOG.md` в формате Keep a Changelog, без фиктивного релиза.
- [x] `package.json` содержит `repository`, `homepage`, `bugs`.
- [x] Все относительные ссылки в документации работают.
- [x] `npm run ci` проходит; документация не сломала сборку.
- [x] В git нет реальных аудио, транскриптов, PII, баз, эмбеддингов,
      ключей и абсолютных путей.
- [x] `AGENTS.md` и `PROJECT.md` §8 обновлены.
- [x] Сделан осмысленный коммит и push в `origin/main`.

## Результат

Добавлена OSS-упаковка и документация:

- `LICENSE` — канонический GNU AGPL v3, скачанный с
  `https://www.gnu.org/licenses/agpl-3.0.txt`; побайтно сверен с источником.
  `package.json` и `src-tauri/Cargo.toml` содержат `AGPL-3.0-only`.
- `NOTICE` — copyright проекта, FSF-уведомление и отдельная CC BY 4.0
  атрибуция WeSpeaker ResNet34-LM / VoxCeleb (авторы, датасет, ссылки,
  изменение формата на ONNX). Плановые компоненты помечены как ещё не
  входящие в сборку.
- `THIRD_PARTY_LICENSES.md` — таблицы текущих JS- и Rust-зависимостей
  (версии из `package-lock.json` и `src-tauri/Cargo.lock`), системных
  библиотек Linux, tooling и планируемых моделей/ffmpeg. Явно указано, что
  инвентаризация ручная, а `cargo deny`/аудит npm-лицензий — отдельная
  задача.
- `README.md` (EN) и `README.ru.md` (RU) — одинаковая структура: идея
  устойчивых `spk_XXXX`, явный статус «ранний каркас», планы v0.1 и
  non-goals, стек, скриншот, prerequisites, запуск, проверки, структура
  репозитория, ссылки на `docs/`, участие, безопасность и лицензия.
- `docs/assets/start-screen.png` — синтетический снимок текущего стартового
  экрана (1100×720, RU-локализация), полученный headless-браузером с
  локального Vite. В кадре только заголовок, подзаголовок, переключатель
  языка, кнопка-заглушка и строка о локальных данных; реальных имён, встреч,
  аудио и путей нет.
- `CONTRIBUTING.md` — prerequisites, установка, полный набор локальных
  проверок, правила PR, DCO через `git commit -s` (без CLA), стиль и способ
  предложить задачу. Зафиксировано, что автоматической проверки DCO пока
  нет.
- `SECURITY.md` — поддерживается только `main`, приватный канал GitHub
  Security Advisories, состав отчёта, чувствительные данные, best effort без
  SLA и bug bounty; личного email нет.
- `CODE_OF_CONDUCT.md` — Contributor Covenant 2.1 с GitHub-контактом
  мейнтейнера и ссылкой на GitHub Community Guidelines.
- `.github/ISSUE_TEMPLATE/bug_report.yml`, `feature_request.yml`,
  `config.yml` и `.github/PULL_REQUEST_TEMPLATE.md` — формы с
  предупреждениями о реальных данных, private security link и чеклистом
  DCO/проверок.
- `CHANGELOG.md` — Keep a Changelog 1.1.0 и SemVer, только `Unreleased`, без
  фиктивного релиза и даты.
- `package.json` — `repository`, `homepage`, `bugs`;
  `src-tauri/Cargo.toml` — `repository`.
- Обновлены `AGENTS.md`, `PROJECT.md` §8 и журнал решений.

Проверено локально на Linux x64:

- `npm ci` и `npm run ci` — проходят (lint, typecheck, 2 теста, i18n,
  production-сборка);
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo check --all-targets` — проходят;
- `npm run tauri build -- --no-bundle` — проходит;
- YAML issue-шаблонов разбирается без ошибок;
- `LICENSE` совпадает с копией с gnu.org, относительные ссылки проверены,
  `git diff --check` чист;
- проверки `git grep`/`git ls-files` не находят секретов, ключей, аудио,
  моделей и баз. На машине нет установленных `-dev`-пакетов Tauri, поэтому
  cargo-проверки выполнены с временным `pkg-config` sysroot из
  Ubuntu-пакетов; система не изменялась.

Бизнес-логика, SQLite, ASR, диаризация, identity, релизные артефакты,
подпись, автоматический DCO/CodeQL/Dependabot и лицензионный аудит в задачу
не входили.

## Проверка

```bash
npm ci
npm run ci
git status --short
git diff --check
git grep --cached -nE '(ghp_|github_pat_|sk-|AKIA|BEGIN .*PRIVATE KEY)'
git ls-files | grep -E '\.(wav|mp3|m4a|flac|ogg|mp4|mov|webm|onnx|sqlite|sqlite3|db|pem|key|p12|pfx|jks)$'
```

Дополнительно:

- открыть README EN/RU и проверить команды и относительные ссылки;
- проверить, что `LICENSE` совпадает с каноническим текстом GNU;
- проверить YAML issue-шаблонов;
- проверить скриншот на отсутствие реальных данных и PII;
- после push убедиться, что CI остался зелёным.

## Риски

| Риск | Митигация |
|---|---|
| Повреждённый или неполный текст AGPL | взять канонический текст с gnu.org, проверить начало/конец и лицензионные заголовки |
| Пропущена атрибуция CC-BY-4.0 для WeSpeaker | явный блок в `NOTICE`, ссылка на лицензию и VoxCeleb |
| README обещает несуществующие функции | статус «каркас», ссылка на roadmap, никаких «works out of the box» |
| Реальные имена/встречи на скриншоте | только синтетический стартовый экран, проверить кадр |
| Личный email или PII в SECURITY/COC | только GitHub Security Advisories и GitHub-профиль |
| Битые относительные ссылки | пройти по ссылкам вручную после изменения структуры |
| Документация расходится с командами | копировать команды из `AGENTS.md`/CI и прогнать `npm run ci` |
| DCO не проверяется автоматически | зафиксировать ручное требование в CONTRIBUTING; автоматизация — отдельная задача |
| Случайно закоммитить реальные данные или ключи | `git status`, `git ls-files`, проверки из AGENTS |

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md §7–§9 и §13, docs/adr/0001-speaker-stack.md
§9, tasks/TASK-004-scaffold-tauri-react.md, tasks/TASK-005-ci-scaffold.md и
tasks/TASK-006-oss-docs.md. Выполни TASK-006: добавь LICENSE AGPL-3.0,
NOTICE, THIRD_PARTY_LICENSES.md, README.md + README.ru.md, CONTRIBUTING.md
с DCO, SECURITY.md, CODE_OF_CONDUCT.md, CHANGELOG.md, issue/PR-шаблоны и
метаданные repository/homepage/bugs. Используй только синтетический
скриншот стартового экрана. Не добавляй секреты, реальные аудио, PII,
базы, эмбеддинги, релизные артефакты и не меняй бизнес-логику/CI. Прогони
npm run ci и проверки гигиены, обнови AGENTS.md и PROJECT.md §8, проверь
DoD, сделай коммит и push в origin/main.
```
