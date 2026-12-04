# `src/core` — чистый TypeScript

Здесь живёт бизнес-логика MeetingMemory, не зависящая от окружения.

Правила:

- только чистый TypeScript и чистые функции;
- **никаких** импортов Tauri, React, браузерных API, БД и сетевых клиентов;
- никаких `Date.now()`, `Math.random()` и `crypto.randomUUID()` — время
  приходит в `ctx.at`, ID выделяются снаружи (см. `docs/core-identity.md`);
- одинаковый вход даёт одинаковый выход; входные объекты не мутируются.

Каталоги:

- `identity/` — будущий контракт `matchCluster`, merge/split, unmatch
  (`docs/core-identity.md`);
- `schemas/` — будущие zod-схемы артефактов (`docs/schemas/`).

Реализация identity и схем в TASK-004 не входит: здесь только каркас.
