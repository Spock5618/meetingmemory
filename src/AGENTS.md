# AGENTS.md — frontend (`src/`)

Локальные правила для React/TypeScript. Корневые правила и карта проекта —
`../AGENTS.md` и `../docs/project-map.md`.

## Структура

- `src/features/<area>/` — самодостаточная фича: экран, компоненты, `api.ts`,
  `types.ts`, `use<Area>Store.ts`, тесты рядом с кодом.
- `src/components/ui/` — примитивы shadcn/ui. Не менять их стиль под задачу,
  если можно обойтись на месте.
- `src/stores/useAppStore.ts` — только навигация и язык. Состояние фичи живёт
  в её сторе.
- `src/lib/` — небольшие общие утилиты (`cn`, `people-refresh.ts`).
- `src/core/` — зарезервировано, кода нет; бизнес-логика в Rust (ADR 0002).
  Не добавлять сюда вторую реализацию идентичности.

## Backend-граница

- `invoke` вызывается **только** из `src/features/*/api.ts`. Компоненты и
  сторы работают с обёртками, а не с `@tauri-apps/api` напрямую.
- DTO приходят в `camelCase`, ошибки — как `{ code }`. Текст для пользователя
  берётся из i18n по коду, а не из backend-сообщения.
- В UI не должны попадать: абсолютные пути, `audio_path`, эмбеддинги, SQL,
  URL ASR, ключи, release notes как HTML, сырой JSON updater.
- Аудио воспроизводится только через `convertFileSrc` и разрешённый asset
  scope `$APPDATA/audio/**`; примеры голоса — через `$APPDATA/voices/**`.
- Новые команды и DTO — см. `docs/commands.md`; команду сначала добавляют в
  Rust и регистрируют в `invoke_handler`, потом обёртку в `api.ts`.

## i18n

- Все пользовательские строки — через `react-i18next`. Хардкод RU/EN в JSX
  запрещён.
- Каждый ключ добавляется сразу в `src/i18n/locales/ru.json` и `en.json`;
  `npm run i18n:check` падает при расхождении.
- Плюрализация и форматирование времени/чисел — средствами i18next, не
  ручной склейкой.

## Стиль и проверки

- Tailwind CSS 4 + `cn()` из `@/lib/utils`; тема — `src/lib/theme.ts`
  (`light | dark | system`), статусы — только семантические токены
  `status-success|warning|danger|info` с `-soft`/`-border`, без хардкода
  `rose/amber/emerald/sky/slate`.
- Алиасы: `@/*` → `src/*`, `@core/*` → `src/core/*`.
- ESLint flat config падает на warnings (`--max-warnings 0`); после правок:
  `npm run lint && npm run typecheck && npm run test`.
- Тесты — Vitest + Testing Library (`jsdom`), файлы `*.test.ts(x)` рядом с
  кодом; настройка — `src/test/setup.ts`. Тесты не должны требовать Tauri:
  `invoke` мокается.
- Не добавлять зависимости без необходимости и без задачи; никаких облачных
  SDK, аналитики и телеметрии.

## Чего не делать

- Не менять формат `transcript.json`/`transcript.md` из UI-задачи — это
  контракт `docs/schemas/` и Rust-экспорта.
- Не дублировать бизнес-правила идентичности/матчинга на TypeScript.
- Не хранить в сторах ключи, пути и персональные данные сверх нужного экрану.
