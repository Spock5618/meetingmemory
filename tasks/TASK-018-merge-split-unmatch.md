# TASK-018 — IMPL: слияние/разделение кластеров и отмена матча

Status: DONE
Type: IMPL (ручное управление кластерами одной встречи: слияние, разделение
по turn'ам и отмена существующего матча; без merge/split людей, экспорта и
настроек)
Оценка: 5–7 дней
Зависимости: TASK-017 (`identity/people`, справочник людей, лимит профилей),
TASK-016 (`identity/manual`, `SpeakerReview`, ручные решения), TASK-015 (UI,
Tauri-мост, DTO, asset protocol, `AudioImporter`), TASK-012 (`align`,
`segments`), TASK-011 (`identity`, `matching`, `meeting_speakers`,
`voice_profiles`, `active_model`), TASK-010 (`Diarizer`, ONNX-эмбеддинги),
TASK-007 (SQLite-репозитории, история)
Приоритет: следующий после TASK-017; четвёртый шаг фазы 2

## Цель

Дать пользователю управлять самими кластерами, когда автоматическая
диаризация ошиблась: два голоса попали в один кластер, один голос разошёлся
на два, или матч уверенно указал не на того человека.

- слить 2–16 кластеров одной встречи в один новый кластер: turn'ы
  объединяются, эмбеддинг пересчитывается, старые кластеры становятся
  `superseded`, транскрипт переподписывается на новый `local_label`;
- разделить один кластер на 2–16 новых по границам turn'ов: эмбеддинг и
  качество каждого диапазона честно пересчитываются из аудио, старый кластер
  становится `superseded`, реплики транскрипта распределяются по новым
  кластерам;
- отменить ошибочный матч: кластер получает статус `rejected`, отвязывается от
  человека и профиля, но человек, профиль и транскрипт не меняются;
- после merge/split заново сопоставить новые кластеры с существующим реестром
  голосов и показать `auto`, кандидатов `needs_review` или `unknown`;
- не создавать автоматически новых людей и профили в ходе ручного
  merge/split: это отдельное явное действие пользователя;
- не отдавать во frontend эмбеддинги, SQL, `audio_path`, URL ASR и ключи;
- сохранить транзакционность: либо все новые кластеры, `superseded`,
  транскрипт и история, либо ничего.

Задача — только операции над кластерами одной встречи. Merge/split людей уже
сделаны в TASK-017. Экспорт — TASK-019, настройки моделей, порогов и
retention — TASK-020.

## Текущее состояние

- `meeting_speakers` уже содержит всё необходимое: `turns_json`, `embedding`,
  `dim`, `model`, `model_version`, `quality`, `samples`, `status`,
  `superseded_by_json`, `link_source`, `profile_id`, `person_id`, `confidence`,
  `runner_up`, `margin`, `candidates_json`, `updated_at`. Миграции не нужны.
- `speaker_link_history.action` уже допускает `merge_clusters`, `split_cluster`
  и `unmatch`; таблица append-only.
- `MeetingSpeakersRepo` умеет `create_in`, `get`, `get_by_label`,
  `list_by_meeting`, `list_labels`, `has_clusters`, `list_by_person`,
  `reassign_person`, `depersonalize_by_person`, `update_link_in`, но не умеет
  помечать кластер `superseded` и выделять свободный `local_label`.
- `SegmentsRepo` умеет только читать `list_by_meeting` и заменять все реплики
  встречи через `replace_for_meeting`; частичной переподписи по метке нет.
- `align` умеет назначать слова/сегменты turn'ам и собирать реплики, но не
  умеет переразмечать уже сохранённые `segments` после split.
- `identity/manual.rs` работает с одним кластером и не меняет `status` на
  `rejected`; `identity/registry.rs` применяет `auto`/`needs_review`/
  `unknown` при регистрации, но эти помощники приватны.
- `matching::match_cluster` уже учитывает речь, качество, модель, stale,
  `score_auto`, `margin_auto` и кандидатов; его можно переиспользовать.
- `Diarizer` умеет диаризовать файл целиком, но не умеет считать эмбеддинг
  произвольного диапазона аудио. Сегментные эмбеддинги в v1 не хранятся,
  поэтому split возможен только пока доступно аудио и настроен диаризатор.
- `SpeakerView` не отдаёт turn'ы; UI не знает границы для разделения.
- `build_meeting_detail` добавляет в `speakers` и `superseded`-кластеры;
  `SpeakerReview` их скрывает. `segments` связываются с кластерами по
  `local_label`.
- `queue::pipeline::registered_turns` при повторном прогоне берёт **все**
  кластеры, включая `superseded`. После merge/split это может вернуть словам
  старые метки. Это надо исправить в TASK-018.
- В git нет реальных аудио, имён, PII, эмбеддингов, баз и абсолютных путей.

Перед началом прочитать:

- `AGENTS.md` — правила, команды, безопасность;
- `PROJECT.md` §3–§7, §9, §14 — сценарий, слои, данные, идентичность,
  приватность, roadmap и журнал решений;
- `docs/speaker-identity.md` §1, §2, §5, §6, §7.1, §7.2, §7.3, §14 —
  сущности, статусы, merge/split/unmatch, приватность;
- `docs/core-identity.md` §2, §4, §5, §6, §9 — `mergeClusters`,
  `splitCluster`, `unmatch`, транзакционность и ошибки;
- `docs/adr/0002-identity-in-rust.md`, `docs/adr/0006-ui-commands-and-worker.md`,
  `docs/adr/0007-speaker-review-in-rust.md`,
  `docs/adr/0008-people-directory-in-rust.md`;
- `tasks/TASK-010-diarization.md`, `tasks/TASK-011-embeddings-registry-matching.md`,
  `tasks/TASK-012-word-alignment.md`,
  `tasks/TASK-015-meetings-list-worker.md`,
  `tasks/TASK-016-speaker-review.md`, `tasks/TASK-017-people.md`;
- `src-tauri/src/identity/`, `src-tauri/src/diarize/`, `src-tauri/src/align/`,
  `src-tauri/src/db/`, `src-tauri/src/commands/`, `src-tauri/src/queue/`,
  `src/features/meetings/`, `src-tauri/migrations/`.

## Зафиксированные решения

1. **Операции живут в Rust `identity/clusters.rs`.** Merge, split, unmatch
   меняют `meeting_speakers`, `segments` и историю. Одной транзакцией
   записываются новые кластеры, `superseded`-патчи, переподпись реплик и
   история. Причины те же, что в ADR 0002/0007/0008: эмбеддинги, SQL и
   аудиопуть не уходят во WebView, частично применённых решений быть не может.
   Решение фиксируется в новом `docs/adr/0009-cluster-edits-in-rust.md`.

2. **Merge кластеров следует `docs/speaker-identity.md` §7.1 и
   `docs/core-identity.md` §4.**
   - вход — 2–16 различных `local_label` одной встречи;
   - все кластеры существуют, `status != superseded`, модель, версия и
     размерность совпадают;
   - turn'ы попарно не пересекаются; при пересечении — `TurnsOverlap`, а не
     «склеиваем как получится»;
   - новый `ms_` ID и новый свободный `local_label` выделяются внутри
     транзакции;
   - `turns` — отсортированное объединение; `speech_ms` — сумма, а не
     пересчёт по объединённым интервалам; `samples` — сумма;
   - эмбеддинг — взвешенное по `speech_ms` среднее центроидов, затем L2;
     нулевая норма — `ClusterNotMergeable`;
   - `quality = min(quality источников)` как честная верхняя оценка; `dim`,
     `model`, `model_version` — от источников;
   - новый кластер создаётся как `unknown`, затем проходит матчинг и получает
     `auto`, `needs_review` или `unknown`;
   - источники становятся `superseded`, `superseded_by = [new_id]`,
     `person_id/profile_id/link_source/confidence/runner_up/margin = null`,
     `candidates = []`, `updated_at = at`;
   - история `merge_clusters`: actor `user`, `meeting_speaker_id = new_id`,
     `person_id = null`, payload ровно
     `{ source_ids, target_id, speech_ms, quality }`.

3. **Split кластера следует §7.2 и `core-identity.md` §5, но с учётом v1.**
   - вход — активный кластер и 2–16 непересекающихся непрерывных диапазонов,
     покрывающих весь кластер;
   - диапазоны отсортированы, начинаются с первого turn'а, заканчиваются
     последним, границы совпадают с границами turn'ов;
   - каждый диапазон содержит ≥ 1 turn и ≥ `MIN_SPLIT_RANGE_MS = 1000` мс
     речи; иначе `InvalidSplitRanges`;
   - `turns` каждого нового кластера — turn'ы диапазона; `speech_ms` — сумма
     их длительностей;
   - эмбеддинг и quality диапазона считаются заново из аудио: для каждого
     turn'а берутся окна до `embed_window_ms`, каждое окно эмбеддится
     WeSpeaker, центроид — взвешенное по длительности среднее, quality —
     средний косинус окон к центроиду, `samples` — число окон;
   - старый кластер становится `superseded`, `superseded_by = [new_ids...]`
     и очищается так же, как при merge;
   - новые кластеры создаются в порядке диапазонов, затем каждый отдельно
     матчится;
   - история `split_cluster`: actor `user`, `meeting_speaker_id = source_id`,
     `person_id = null`, payload ровно
     `{ source_id, new_ids, ranges }`, где `ranges` — входные диапазоны
     `{start_ms, end_ms}`.
   - Если аудио уже удалено retention'ом, диаризатор не настроен или модель
     диаризатора не совпадает с моделью кластера — split недоступен
     (`split_audio_unavailable`, `diarizer_not_configured`,
     `model_mismatch`). Это осознанное ограничение v1: сегментные эмбеддинги
     не хранятся.

4. **После merge/split матчинг перезапускается, но новых людей не создаёт.**
   - используется `matching::match_cluster` с активными и stale-профилями,
     `settings` и `active_model`;
   - `Auto` → `auto` + `link_source = auto`, профиль, человек, score/margin,
     история `match` actor `auto`;
   - `NeedsReview` → `needs_review`, кандидаты и score по правилам §6;
   - `Unknown` → `unknown` без ссылок;
   - `New` намеренно **не** создаёт `spk_`/`vp_`: новый кластер остаётся
     `needs_review` без кандидатов, пользователь сам создаёт человека или
     подтверждает существующего. Автоматическое создание людей остаётся
     прерогативой обычного пайплайна; в ручной операции оно было бы
     неожиданным.
   - `needs_review`/`unknown` историю не пишут; это пересчёт, а не действие.

5. **Транскрипт переподписывается вместе с кластерами.**
   - merge: `segments.local_label` всех источников меняется на новый
     `local_label` одной SQL-операцией; текст и `words_json` не меняются;
   - split: реплики источника переразмечаются по новым turn'ам. Для реплик с
     `words_json` каждое слово назначается новому turn'у по перекрытию и
     снапингу, затем реплики собираются по смене метки и паузе
     `> SEGMENT_PAUSE_MS`; текст сохраняется. Для fallback-реплик без слов
     каждый `AsrSegment` целиком назначается диапазону с максимальным
     перекрытием — разбить текст без таймкодов нельзя, это ограничение
     документируется;
   - старые `segments` источника удаляются, новые вставляются в той же
     транзакции; реплики других кластеров не трогаются;
   - после операции `build_meeting_detail` сразу связывает реплики с новыми
     кластерами, без повторного ASR, выравнивания и вызова воркера.

6. **Свободные метки и ID выделяются детерминированно.**
   - `ms_` ID — существующий `ids::allocate(MeetingSpeaker)`;
   - `local_label` — максимальный числовой суффикс среди всех `SPK_<digits>`
     встречи (включая `superseded`) плюс 1; формат `SPK_{n:02}`;
     `SPK_UNKNOWN` не переиспользуется и не участвует в нумерации;
   - для split метки выделяются последовательно до вставки, чтобы не
     столкнуться с `UNIQUE(meeting_id, local_label)`; повторное использование
     меток старых `superseded`-кластеров запрещено.

7. **Unmatch следует §7.3 и `core-identity.md` §6.**
   - доступен только для `auto`, `confirmed`, `new` с `person_id`;
   - статус `rejected`, `link_source = user`, `person_id/profile_id = null`,
     `confidence/runner_up/margin = null`, `candidates = []`,
     `updated_at = at`;
   - человек, профиль и сегменты не меняются; профиль можно отдельно
     отправить в `rejected` в TASK-020;
   - история `unmatch`: actor `user`, `meeting_speaker_id`,
     `person_id = previous_person_id`, payload
     `{ previous_person_id, previous_profile_id, previous_confidence,
     reason }`; `reason = "user_rejected"`;
   - для `needs_review`/`unknown`/`rejected`/`superseded` — `SpeakerNotLinked`;
     повторный unmatch — тоже ошибка, а не no-op.

8. **Правки запрещены во время активной обработки встречи.**
   Если `JobsRepo::active_for_meeting` возвращает `pending`, `running` или
   job, ждущий ретрая, — `meeting_busy`. Иначе воркер и ручная операция могут
   одновременно переписать кластеры и `segments`. Проверка выполняется в
   начале и повторно внутри транзакции. `split` дополнительно сверяет
   `id`, статус, turn'ы, модель и размерность кластера после инференса; если
   кластер изменился — `speaker_changed`.

9. **Split считается вне транзакции, записывается — внутри.**
   Сначала `prepare_split` валидирует встречу, кластер и диапазоны и
   возвращает план. Затем сервис проверяет аудио/диаризатор и считает
   эмбеддинги. Затем `apply_split` в транзакции повторно читает кластер,
   сверяет план и пишет всё одной транзакцией. Долгий ONNX-инференс не
   держит мьютекс SQLite.

10. **DTO остаются безопасными.**
    `SpeakerView` получает `turns: [{startMs, endMs}]`; этого достаточно для
    диалога разделения. Новый результат merge/split —
    `ClusterEditResult { detail, localLabels }`. `unmatch` возвращает
    `MeetingDetail`. Эмбеддинги, SQL, `audio_path`, URL ASR, ключи и
    профильные векторы не сериализуются. `UiError` остаётся `{ code }`.

11. **Новых зависимостей и миграций нет.** Используются существующие
    `rusqlite`, `serde`, `serde_json`, `ort`, React, zustand, i18next и
    текущие компоненты shadcn/ui.

12. **Повторный прогон очереди не должен использовать `superseded`.**
    `queue::pipeline::registered_turns` фильтрует кластеры по
    `status != superseded`; это отдельный регрессионный тест, а не смена
    поведения очереди. Сегменты, сохранённые после merge/split, остаются
    источником истины при ретрае.

## Объём работ

### 1. Эмбеддинги диапазонов в `diarize`

`src-tauri/src/diarize/`:

- добавить `RangeEmbedding`:

  ```rust
  #[derive(Clone, PartialEq)]
  pub struct RangeEmbedding {
      pub embedding: Vec<f32>, // L2-normalized
      pub dim: usize,
      pub quality: f64,
      pub samples: i64,
  }
  ```

  `Debug` печатает `dim`, `quality`, `samples` и `[redacted; dim=N]`, без
  значений вектора;

- добавить `Diarizer::embed_ranges`:

  ```rust
  pub fn embed_ranges(
      &self,
      wav_path: &Path,
      ranges: &[Vec<TimeRange>],
  ) -> DiarizeResult<Vec<RangeEmbedding>>;
  ```

  - читает WAV один раз через существующий `wav::read_wav`;
  - для каждого диапазона обходит его turn'ы; turn длиннее
    `embed_window_ms` делится на последовательные окна по
    `embed_window_ms` (последнее — не короче `min_embed_ms`, иначе
    перераспределяется); turn короче окна эмбеддится целиком;
  - каждое окно кропается из PCM-семплов по `ms_to_samples` и идёт в
    `Embedder::embed`; окна вне длины файла — типизированная ошибка;
  - центроид — взвешенное по длительности среднее, затем L2; quality —
    средний косинус окон к центроиду; `samples` — число окон;
  - пустой диапазон или отсутствие окон — `DiarizeError::Inference` с
    санитизированным сообщением, без путей и векторов;
  - сессии ONNX блокируются существующим `Mutex`, как в `diarize`.

- вынести чистую функцию нарезки turn'а на окна (например,
  `fn turn_windows(turn: &TimeRange, window_ms: i64, min_ms: i64) ->
  Vec<TimeRange>`) и покрыть её тестами без ONNX:
  - короткий turn — одно окно;
  - ровно `window_ms` — одно окно;
  - длинный turn — несколько окон, все ≥ `min_embed_ms`, без наложений;
  - нулевая/отрицательная длина и границы вне допустимого — ошибка.

- реальный `embed_ranges` тестируется существующим способом: только при
  заданных моделях/`ORT_DYLIB_PATH`, иначе `#[ignore]` или env-gated тест.
  Основные тесты TASK-018 не должны требовать ONNX.

### 2. Репозитории и переразметка сегментов

`src-tauri/src/db/meeting_speakers.rs`:

- `MeetingSpeakersRepo::supersede_in(conn, id, superseded_by: &[String],
  at: &str) -> DbResult<()>`:
  - `status = 'superseded'`, `person_id = NULL`, `profile_id = NULL`,
    `link_source = NULL`, `confidence = NULL`, `runner_up = NULL`,
    `margin = NULL`, `candidates_json = '[]'`,
    `superseded_by_json = ...`, `updated_at = at`;
  - `superseded_by` непустой и уникальный; ошибка не содержит эмбеддингов;
- общий помощник `next_local_labels(conn, meeting_id, count)` можно держать в
  `identity/clusters.rs` (ему нужен `list_labels`), а не в репозитории;
- существующий `create_in` оставить как есть: новый кластер создаётся
  `unknown`, затем матчинг переводит его в нужный статус.

`src-tauri/src/db/segments.rs`:

- `relabel_in(conn, meeting_id, from_labels: &[String], to_label: &str) ->
  DbResult<usize>` — по одному `UPDATE segments SET local_label = ?` на метку
  в пределах встречи;
- `delete_by_label_in(conn, meeting_id, local_label) -> DbResult<usize>`;
- `insert_in(conn, meeting_id, segment: &NewSegment) -> DbResult<()>` с той же
  валидацией, что у `replace_for_meeting`;
- `replace_for_meeting` оставить для TASK-012; новых миграций нет.

`src-tauri/src/align/`:

- добавить `reassign_segments`:

  ```rust
  pub fn reassign_segments(
      segments: &[Segment],
      turns: &[Turn],
  ) -> AlignResult<Vec<NewSegment>>;
  ```

  - каждая входная реплика обрабатывается отдельно;
  - при непустых `words` слова назначаются новым turn'ам через существующие
    `assign_all_words`, затем собираются в подреплики по смене метки и паузе
    `> SEGMENT_PAUSE_MS`; `start_ms`/`end_ms` — по словам, текст — trimmed
    слова через пробел;
  - при пустых `words` строится один `AsrSegment` и назначается целиком через
    `assign_all_segments`; текст и таймкоды реплики сохраняются;
  - результат сортируется по `start_ms`, `end_ms`, `local_label`;
  - если turn'ов нет — `AlignError::NoTurns`; слова, не нашедшие turn,
    отбрасываются только если вышли за snap-окно (в корректном split этого
    быть не должно);
  - `pub use` в `align/mod.rs`;
  - тесты: реплика, пересекающая границу нового диапазона, делится по словам;
    fallback-реплика целиком уходит в диапазон с максимальным перекрытием;
    реплики вне изменяемого кластера не переразмечаются.

### 3. `identity/clusters.rs`

Создать `src-tauri/src/identity/clusters.rs` и `pub mod clusters;` в
`identity/mod.rs`.

```rust
pub const MAX_MERGE_CLUSTERS: usize = 16;
pub const MAX_SPLIT_CLUSTERS: usize = 16;
pub const MIN_SPLIT_RANGE_MS: i64 = 1_000;

#[derive(Debug, Clone, PartialEq)]
pub struct MergeClustersOutcome {
    pub target_id: String,
    pub target_label: String,
    pub source_ids: Vec<String>,
    pub source_labels: Vec<String>,
    pub match_decision: MatchDecision,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SplitPlan {
    pub meeting_id: String,
    pub source_id: String,
    pub source_label: String,
    pub source_model: String,
    pub source_model_version: String,
    pub source_dim: i64,
    pub source_turns: Vec<TimeRange>,
    pub ranges: Vec<Vec<TimeRange>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SplitOutcome {
    pub source_id: String,
    pub new_ids: Vec<String>,
    pub new_labels: Vec<String>,
    pub match_decisions: Vec<MatchDecision>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct UnmatchOutcome {
    pub cluster_id: String,
    pub previous_person_id: String,
    pub previous_profile_id: Option<String>,
}

pub fn merge_clusters(
    db: &Database,
    meeting_id: &str,
    local_labels: &[String],
    at: &str,
) -> IdentityResult<MergeClustersOutcome>;

pub fn prepare_split(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    ranges: &[TimeRange],
) -> IdentityResult<SplitPlan>;

pub fn apply_split(
    db: &Database,
    plan: &SplitPlan,
    embeddings: &[RangeEmbedding],
    at: &str,
) -> IdentityResult<SplitOutcome>;

pub fn unmatch_cluster(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    at: &str,
) -> IdentityResult<UnmatchOutcome>;
```

Общее:

- валидировать `meeting_id`, `local_label`, `at`, непустые списки и диапазоны;
  ошибки без имён, эмбеддингов и путей;
- `ensure_meeting_editable(conn, meeting_id)` — встреча существует, нет
  активного job; иначе `MeetingNotFound`/`MeetingBusy`;
- все записи одной транзакцией `conn.transaction()`;
- `Debug` не печатает векторы и текст транскрипта;
- матчинг — только через существующий `match_cluster` и настройки
  `SettingsRepo::identity_settings`/`active_model`; если реестр уже существует,
  а `active_model` нет — `ActiveModelMissing`.

`merge_clusters`:

1. Проверить 2–16 меток, дубликаты запрещены; загрузить кластеры, все
   активные (`status != superseded`) и одной встречи.
2. Проверить одинаковые `model`/`model_version`/`dim`; иначе `ModelMismatch`.
3. Отсортировать turn'ы; любые пересечения (`next.start_ms < prev.end_ms`) —
   `TurnsOverlap`.
4. Выделить новый `local_label` и `ms_` ID; собрать центроид, `quality`,
   `samples`, `speech_ms` по правилам выше; нулевая норма — `ClusterNotMergeable`.
5. `create_in` нового кластера, `supersede_in` каждого источника с
   `[new_id]`, переподписать `segments` источников на новый `local_label`.
6. Записать историю `merge_clusters` ровно по контракту; она идёт до событий
   `match`, чтобы аудит сначала фиксировал структурную операцию.
7. Пересчитать матчинг нового кластера: `Auto` → `apply_auto`,
   `NeedsReview`/`New` → `apply_review`, `Unknown` → `apply_unknown`.
8. Закоммитить и вернуть `MergeClustersOutcome`, включая решение матчинга.

`prepare_split`:

1. Проверить встречу, отсутствие активного job, существование кластера и
   `status != superseded`.
2. Проверить диапазоны:
   - 2–16 штук, отсортированы, непрерывны, первый начинается с первого turn'а,
     последний заканчивается последним;
   - каждая граница совпадает с границей turn'а;
   - каждый диапазон содержит ≥ 1 turn и ≥ 1000 мс суммы речи;
   - turn'ы не пересекают границы диапазонов; все turn'ы использованы ровно
     один раз.
3. Вернуть `SplitPlan` без записи в БД. Аудио и диаризатор здесь не
   проверяются — это делает сервис.

`apply_split`:

1. Проверить `at`, длину `embeddings == plan.ranges.len()`, модель/версию
   плана, каждую размерность, конечность, ненулевой L2, `quality ∈ [0,1]`,
   `samples >= 1`; иначе `ModelMismatch`/`InvalidDiarization`/`InvalidSplitRanges`.
2. В транзакции повторно прочитать встречу и кластер; сравнить `id`, статус,
   `model`, `model_version`, `dim`, turn'ы с планом. Расхождение —
   `SpeakerChanged`.
3. Выделить N меток и N `ms_` ID; создать кластеры в порядке диапазонов:
   `turns` диапазона, `speech_ms` — сумма turn'ов, `samples`/`quality`/
   `embedding` из `RangeEmbedding`, модель и версия — из источника.
4. Пометить источник `superseded` с `superseded_by = new_ids`.
5. Переразметить `segments` источника через
   `align::reassign_segments`; удалить старые реплики источника, вставить
   новые. Если реплик не было — просто удалить (no-op).
6. Записать историю `split_cluster` ровно по контракту; она идёт до событий
   `match`.
7. Для каждого нового кластера выполнить матчинг и применить решение по тем же
   правилам, что в merge (`New` → `needs_review` без создания человека).
8. Закоммитить и вернуть `SplitOutcome`.

`unmatch_cluster`:

1. Проверить встречу, отсутствие активного job, кластер и `status` —
   только `auto`/`confirmed`/`new`; иначе `SpeakerNotLinked`.
2. Запомнить предыдущие `person_id`, `profile_id`, `confidence`.
3. Обновить кластер в `rejected` по правилам выше.
4. Записать `unmatch` с предыдущими значениями и `reason = "user_rejected"`.
5. Не менять `voice_profiles`, `people` и `segments`.

`identity/registry.rs`:

- вынести `apply_auto`, `apply_review`, `apply_unknown`, `to_db_candidates` в
  общий `identity/apply.rs` как `pub(crate)`, без изменения поведения;
- `apply_new` оставить в `registry` (он создаёт человека и профиль);
- `clusters.rs` использует `apply_auto`/`apply_review`/`apply_unknown`;
- добавить тест, что регистрация и ручные операции применяют одинаковый
  `match`-payload.

`identity/error.rs`: добавить варианты

- `MeetingBusy`,
- `ModelMismatch`,
- `ClusterNotMergeable`,
- `TurnsOverlap`,
- `InvalidSplitRanges`,
- `SpeakerNotLinked`,
- `SpeakerChanged`.

Сообщения без PII, путей и векторов.

### 4. Tauri-команды, DTO и сервисы

`src-tauri/src/commands/dto.rs`:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnView {
    pub start_ms: i64,
    pub end_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeRangeInput {
    pub start_ms: i64,
    pub end_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClusterEditResult {
    pub detail: MeetingDetail,
    pub local_labels: Vec<String>,
}
```

- в `SpeakerView` добавить `pub turns: Vec<TurnView>`; остальные поля не
  меняются;
- `build_meeting_detail` заполняет `turns` из `cluster.turns`;
- `TurnView`/`TimeRangeInput` не содержат ничего чувствительного.

`src-tauri/src/commands/service.rs`:

```rust
pub fn merge_speakers(
    db: &Database,
    meeting_id: &str,
    local_labels: &[String],
    now: &str,
) -> Result<ClusterEditResult, UiError>;

pub fn split_speaker(
    db: &Database,
    audio: &AudioImporter,
    diarizer: Option<&Diarizer>,
    meeting_id: &str,
    local_label: &str,
    ranges: &[TimeRangeInput],
    now: &str,
) -> Result<ClusterEditResult, UiError>;

pub fn unmatch_speaker(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    now: &str,
) -> Result<MeetingDetail, UiError>;
```

- `merge_speakers`/`unmatch_speaker` — короткие, работают только с SQLite;
- `split_speaker`:
  1. `prepare_split` (без аудио);
  2. проверить `meeting.audio_path.is_some()`, собрать путь
     `audio.audio_dir().join(format!("{meeting_id}.wav"))`, проверить
     `symlink_metadata`: регулярный файл, не symlink, не каталог; иначе
     `split_audio_unavailable`;
  3. `diarizer.ok_or(DiarizerNotConfigured)`;
  4. сравнить `diarizer.config().embedding_model_id`/`model_version` с
     `plan.source_model`/`source_model_version`; иначе `model_mismatch`;
  5. `diarizer.embed_ranges(path, &plan.ranges)`; `FileNotFound`/`FileNotFile`/
     `FileEmpty`/`Io` → `split_audio_unavailable`, `ModelMismatch` →
     `model_mismatch`, остальные ошибки → `split_failed`;
  6. `apply_split`; собрать `MeetingDetail` и `ClusterEditResult`.
- в сервисе не логировать абсолютные пути и не возвращать их;
- worker не уведомляется: очередь в этих операциях не участвует.

`src-tauri/src/commands/mod.rs`:

```text
merge_speakers(meetingId, localLabels) -> ClusterEditResult
split_speaker(meetingId, localLabel, ranges) -> ClusterEditResult
unmatch_speaker(meetingId, localLabel) -> MeetingDetail
```

- `split_speaker` — `async` + `tauri::async_runtime::spawn_blocking`, потому
  что ONNX-инференс и чтение WAV не должны блокировать UI; состояния
  `Database`, `AudioImporter`, `Option<Diarizer>` достаются внутри замыкания
  через `app.state`;
- `merge_speakers`/`unmatch_speaker` — синхронные команды;
- команды только достают state и вызывают сервис; SQL, эмбеддинги и пути не
  покидают Rust.

`src-tauri/src/commands/error.rs`:

- новые `UiErrorCode`: `MeetingBusy`, `SpeakerNotMergeable`,
  `SpeakerTurnsOverlap`, `InvalidSplitRanges`, `SpeakerNotLinked`,
  `SpeakerChanged`, `ModelMismatch`, `SplitAudioUnavailable`, `SplitFailed`;
  существующий `DiarizerNotConfigured` переиспользуется;
- маппинг:
  - `MeetingBusy` → `meeting_busy`;
  - `ClusterNotMergeable` → `speaker_not_mergeable`;
  - `TurnsOverlap` → `speaker_turns_overlap`;
  - `InvalidSplitRanges` → `invalid_split_ranges`;
  - `SpeakerNotLinked` → `speaker_not_linked`;
  - `SpeakerChanged` → `speaker_changed`;
  - `ModelMismatch` → `model_mismatch`;
  - `ClusterNotFound` → `speaker_not_found` (уже есть);
  - `Db` → `database_error`;
  - остальные — `internal_error`.

### 5. Frontend

`src/features/meetings/types.ts`:

- `TurnView`, `TimeRangeInput`, `ClusterEditResult`;
- `SpeakerView.turns: TurnView[]`;
- новые коды ошибок в `uiErrorCodes`.

`src/features/meetings/api.ts`:

```ts
mergeSpeakers(meetingId, localLabels): Promise<ClusterEditResult>
splitSpeaker(meetingId, localLabel, ranges): Promise<ClusterEditResult>
unmatchSpeaker(meetingId, localLabel): Promise<MeetingDetail>
```

`src/features/meetings/useMeetingsStore.ts`:

- методы `mergeSpeakers`, `splitSpeaker`, `unmatchSpeaker`;
- на время операции `speakerBusy` выставляется в метку (для merge — первая
  выбранная), `error` сбрасывается; при успехе `detail` заменяется
  результатом; при ошибке — `errorCodeFrom`;
- `blocked` в карточке встречи должен учитывать не только `job.active`, но и
  `speakerBusy !== null`, чтобы во время merge/split/unmatch нельзя было
  нажать другие действия;
- после успеха вызывается `refreshSelected` не нужно: команда уже вернула
  свежий `detail`.

`src/features/people/usePeopleStore.ts`:

- добавить `refreshIfLoaded()`: если справочник уже загружен, перечитать
  список и выбранного человека; вызывается из карточки встречи после
  merge/split/unmatch, потому что появления человека в встрече могли
  измениться. Циклического импорта нет: `people` уже импортирует `meetings`,
  обратного импорта не добавлять.

Новые компоненты в `src/features/meetings/`:

```text
SpeakerSelection.tsx     чекбоксы выбора кластеров и панель «Объединить»
MergeSpeakersDialog.tsx  подтверждение слияния выбранных кластеров
SplitSpeakerDialog.tsx   turn'ы, точки разделения и предпросмотр диапазонов
UnmatchSpeakerDialog.tsx подтверждение отмены матча
```

Поведение:

- **Выбор для merge.** У каждого видимого кластера (`status != superseded`)
  есть checkbox; выбрано 2–16 — кнопка «Объединить выбранные» активна; при
  < 2 — disabled с подсказкой; при > 16 — disabled с объяснением лимита.
  Выбор хранится локально в `SpeakerReview`, очищается при смене встречи и
  после успешной операции. `SPK_UNKNOWN` выбирать можно.
- **Диалог merge.** Показывает выбранные имена/метки и предупреждает: turn'ы
  объединятся, старые кластеры станут `superseded`, транскрипт
  переподпишется, новый кластер будет сопоставлен заново. Подтверждение
  вызывает `merge_speakers`; ошибки `speaker_turns_overlap`,
  `speaker_not_mergeable`, `meeting_busy` показываются локализованно.
- **Split.** Кнопка «Разделить» показывается для активного кластера с ≥ 2
  turn'ами. Если аудио недоступно — disabled и подсказка «аудио удалено»;
  если `runtime.diarizerConfigured === false` — disabled и подсказка «нужна
  модель диаризации». Иначе открывается диалог: список turn'ов с таймкодами,
  чекбоксы «начать новый кластер» между соседними turn'ами; предпросмотр
  диапазонов и их длительности; кнопка подтверждения disabled, если нет
  точек разделения или хотя бы один диапазон короче 1 с. Вызывается
  `split_speaker` с вычисленными `ranges`.
- **Unmatch.** Кнопка «Отменить матч» показывается для `auto`, `confirmed`
  и `new`. Диалог объясняет: человек и профиль останутся, кластер станет
  `rejected`, транскрипт не изменится; после можно снова выбрать человека
  или создать нового. Подтверждение вызывает `unmatch_speaker`.
- **Результат.** После merge/split/unmatch карточка обновляется из ответа;
  выбранный кластер/selection сбрасывается; показывается `role="status"`
  сообщение (`mergeSuccess`/`splitSuccess`/`unmatchSuccess`); вызывается
  `usePeopleStore.getState().refreshIfLoaded()`.
- **Доступность.** Все действия — настоящие `<button>`, у чекбоксов есть
  подписи, диалоги закрываются по Cancel/Escape, фокус видим, строки только
  из i18n.

`SpeakerRow.tsx`:

- добавить checkbox выбора (только для активных), `onSelect`;
- кнопку «Разделить» с обработчиком `onSplit`;
- кнопку «Отменить матч» для `auto`/`confirmed`/`new`;
- все кнопки disabled при `blocked`/`busy`.

### 6. i18n

Добавить одинаковый набор ключей в `src/i18n/locales/ru.json` и `en.json`:

- `speakerReview.selectSpeaker`, `speakerReview.selectedCount`,
  `speakerReview.mergeSelected`, `speakerReview.mergeNeedsTwo`,
  `speakerReview.mergeLimit`, `speakerReview.mergeTitle`,
  `speakerReview.mergeHint`, `speakerReview.mergeConfirm`,
  `speakerReview.mergeSuccess`;
- `speakerReview.split`, `speakerReview.splitTitle`,
  `speakerReview.splitHint`, `speakerReview.splitAfterTurn`,
  `speakerReview.splitPreview`, `speakerReview.splitConfirm`,
  `speakerReview.splitSuccess`, `speakerReview.splitAudioUnavailable`,
  `speakerReview.splitModelUnavailable`,
  `speakerReview.splitRangeTooShort`, `speakerReview.splitNoTurns`;
- `speakerReview.unmatch`, `speakerReview.unmatchTitle`,
  `speakerReview.unmatchHint`, `speakerReview.unmatchConfirm`,
  `speakerReview.unmatchSuccess`;
- `errors.*`: `meeting_busy`, `speaker_not_mergeable`,
  `speaker_turns_overlap`, `invalid_split_ranges`, `speaker_not_linked`,
  `speaker_changed`, `model_mismatch`, `split_audio_unavailable`,
  `split_failed`.

`npm run i18n:check` должен проходить; хардкода строк в компонентах нет.

### 7. Тесты

Rust (`db/`, `align/`, `identity/clusters.rs`, `diarize/`,
`commands/tests.rs`, `queue/tests.rs`):

- `next_local_label`: пустая встреча → `SPK_00`; `SPK_00`/`SPK_01` →
  `SPK_02`; `SPK_UNKNOWN` игнорируется; `superseded`-метки не
  переиспользуются; несколько меток подряд уникальны;
- merge двух кластеров: turn'ы объединены и отсортированы, `speech_ms` —
  сумма, `samples` — сумма, `quality` — минимум, эмбеддинг — взвешенное
  среднее и L2, `dim`/`model`/`model_version` сохранены;
- merge помечает источники `superseded` с правильным `superseded_by` и
  очищает ссылки; новые `segments` имеют новый `local_label`, старых меток в
  `segments` нет;
- merge пишет `merge_clusters` ровно с `source_ids/target_id/speech_ms/quality`;
  auto-матч дополнительно пишет `match`;
- merge отклоняет < 2, > 16, дубликаты, `superseded`, разные модели/версии/
  размерности, пересекающиеся turn'ы, нулевой центроид;
- merge блокируется активным job (`meeting_busy`);
- split двух диапазонов: границы, turn'ы и `speech_ms` корректны, источник
  `superseded` с двумя ID, новые кластеры созданы в порядке диапазонов;
- split с репликами, содержащими слова: слова по обе стороны границы
  попадают в разные новые кластеры, текст не теряется;
- split с fallback-репликами без слов: реплика целиком попадает в диапазон с
  максимальным перекрытием; это поведение явно проверено;
- split пишет `split_cluster` ровно с `source_id/new_ids/ranges`;
- split отклоняет 1 диапазон, > 16, разрыв, диапазон не на границе turn'а,
  диапазон без turn'ов, диапазон < 1000 мс, неполное покрытие, неверный
  эмбеддинг (dim/норма/quality/samples), изменившийся кластер
  (`speaker_changed`);
- split блокируется активным job;
- unmatch для `auto`/`confirmed`/`new` ставит `rejected`, очищает ссылки и
  скоринги, не трогает `people`/`voice_profiles`/`segments`, пишет `unmatch`
  с предыдущими значениями;
- повторный unmatch и unmatch `needs_review`/`unknown`/`superseded` —
  `SpeakerNotLinked`;
- `apply_auto/review/unknown` после рефакторинга дают те же payload'ы, что и
  регистрация;
- `queue::pipeline::registered_turns` не возвращает `superseded`-кластеры;
  ретрай после merge/split не создаёт реплики со старыми метками;
- DTO: `SpeakerView.turns` сериализуется в `camelCase`; `ClusterEditResult`
  содержит `detail` и `localLabels`; эмбеддинги, `audio_path`, SQL и пути не
  сериализуются;
- `UiError` сериализуется только с `code`; новые коды покрыты маппингом;
- операции не меняют `meetings.status`, `jobs` и `voice_profiles` (кроме
  `match`, который связывает существующий профиль);
- сервис split без диаризатора — `diarizer_not_configured`; без аудио —
  `split_audio_unavailable`; ONNX/модели для этих тестов не нужны.

Frontend (Vitest + Testing Library, mock `invoke`):

- выбор двух кластеров включает кнопку merge, выбор одного — выключает;
- диалог merge показывает выбранные метки, подтверждает вызов
  `merge_speakers`, обновляет карточку и очищает выбор;
- диалог split показывает turn'ы, позволяет выбрать точку разделения,
  вычисляет диапазоны, вызывает `split_speaker`; без аудио/диаризатора кнопка
  disabled с подсказкой; диапазон < 1 с блокирует подтверждение;
- unmatch вызывает `unmatch_speaker`, показывает `rejected` и сообщение;
- ошибки `speaker_turns_overlap`, `invalid_split_ranges`, `meeting_busy`
  показываются локализованно;
- `refreshIfLoaded` вызывается после успешных merge/split/unmatch;
- `SpeakerView.turns` обновлён в фикстурах; `App.test.tsx` и
  `MeetingsScreen.test.tsx` проходят;
- новые ключи есть в RU/EN.

### 8. Документы

- `docs/adr/0009-cluster-edits-in-rust.md` — почему merge/split/unmatch живут
  в Rust `identity/clusters.rs`; split через повторный эмбеддинг диапазонов;
  почему новые люди не создаются автоматически; правила транскрипта,
  меток/ID, `meeting_busy` и `speaker_changed`; ограничение fallback-реплик;
- `PROJECT.md` §4 (`identity/clusters`, `Diarizer::embed_ranges`, команды),
  §5 (DTO `turns`/`ClusterEditResult`, отсутствие утечек), §6 (merge/split/
  unmatch и переразметка `segments`), §7 (приватность), §9 (статус, следующая
  задача), §14 (журнал решений);
- `docs/speaker-identity.md` §7.1/§7.2/§7.3 — отметить реализацию, уточнить
  отсутствие авто-создания людей при merge/split и ограничение fallback;
- `docs/core-identity.md` — примечание, что `mergeClusters`/`splitCluster`/
  `unmatch` реализованы в Rust `identity/clusters.rs`; `mergePeople` уже
  сделан в `identity/people.rs`;
- README EN/RU — что уже работает: слияние/разделение спикеров и отмена
  матча;
- `CHANGELOG.md` — запись в `Unreleased`;
- `AGENTS.md` — TASK-018 DONE, следующая TASK-019, ссылка на это задание;
- этот файл — статус, результат, проверки, handoff.

## Вне объёма

- Экспорт `transcript.json` и Markdown — TASK-019.
- Онбординг, настройки порогов, выбор моделей, изменение
  `audio_retention_days`, миграция `stale`-профилей, архивация/восстановление
  отдельных профилей — TASK-020.
- Автоматическое создание новых людей и профилей в ходе merge/split.
- Хранение сегментных эмбеддингов; split без аудио; повторный импорт аудио.
- Ручное редактирование текста транскрипта, запись с микрофона, LLM,
  саммари, решения и задачи.
- Отмена merge/split (undo), восстановление `superseded`-кластеров, показ
  `superseded` в UI.
- Слияние людей, алиасы, заметки и цвета — уже TASK-017.
- Multi-speaker/overlapping speech, поиск по встречам, новые Tauri-события и
  event bus: обновление остаётся по ответу команды и polling'у TASK-015.
- Реальные аудио, имена, PII, ключи, эмбеддинги, базы и абсолютные пути в git.

## Definition of Done

- [x] Два и более кластера одной встречи сливаются в новый кластер; turn'ы,
      `speech_ms`, `samples`, эмбеддинг и quality пересчитаны по правилам;
      источники `superseded`; транскрипт переподписан; история
      `merge_clusters` записана.
- [x] Кластер делится на 2–16 диапазонов по границам turn'ов; эмбеддинги и
      quality пересчитаны из аудио; источник `superseded`; реплики
      распределены по новым кластерам; история `split_cluster` записана.
- [x] После merge/split новые кластеры заново сопоставлены с реестром:
      `auto` пишет `match`, `needs_review` показывает кандидатов, `unknown`
      остаётся без ссылок; новые люди и профили автоматически не создаются.
- [x] Unmatch переводит `auto`/`confirmed`/`new` в `rejected`, очищает ссылки
      и скоринги, не удаляет человека/профиль и пишет `unmatch` с предыдущими
      значениями; повторный unmatch отклоняется.
- [x] Merge/split/unmatch запрещены при активном job и не оставляют
      частично применённых изменений; split проверяет, что кластер не
      изменился между подготовкой и записью.
- [x] Split недоступен без аудио/диаризатора/совместимой модели; UI
      объясняет причину; fallback-реплики без слов не теряют текст.
- [x] `SpeakerView.turns` и `ClusterEditResult` не содержат эмбеддингов,
      `audio_path`, SQL, URL ASR и ключей; `UiError` содержит только код.
- [x] RU/EN покрывают все новые строки; `npm run i18n:check` проходит.
- [x] Rust- и frontend-тесты покрывают merge/split/unmatch, переразметку
      реплик, метки/ID, ошибки, DTO и UI; ASR/ONNX и реальные записи не нужны
      (кроме опциональных env-gated тестов).
- [x] `queue::pipeline::registered_turns` игнорирует `superseded`; ретрай
      после merge/split не возвращает старые метки.
- [x] `npm run ci`, `cargo fmt --check`, `cargo clippy -D warnings`,
      `cargo check`, `cargo test`, `npm run tauri build -- --no-bundle`
      проходят.
- [x] `PROJECT.md`, `docs/speaker-identity.md`, `docs/core-identity.md`,
      ADR 0009, README EN/RU, CHANGELOG, `AGENTS.md` и результат задачи
      обновлены.
- [x] В git нет реальных аудио, транскриптов, имён, PII, эмбеддингов, баз,
      ключей и абсолютных путей.
- [x] Сделан осмысленный коммит; CI зелёный.

## Проверка

```bash
npm ci
npm run ci
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path src-tauri/Cargo.toml --all-targets
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
npm run tauri build -- --no-bundle
git status --short
git diff --check
git grep --cached -nE '(ghp_|github_pat_|sk-|AKIA|BEGIN .*PRIVATE KEY)'
git ls-files | grep -E '\.(wav|mp3|m4a|flac|ogg|mp4|mov|webm|onnx|sqlite|sqlite3|db|pem|key|p12|pfx|jks)$'
```

Дополнительно, на синтетической встрече с доступным аудио и настроенным
диаризатором:

- открыть карточку, выбрать два кластера, слить их; убедиться, что новый
  кластер появился, старые исчезли, транскрипт показывает новую метку, в
  истории есть `merge_clusters`;
- открыть разделение кластера с несколькими turn'ами, выбрать одну или
  несколько точек, подтвердить; проверить два/несколько новых кластеров,
  распределение реплик и `split_cluster` в истории;
- отменить матч у `auto`/`confirmed`/`new`; убедиться, что кластер стал
  `rejected`, человек и профиль остались, транскрипт не изменился, история
  содержит `unmatch`;
- проверить, что после merge/split новые кластеры получили `auto`,
  кандидатов или `unknown`, но новые люди не появились сами;
- удалить аудио retention'ом (или временно очистить `audio_path`) и
  убедиться, что split disabled с сообщением, а merge и unmatch работают;
- проверить, что в ответах команд нет `embedding`, `audio_path`, URL ASR,
  ключей и абсолютных путей;
- проверить, что во время активной обработки кнопки merge/split/unmatch
  недоступны и сервер возвращает `meeting_busy`.

## Риски

| Риск | Митигация |
|---|---|
| Split требует аудио и ONNX, может быть медленным | `prepare_split` без инференса; `spawn_blocking`; `speakerBusy`; split disabled без аудио/диаризатора; ONNX-сессия уже сериализована мьютексом |
| Новый эмбеддинг диапазона отличается от исходного | quality/samples считаются честно по окнам; матчинг заново; пользователь видит кандидатов и может подтвердить/отменить |
| Fallback-реплики без слов нельзя разрезать по тексту | реплика целиком уходит в диапазон с максимальным перекрытием; ограничение документируется; при наличии слов текст делится точно |
| Пересекающиеся turn'ы при merge | сервер отклоняет `speaker_turns_overlap`, UI показывает ошибку; не склеиваем молча |
| Воркер и ручная операция одновременно пишут кластеры | `meeting_busy` в начале и в транзакции; `speaker_changed` при split; сегменты и кластеры пишутся одной транзакцией |
| Коллизия `local_label` | максимальный числовой суффикс + 1 внутри транзакции; `SPK_UNKNOWN` не переиспользуется; `UNIQUE` в БД как последняя защита |
| Старые метки возвращаются при ретрае очереди | `registered_turns` фильтрует `superseded`; регрессионный тест |
| Новый кластер автоматически стал «новым человеком» | после merge/split `New` намеренно не создаёт `spk_`/`vp_`; только `needs_review` |
| Merge случайно связывает кластер не с тем человеком | повторный матчинг по порогам, `auto` только при score/margin; unmatch доступен сразу |
| Unmatch удаляет профиль или человека | доменная операция трогает только кластер; тесты на неизменность `people`/`voice_profiles` |
| Долгий split держит SQLite | инференс вне транзакции; внутри транзакции только короткие чтения/записи |
| Устаревший UI после изменения меток | ответ команды заменяет `detail`; selection очищается; `refreshIfLoaded` обновляет справочник |
| PII/векторы в истории или ошибках | payload только ID, числа, ranges и reason; `Debug` redacted; тесты на отсутствие чувствительных полей |

## Этапы выполнения

1. `diarize`: `RangeEmbedding`, `Diarizer::embed_ranges`, нарезка окон,
   тесты без ONNX.
2. `db`: `supersede_in`, `relabel_in`, `delete_by_label_in`, `insert_in`;
   `align::reassign_segments`; тесты.
3. `identity/clusters.rs`: merge, `prepare_split`/`apply_split`, unmatch,
   метки/ID, ошибки; вынести `apply_*` в `identity/apply.rs`; тесты.
4. DTO `TurnView`/`TimeRangeInput`/`ClusterEditResult`, `SpeakerView.turns`,
   сервисы, команды, `UiError`; Rust-тесты команд и маппинга.
5. Frontend: API/store, checkbox-выбор, диалоги merge/split/unmatch,
   сообщения, `refreshIfLoaded`, i18n; frontend-тесты.
6. `registered_turns` без `superseded`, регрессионный тест; ADR 0009,
   PROJECT/identity-документы/README/CHANGELOG/AGENTS; ручные проверки.
7. Полный CI, проверка git на секреты/данные, результат и коммит.

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md §3–§7/§9/§14, docs/speaker-identity.md
§1/§2/§5/§6/§7.1/§7.2/§7.3/§14, docs/core-identity.md §2/§4/§5/§6/§9,
docs/adr/0002-identity-in-rust.md, docs/adr/0006-ui-commands-and-worker.md,
docs/adr/0007-speaker-review-in-rust.md, docs/adr/0008-people-directory-in-rust.md,
tasks/TASK-010-diarization.md, tasks/TASK-011-embeddings-registry-matching.md,
tasks/TASK-012-word-alignment.md, tasks/TASK-015-meetings-list-worker.md,
tasks/TASK-016-speaker-review.md и tasks/TASK-017-people.md.
Выполни TASK-018: слияние/разделение кластеров и отмена матча. Добавь
Diarizer::embed_ranges, Rust-модуль identity/clusters (merge, prepare_split/
apply_split, unmatch), репозиторные методы supersede/relabel/insert,
align::reassign_segments, безопасные DTO и команды merge_speakers/
split_speaker/unmatch_speaker, выбор кластеров и диалоги merge/split/unmatch в
карточке встречи, RU/EN, тесты, ADR 0009 и документы. После merge/split
пересчитывай эмбеддинги диапазонов из аудио, переподписывай segments и
заново матчь кластеры, но не создавай людей и профили автоматически. Не
добавляй экспорт, настройки моделей, merge людей, хранение сегментных
эмбеддингов, реальные данные, PII, секреты, облачные зависимости и
абсолютные пути. Не отдавай во frontend audio_path, эмбеддинги, SQL и ключи.
Не расширяй asset protocol. Работай этапами из файла задачи, после каждого
этапа обновляй «Состояние (handoff)» и коммить. Прогони npm run ci,
cargo fmt/clippy/check/test и сборку Tauri.
```

## Состояние (handoff) — DONE

Реализовано в TASK-018 (ADR 0009):

- `diarize`: `RangeEmbedding`, `Diarizer::embed_ranges`, `turn_windows` с
  балансировкой окон и тестами без ONNX.
- `db`: `MeetingSpeakersRepo::supersede_in`, `SegmentsRepo::relabel_in`,
  `delete_by_label_in`, `insert_in`.
- `align::reassign_segments`: точное деление по словам и fallback целой
  репликой по максимальному перекрытию.
- `identity/clusters.rs`: `merge_clusters`, `prepare_split`, `apply_split`,
  `unmatch_cluster`, детерминированные `SPK_{n:02}`/`ms_` ID, проверка
  активного job (`meeting_busy`) и `speaker_changed`.
- `identity/apply.rs`: общие `apply_auto`/`apply_review`/`apply_unknown` для
  регистрации и ручных правок; `New` после merge/split становится
  `needs_review` и не создаёт людей/профили.
- Команды: `merge_speakers`, `split_speaker` (async + `spawn_blocking`),
  `unmatch_speaker`; DTO `SpeakerView.turns`, `TimeRangeInput`,
  `ClusterEditResult`.
- Frontend: выбор кластеров, диалоги merge/split/unmatch, локализованные
  сообщения, `refreshIfLoaded` справочника, `speakerBusy`/`blocked`.
- Очередь: `registered_turns` игнорирует `superseded`; регрессионный тест.
- Документы: ADR 0009, PROJECT, `speaker-identity`, `core-identity`, README
  EN/RU, CHANGELOG, AGENTS.

Проверки:

- `npm run ci` — lint, typecheck, 41 frontend test, i18n, build.
- `cargo fmt --check`, `cargo clippy -D warnings`, `cargo check`,
  `cargo test --all-targets` — 272 Rust tests passed, 1 ONNX-тест ignored.
- Синтетические данные, in-memory SQLite; реальные аудио/модели не нужны.

Следующая задача — TASK-019 (экспорт JSON + Markdown).
