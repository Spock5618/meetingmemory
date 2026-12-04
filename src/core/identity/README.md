# `core/identity`

Будущее место для чистых функций идентичности спикеров:

- `matchCluster`;
- `mergeClusters` / `splitCluster`;
- `unmatch`;
- `mergePeople`;
- вспомогательные `cosine`, `l2Normalize`, `weightedCentroid`,
  `assignWordsToTurns`.

Контракт, типы, инварианты и коды ошибок — `docs/core-identity.md`.
Реализация появится в TASK-011; в TASK-004 каталог остаётся заглушкой.
