# `src/core/schemas` — зарезервировано, кода нет

Планировались zod-схемы артефактов, сгенерированные из JSON Schema
(`docs/schemas/transcript.schema.json`, `docs/schemas/registry.schema.json`).
Генерация не выполнялась: по **ADR 0002** валидация и инварианты реализованы
в Rust — `src-tauri/src/export/` (тесты `transcript.json`) и
`src-tauri/src/identity/`/`db/` (реестр).

Источник истины — JSON Schema в `docs/schemas/` и Rust-типы. Если понадобятся
TypeScript-типы для внешних потребителей экспорта, это отдельная задача;
здесь не заводить вторую реализацию инвариантов.
