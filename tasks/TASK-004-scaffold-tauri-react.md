# TASK-004 — IMPL: скаффолд Tauri + React + TypeScript

Status: DONE
Type: IMPL (скаффолд приложения, без бизнес-логики)
Оценка: 2–3 дня
Зависимости: TASK-002 (design v1), TASK-003b (имя `MeetingMemory`)
Приоритет: следующий после TASK-003b

## Цель

Поднять рабочий каркас десктоп-приложения **MeetingMemory**:

- Tauri 2 + React 19 + TypeScript + Vite;
- Tailwind CSS + shadcn/ui;
- zustand;
- react-i18next с RU/EN без хардкода строк;
- приложение запускается на Linux x64 и показывает стартовый экран.

Задача — только каркас. ASR, диаризация, SQLite, identity, экспорт и реальные
экраны встреч — в следующих задачах.

## Текущее состояние

- Репозиторий: `https://github.com/Spock5618/meetingmemory`, ветка `main`.
- В репозитории уже есть: `PROJECT.md`, `AGENTS.md`, `docs/` со
  спецификацией identity v1, JSON Schema, контракт `core/identity`,
  spike-код и задачи.
- Продуктового кода приложения ещё нет: нет `package.json`, `src/`,
  `src-tauri/`, `node_modules`.
- Имя продукта зафиксировано: **MeetingMemory**. Домен не покупаем.
- README/LICENSE и CI — TASK-006/TASK-005, не здесь.
- Публичная история — один начальный коммит; **не переписывать историю и не делать
  force-push** без отдельного решения.

Перед началом прочитать:

- `AGENTS.md` — правила, включая «Безопасность и утечки»;
- `PROJECT.md` — продукт, стек, roadmap;
- `docs/adr/0001-speaker-stack.md` — стек и ограничения;
- `docs/speaker-identity.md` — зачем нужен `src/core/identity`;
- `docs/core-identity.md` — контракт, который появится позже;
- `tasks/TASK-002-speaker-identity-design.md` и
  `tasks/TASK-003b-name-change-meetingmemory.md` — контекст решений.

## Зафиксированные решения

- Менеджер пакетов: **npm**, один корневой `package.json`, lockfile в git.
- Структура: **root-level Tauri app**, один пакет, без монорепо:
  ```
  package.json
  index.html
  vite.config.ts
  tsconfig.json
  components.json
  src/
    main.tsx
    App.tsx
    styles.css
    components/ui/...
    i18n/
    stores/
    core/            # чистый TS, без Tauri
  src-tauri/
    Cargo.toml
    tauri.conf.json
    capabilities/default.json
    src/
  ```
  Это упрощает Vite/shadcn и соответствует «один пакет, без монорепо».
  Дерево `apps/desktop/` из `PROJECT.md` §8 нужно обновить под фактическую
  структуру.
- Идентификатор бандла: `io.github.spock5618.meetingmemory` (без покупки
  домена).
- Product name / заголовок окна: `MeetingMemory`.
- Никаких сетевых вызовов, телеметрии и облачных зависимостей в каркасе.
- Никаких реальных данных, имён, аудио, эмбеддингов и ключей.

## Объём работ

### 1. Инициализация

- Сгенерировать Tauri 2 + React + TypeScript шаблон **во временном каталоге**
  (например, `/tmp/opencode/meetingmemory-scaffold`), затем перенести нужные
  файлы в репозиторий. Не затирать `docs/`, `tasks/`, `spike/`, `AGENTS.md`,
  `PROJECT.md`, `.gitignore`.
- React 19, TypeScript 5.x, Vite (актуальная стабильная), Tauri 2.x.
- Проверить, что `package-lock.json` и `src-tauri/Cargo.lock` созданы и
  добавлены в git.
- Удалить демо-команду `greet` и демо-контент шаблона.

### 2. Vite и TypeScript

- `vite.config.ts`: порт `1420`, `strictPort: true`, alias:
  - `@` → `./src`;
  - `@core` → `./src/core`.
- `server.watch.ignored`: `**/src-tauri/**`.
- `tsconfig.json` с `strict: true`, `noUncheckedIndexedAccess: true`,
  path-алиасами `@/*`, `@core/*`.
- Скрипты:
  ```json
  {
    "dev": "vite",
    "build": "tsc -b && vite build",
    "typecheck": "tsc --noEmit",
    "test": "vitest run",
    "i18n:check": "node scripts/check-i18n.mjs",
    "tauri": "tauri"
  }
  ```
  Точные команды можно адаптировать, но `dev`, `build`, `typecheck`, `test`,
  `tauri` должны работать.

### 3. Tauri

- `src-tauri/tauri.conf.json`:
  - `productName`: `MeetingMemory`;
  - `identifier`: `io.github.spock5618.meetingmemory`;
  - окно: заголовок `MeetingMemory`, 1100×720, минимум 800×600;
  - `build.devUrl`: `http://localhost:1420`;
  - `build.frontendDist`: `../dist`;
  - `build.beforeDevCommand`: `npm run dev`;
  - `build.beforeBuildCommand`: `npm run build`.
- `src-tauri/capabilities/default.json` — минимальные права, только то, что
  нужно окну. Не добавлять `shell`, `http`, `fs`, `process` и т.п.
- `main.rs` / `lib.rs` — минимальный запуск без демо-команд.
- Иконки — дефолтные Tauri; кастомные не нужны.

### 4. Tailwind + shadcn/ui

- Tailwind CSS (актуальная стабильная; предпочтительно v4 с
  `@tailwindcss/vite`).
- `components.json` для shadcn/ui.
- Добавить базовый `Button` в `src/components/ui/button.tsx` и
  `src/lib/utils.ts` (`cn`).
- Стартовый экран должен использовать Tailwind и shadcn `Button`, а не
  голый CSS.

### 5. i18n

- `react-i18next`, `i18next`.
- Ресурсы:
  - `src/i18n/locales/ru.json`;
  - `src/i18n/locales/en.json`.
- Ключи должны совпадать; `scripts/check-i18n.mjs` рекурсивно сравнивает
  наборы ключей и падает при расхождении.
- Стартовый экран:
  - заголовок `MeetingMemory`;
  - локализованный подзаголовок:
    - RU: «Транскрипты встреч, которые помнят спикеров»;
    - EN: «Meeting transcripts that remember speakers»;
  - переключатель RU/EN;
  - кнопка-заглушка «Начать» / «Get started» (без реального сценария).
- Никаких пользовательских строк в JSX — только через `t(...)`.

### 6. zustand

- `src/stores/useAppStore.ts`:
  - `language: "ru" | "en"`;
  - `setLanguage(language)`;
  - сохранять язык в `localStorage`.
- Подключить язык к i18next при старте и при переключении.

### 7. `src/core`

- Создать `src/core/README.md` с правилом: чистый TypeScript, без импортов
  Tauri, React, БД и сети.
- Создать пустые каталоги-заглушки:
  - `src/core/identity/` — будущий `matchCluster`/merge/split;
  - `src/core/schemas/` — будущие zod-схемы.
- Никакой реализации identity в этой задаче.

### 8. Тесты и проверки

- Vitest + один smoke-тест, например `src/App.test.tsx` или тест стора.
- `npm run typecheck`, `npm run build`, `npm run test`,
  `npm run i18n:check`.
- `cargo check --manifest-path src-tauri/Cargo.toml`.

## Definition of Done

- [x] `npm ci` устанавливает зависимости с чистого состояния.
- [x] `npm run typecheck` проходит.
- [x] `npm run build` собирает frontend.
- [x] `npm run test` проходит.
- [x] `npm run i18n:check` проходит; RU/EN-ключи совпадают.
- [x] `cargo check --manifest-path src-tauri/Cargo.toml` проходит.
- [x] `npm run tauri dev` открывает окно `MeetingMemory` на Linux x64.
- [x] Переключение RU/EN меняет текст на экране.
- [x] В коде нет хардкода пользовательских строк.
- [x] В `src-tauri/capabilities/default.json` нет лишних прав.
- [x] `PROJECT.md` §8 обновлён под фактическую структуру.
- [x] `AGENTS.md` «Текущая задача» обновлён на следующую задачу.
- [x] В git нет `node_modules/`, `dist/`, `target/`, реальных данных и ключей.
- [ ] Сделан осмысленный коммит (или несколько) и push в `origin/main`.

## Результат

Каркас собран в корне репозитория: npm + Vite 8 + React 19 + TypeScript 5.9 +
Tauri 2.13, Tailwind CSS 4 + shadcn/ui `Button`, zustand, react-i18next (RU/EN).

Проверено на Linux x64:

- `npm ci`, `npm run typecheck`, `npm run build`, `npm run test` (2 теста),
  `npm run i18n:check` (7 ключей), `cargo check` — проходят;
- `npm run tauri dev` запускает окно с заголовком `MeetingMemory`
  (окно найдено в X11, размер 1100×720 при масштабе 2);
- стартовый экран и переключение RU/EN проверены скриншотом frontend и
  тестом `src/App.test.tsx`;
- `src-tauri/capabilities/default.json` содержит только `core:default`.

Бизнес-логика, ASR, диаризация, SQLite, identity и экраны встреч в эту задачу
не входили.

## Проверка

```bash
npm ci
npm run typecheck
npm run build
npm run test
npm run i18n:check
cargo check --manifest-path src-tauri/Cargo.toml
npm run tauri dev
```

Для Linux могут понадобиться системные зависимости Tauri 2:

```bash
sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file \
  libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev
```

Если зависимостей нет и установить нельзя — зафиксировать блокер в задаче,
не имитировать успешный запуск.

## Вне объёма

- ASR, диаризация, эмбеддинги, SQLite, очередь задач.
- Реализация `core/identity` и генерация zod-схем.
- Реальные экраны встреч, импорт, экспорт, настройки, онбординг.
- README, LICENSE, CONTRIBUTING, SECURITY, CI — TASK-005/TASK-006.
- Автообновление, подпись, Windows/macOS-сборки.
- Домен, npm-публикация, какие-либо сетевые сервисы.

## Риски

| Риск | Митигация |
|---|---|
| Нет системных зависимостей Tauri | проверить до начала, зафиксировать блокер |
| shadcn/ui несовместим с выбранной версией Tailwind | использовать актуальную стабильную связку, зафиксировать версии |
| Случайно закоммитить `node_modules`/`dist`/`target` | проверить `git status` и `.gitignore` |
| Хардкод строк | `npm run i18n:check` + ревью JSX |
| Слишком большой скоуп | не добавлять ASR/БД/identity в эту задачу |

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md, tasks/TASK-004-scaffold-tauri-react.md,
docs/adr/0001-speaker-stack.md, docs/speaker-identity.md и
docs/core-identity.md. Выполни TASK-004: скаффолд Tauri 2 + React 19 +
TypeScript + Vite + Tailwind + shadcn/ui + zustand + react-i18next.
Работай в корне репозитория MeetingMemory, не переписывай git-историю,
не добавляй реальные данные и ключи. В конце проверь DoD и обнови AGENTS.md.
```
