# `src/core/identity` — зарезервировано, кода нет

Изначально здесь планировались чистые функции идентичности (`matchCluster`,
`mergeClusters`/`splitCluster`, `unmatch`, `mergePeople`, `cosine`,
`l2Normalize`, `weightedCentroid`, `assignWordsToTurns`).

По **ADR 0002** вся идентичность реализована в Rust:

- матчинг — `src-tauri/src/identity/matching.rs`;
- реестр и применение диаризации — `src-tauri/src/identity/registry.rs`,
  `apply.rs`;
- ручные решения и люди — `src-tauri/src/identity/manual.rs`, `people.rs`;
- merge/split/unmatch кластеров — `src-tauri/src/identity/clusters.rs`;
- выравнивание слов — `src-tauri/src/align/`.

Контракт, типы, инварианты и коды ошибок — `docs/core-identity.md` и
`docs/speaker-identity.md`. Реализацию в TS не добавлять: это раздвоит
правила идентичности.
