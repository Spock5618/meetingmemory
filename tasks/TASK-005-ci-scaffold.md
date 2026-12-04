# TASK-005 — IMPL: CI-каркас

Status: DONE
Type: IMPL (CI и lint-конфигурация, без бизнес-логики)
Оценка: 1 день
Зависимости: TASK-004 (скаффолд Tauri + React + TS)
Приоритет: следующий после TASK-004

## Цель

Сделать так, чтобы каждый push в `main` и каждый pull request проходили
воспроизводимую проверку в GitHub Actions:

- frontend: lint, typecheck, unit-тесты, проверка i18n, production-сборка;
- Rust: `cargo fmt --check`, `cargo clippy -D warnings`, `cargo check`;
- Linux: полная сборка Tauri-приложения без бандла;
- Windows/macOS: как минимум `cargo check`, чтобы не ломать платформенную
  компиляцию незаметно.

Задача — только инфраструктура проверок. Бизнес-логика, SQLite, ASR,
диаризация, identity, релизные артефакты и подпись — не здесь.

## Текущее состояние

- Репозиторий: `https://github.com/Spock5618/meetingmemory`, ветка `main`,
  публичный.
- TASK-004 выполнен: Tauri 2 + React 19 + TypeScript 5.9 + Vite 8 +
  Tailwind 4 + shadcn/ui + zustand + react-i18next.
- Есть `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`,
  `src-tauri/Cargo.lock`, `tsconfig.json`, `vite.config.ts`.
- Скрипты уже работают: `dev`, `build`, `typecheck`, `test`, `i18n:check`,
  `tauri`.
- Локально проходят `npm ci`, `npm run typecheck`, `npm run build`,
  `npm run test`, `npm run i18n:check` и
  `cargo check --manifest-path src-tauri/Cargo.toml`.
- **Нет** `.github/` и GitHub Actions.
- **Нет** ESLint и скрипта `lint`, хотя CI по roadmap должен включать lint.
- Нет README, LICENSE, CONTRIBUTING, SECURITY — это TASK-006, не здесь.
- Нет релизных сборок, подписи и автообновления — это TASK-021/TASK-022.

Перед началом прочитать:

- `AGENTS.md` — правила, команды, безопасность;
- `PROJECT.md` §4, §8, §9 — стек, CI/CD, roadmap;
- `tasks/TASK-004-scaffold-tauri-react.md` — что уже сделано;
- `package.json`, `tsconfig.json`, `vite.config.ts`, `src-tauri/Cargo.toml`.

## Зафиксированные решения

- CI: **GitHub Actions**, workflow-файл `.github/workflows/ci.yml`.
- Основная Linux-платформа: `ubuntu-22.04`; Tauri-зависимости ставятся через
  `apt-get`.
- Node: **24 LTS**; версия фиксируется в CI. Добавить `.nvmrc` и
  `engines.node` в `package.json`, чтобы локальная и CI-среда совпадали.
- Rust: **stable** + компоненты `rustfmt`, `clippy`; версия фиксируется
  `rust-toolchain.toml` в корне репозитория.
- Lint: ESLint flat config для TypeScript/React; CI падает на warnings
  (`--max-warnings 0`).
- Linux-сборка: `npm run tauri build -- --no-bundle` — проверяет линковку и
  `beforeBuildCommand`, но не создаёт установочные пакеты.
- Windows/macOS: отдельный матричный job с `cargo check`; полноценные бандлы,
  подпись и релиз — TASK-022.
- Никаких секретов, токенов, `pull_request_target` и прав на запись:
  `permissions: contents: read`.
- Никаких сетевых вызовов из продукта; CI использует только npm, crates.io и
  системные пакеты Ubuntu.
- Кэш: npm — через `actions/setup-node`, Cargo — через
  `Swatinem/rust-cache` с workspace `src-tauri`.
- Один и тот же набор проверок должен запускаться локально одной командой
  `npm run ci`.

## Объём работ

### 1. ESLint

- Добавить devDependencies:
  - `eslint`;
  - `@eslint/js`;
  - `typescript-eslint`;
  - `eslint-plugin-react-hooks`;
  - `eslint-plugin-react-refresh`;
  - `globals`.
- Создать `eslint.config.js` (flat config, ESM).
- Подключить:
  - рекомендованные правила `@eslint/js`;
  - `typescript-eslint` recommended (без type-aware правил, чтобы CI был
    быстрым);
  - `react-hooks` recommended;
  - `react-refresh` с настройкой, совместимой с shadcn/ui: экспорт
    `buttonVariants` из `src/components/ui/button.tsx` не должен считаться
    ошибкой.
- Игнорировать: `node_modules`, `dist`, `src-tauri/target`,
  `src-tauri/gen`, `spike`, `data`, `coverage`.
- Для `src/**` — browser globals, для `scripts/**/*.mjs`, `vite.config.ts` —
  Node globals.
- Добавить скрипты:
  ```json
  {
    "lint": "eslint . --max-warnings 0",
    "lint:fix": "eslint . --fix",
    "ci": "npm run lint && npm run typecheck && npm run test && npm run i18n:check && npm run build"
  }
  ```
- `npm run lint` должен проходить на текущем коде без ослабления правил
  «до зелёного». Если правило даёт ложное срабатывание на shadcn-паттерне —
  точечный override, а не отключение правила для всего проекта.

### 2. Версии toolchain

- Создать `.nvmrc` со значением `24`.
- Добавить в `package.json`:
  ```json
  "engines": {
    "node": ">=24"
  }
  ```
- Создать `rust-toolchain.toml`:
  ```toml
  [toolchain]
  channel = "stable"
  components = ["rustfmt", "clippy"]
  ```
- Убедиться, что `npm ci` и `cargo check` не ломаются от фиксации версий.

### 3. GitHub Actions — `.github/workflows/ci.yml`

Триггеры:

```yaml
on:
  push:
    branches: [main]
  pull_request:
  workflow_dispatch:
```

Общие настройки:

- `permissions: contents: read`;
- `concurrency` с отменой устаревших прогонов для того же ref;
- `timeout-minutes` на каждый job;
- без секретов и без `pull_request_target`.

Обязательные job'ы:

1. **`frontend`** — `ubuntu-22.04`:
   - checkout;
   - `actions/setup-node` с Node 24 и `cache: npm`;
   - `npm ci`;
   - `npm run lint`;
   - `npm run typecheck`;
   - `npm run test`;
   - `npm run i18n:check`;
   - `npm run build`.

2. **`rust-lint`** — `ubuntu-22.04`:
   - checkout;
   - установка Tauri-зависимостей:
     ```bash
     sudo apt-get update
     sudo apt-get install -y libwebkit2gtk-4.1-dev build-essential curl wget \
       file libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev
     ```
   - `dtolnay/rust-toolchain@stable` с `rustfmt` и `clippy`;
   - `Swatinem/rust-cache` с workspace `src-tauri`;
   - `cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check`;
   - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`;
   - `cargo check --manifest-path src-tauri/Cargo.toml --all-targets`.

3. **`tauri-build`** — `ubuntu-22.04`, после `frontend` и `rust-lint`:
   - checkout;
   - Tauri-зависимости `apt-get`;
   - Node 24 + `npm ci`;
   - Rust stable + `rust-cache`;
   - `npm run tauri build -- --no-bundle`.
   - Артефакты не загружать: это проверка сборки, не релиз.

4. **`platform-check`** — матрица `windows-latest`, `macos-15-intel`:
   (`macos-14` снят GitHub с 2026-11-02; macOS arm64-раннеры были
   недоступны по capacity constraints, поэтому используется реальный
   Intel macOS runner; arm64 — TASK-022.)
   - checkout;
   - Rust stable + `rust-cache`;
   - `cargo check --manifest-path src-tauri/Cargo.toml --all-targets`;
   - `ubuntu-22.04` в этой матрице не дублировать: Linux уже покрыт
     `rust-lint`/`tauri-build`.
   - Если runner или платформенная зависимость недоступны, зафиксировать
     блокер в задаче, а не делать job фиктивно зелёным.

### 4. Локальная проверка

- Прогнать полный набор:
  ```bash
  npm ci
  npm run lint
  npm run ci
  cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
  cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
  cargo check --manifest-path src-tauri/Cargo.toml --all-targets
  npm run tauri build -- --no-bundle
  ```
- Для Linux нужны системные зависимости Tauri 2 (см. TASK-004).
- После push проверить run в GitHub Actions: все job'ы зелёные, повторный run
  использует кэш.

### 5. Документы

- `AGENTS.md`: добавить `npm run lint`, `npm run ci` и упоминание CI.
- `PROJECT.md` §8: при необходимости уточнить, что TASK-005 включает
  Linux-сборку без бандла и кросс-платформенный `cargo check`, а релизные
  матрицы/подпись — TASK-022.
- `tasks/TASK-005-ci-scaffold.md`: статус и результат после выполнения.

## Вне объёма

- Бизнес-логика, SQLite, ASR, диаризация, identity, реальные экраны.
- README, LICENSE, CONTRIBUTING, SECURITY, NOTICE, THIRD_PARTY_LICENSES —
  TASK-006.
- Code signing, notarization, updater, GitHub Releases — TASK-021/TASK-022.
- Сборка `.msi`/`.dmg`/`.AppImage`/`.deb` и публикация артефактов — TASK-022.
- Полная матрица `cargo build`/`tauri build` для Windows и macOS — TASK-022.
- CodeQL, Dependabot, `cargo deny`, аудит npm-лицензий, проверка DCO —
  отдельные задачи после TASK-006.
- Настройка branch protection в GitHub — ручное действие после первого
  зелёного run; в коде не фиксируется.

## Definition of Done

- [x] `eslint.config.js` добавлен, `npm run lint` проходит без warnings.
- [x] `npm run ci` проходит локально.
- [x] `.nvmrc`, `engines.node`, `rust-toolchain.toml` добавлены и не ломают
      сборку.
- [x] `.github/workflows/ci.yml` запускается на push в `main`, на pull request
      и вручную.
- [x] Workflow имеет `permissions: contents: read`, concurrency и таймауты.
- [x] `frontend` job зелёный: lint, typecheck, test, i18n:check, build.
- [x] `rust-lint` job зелёный: fmt, clippy с `-D warnings`, check.
- [x] `tauri-build` job зелёный: `tauri build --no-bundle` на Linux.
- [x] `platform-check` зелёный для Windows и macOS; если runner или
      платформенная зависимость недоступны, блокер зафиксирован в задаче, а
      job не замаскирован через `continue-on-error`/`true`. macOS arm64-раннер
      GitHub недоступен по capacity — блокер зафиксирован, реальная проверка
      идёт на `macos-15-intel`; arm64 — TASK-022.
- [x] В CI нет секретов, токенов, `pull_request_target` и прав на запись.
- [x] Кэш npm и Cargo настроен; повторный run не устанавливает всё заново.
- [x] `AGENTS.md` и `PROJECT.md` обновлены.
- [x] В git нет `node_modules/`, `dist/`, `target/`, реальных данных и ключей.
- [x] Сделан осмысленный коммит и push в `origin/main`.

## Результат

Добавлен CI-каркас:

- ESLint 10 flat config (`eslint.config.js`) для TypeScript/React:
  `@eslint/js`, `typescript-eslint` recommended, `react-hooks`,
  `react-refresh`; для `src/components/ui/**` точечно разрешён экспорт
  `buttonVariants` рядом с компонентом; `--max-warnings 0`.
- `npm run lint`, `npm run lint:fix`, `npm run ci`; `engines.node >= 24`.
- `.nvmrc` (24) и `rust-toolchain.toml` (stable + `rustfmt`, `clippy`).
- `.github/workflows/ci.yml`: `push` в `main`, `pull_request`,
  `workflow_dispatch`; `permissions: contents: read`; concurrency с
  отменой устаревших run'ов; таймауты на каждый job.
- Job'ы: `frontend` (lint, typecheck, test, i18n, build), `rust-lint`
  (fmt, clippy `-D warnings`, check), `tauri-build` (Linux,
  `tauri build --no-bundle`), `platform-check` (`cargo check` на
  `windows-latest` и `macos-15-intel`).
- Кэш: npm через `actions/setup-node`, Cargo через `Swatinem/rust-cache`
  с workspace `src-tauri`.

GitHub снял `macos-14` с 2026-11-02
(`The configuration 'macos-14-arm64-us-default' is not supported`).
Два прогона `macos-15` (arm64) не получили runner:
`The job was not acquired by Runner of type hosted even after multiple
attempts` (capacity constraints для macOS arm64) — инфраструктурный блокер
GitHub, не ошибка workflow. Чтобы macOS-проверка оставалась реальной, матрица
переведена на поддерживаемый `macos-15-intel`; job не маскируется через
`continue-on-error`/`true`. Проверка и упаковка arm64 остаются за TASK-022.

Проверено локально на Linux x64:

- `npm ci --dry-run`, `npm run lint` и `npm run ci` — проходят;
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` и
  `cargo check --all-targets` — проходят;
- `npm run tauri build -- --no-bundle` — проходит;
- workflow проверен `actionlint`, YAML валиден.

На машине разработчика не было установленных `-dev` пакетов Tauri, поэтому
cargo-проверки выполнялись с временным `pkg-config` sysroot из тех же
Ubuntu-пакетов; система не изменялась. В CI зависимости ставятся через
`apt-get`.

Бизнес-логика, SQLite, ASR, диаризация, identity, релизные артефакты,
подпись и публикация бандлов в задачу не входили.

## Проверка

```bash
npm ci
npm run lint
npm run ci
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path src-tauri/Cargo.toml --all-targets
npm run tauri build -- --no-bundle
```

После push:

- открыть вкладку Actions и убедиться, что run для `main` зелёный;
- создать тестовый pull request (можно с изменениями только в docs) и
  проверить, что workflow запускается на PR;
- убедиться, что повторный run использует кэш и не тянет зависимости заново.

## Риски

| Риск | Митигация |
|---|---|
| На `ubuntu-22.04` нет dev-пакетов WebKitGTK 4.1 | ставить полный список Tauri-зависимостей через `apt-get` до cargo-шагов |
| ESLint конфликтует с shadcn/ui (`buttonVariants`) | точечный override для `src/components/ui/**`, а не отключение правила глобально |
| `clippy -D warnings` падает на сгенерированном Tauri-коде | не отключать clippy глобально; подавлять только конкретный lint с комментарием |
| `tauri build` долгий и съедает минуты CI | `--no-bundle`, `Swatinem/rust-cache`, отдельный job с таймаутом |
| Windows/macOS runner недоступен или нестабилен | зафиксировать блокер в задаче; не подменять проверку `echo`/`true` |
| Секреты или права на запись в PR из форка | `permissions: contents: read`, никаких секретов, не использовать `pull_request_target` |
| Версии Node/Rust дрейфуют между локальной средой и CI | `.nvmrc`, `engines.node`, `rust-toolchain.toml` |
| Кэш Cargo ломается между платформами | ключ кэша включает ОС; не шарить `target` между Linux/Windows/macOS |

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md, tasks/TASK-005-ci-scaffold.md и
tasks/TASK-004-scaffold-tauri-react.md. Выполни TASK-005: добавь ESLint
(flat config, lint без warnings), зафиксируй Node 24 и Rust stable, создай
.github/workflows/ci.yml с job'ами frontend, rust-lint, tauri-build и
platform-check. Проверь локально npm run ci, cargo fmt/clippy/check и
tauri build --no-bundle. Не добавляй секреты, реальные данные, релизные
артефакты и кросс-платформенную упаковку. В конце проверь DoD, обнови
AGENTS.md и PROJECT.md §8, сделай коммит и push в origin/main.
```
