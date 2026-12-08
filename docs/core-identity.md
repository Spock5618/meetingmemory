# Контракт `core/identity` — v1

- **Статус:** v1 (TASK-002).
- **Область:** чистые функции сопоставления и изменения связей спикеров.
- **Связанные документы:** `docs/speaker-identity.md`,
  `docs/schemas/registry.schema.json`, `docs/schemas/transcript.schema.json`.

Слой `core/identity` не импортирует Tauri, не открывает SQLite, не ходит в сеть
и не читает часы/random. Время приходит в `ctx.at`, ID — в `allocation`, а
патчи применяет репозиторий в одной транзакции. Это позволяет тестировать
идентичность на фикстурах из `spike/` без приложения.

Типы ниже — документация, а не продуктовый код. Они повторяют структуры
`registry.schema.json`; при генерации zod-схем имена полей не меняются.

> **Реализация v1 (TASK-011):** `matchCluster` реализован на Rust в
> `src-tauri/src/identity/matching.rs`, регистрация — в
> `src-tauri/src/identity/registry.rs`. Документ остаётся
> языко-независимым контрактом; Rust-эквиваленты:
> `MatchDecision`/`MatchReason`/`MatchResult`/`Candidate` (имена причин —
> `ClusterTooShort` … `ClusterModelMismatch`), а `register_diarization`
> применяет решение в одной транзакции. Причина отклонения от чистого TS —
> `docs/adr/0002-identity-in-rust.md`. `mergeClusters`/`splitCluster`/
> `unmatch` реализованы в Rust `identity/clusters.rs` (TASK-018, ADR 0009), а
> `mergePeople` — в `identity/people.rs` (TASK-017, ADR 0008);
> `src/core/identity` остаётся языко-независимым контрактом-заглушкой.

---

## 1. Типы

```ts
type PersonId = `spk_${string}`;          // ^spk_[0-9]{4,}$
type ProfileId = `vp_${string}`;          // ^vp_[0-9]{4,}$
type MeetingSpeakerId = `ms_${string}`;   // ^ms_[0-9]{4,}$
type MeetingId = string;

type ClusterStatus =
  | "auto" | "confirmed" | "new"
  | "needs_review" | "unknown" | "rejected"
  | "superseded";

type ProfileStatus = "active" | "stale" | "rejected";
type LinkSource = "auto" | "user";

interface TimeRange {
  start_ms: number;
  end_ms: number;
}

interface EmbeddingModel {
  model: string;
  version: string;
  dim: number;
}

interface Candidate {
  person_id: PersonId;
  profile_id: ProfileId;
  score: number;
}

interface IdentitySettings {
  score_auto: number;              // 0.80
  margin_auto: number;             // 0.10
  score_review: number;            // 0.70
  min_speech_auto_ms: number;      // 120000
  min_speech_profile_ms: number;   // 30000
  min_speech_match_ms: number;     // 10000
  quality_profile_min: number;     // 0.55
  quality_auto_min: number;        // 0.60
  max_profiles_per_person: number; // 8
  top_candidates: number;          // 3
}

interface Person {
  id: PersonId;
  display_name: string | null;
  aliases: string[];
  notes: string | null;
  color: string | null;
  created_at: string;
  merged_into: PersonId | null;
  deleted_at: string | null;
}

interface VoiceProfile {
  id: ProfileId;
  person_id: PersonId;
  embedding: number[];
  dim: number;
  model: string;
  model_version: string;
  source_meeting_id: MeetingId | null;
  speech_ms: number;
  samples: number;
  quality: number;
  status: ProfileStatus;
  created_at: string;
  rejected_at: string | null;
}

interface Cluster {
  id: MeetingSpeakerId;
  meeting_id: MeetingId;
  local_label: string;
  turns: TimeRange[];
  speech_ms: number;
  embedding: number[];
  dim: number;
  model: string;
  model_version: string;
  quality: number;
  profile_id: ProfileId | null;
  person_id: PersonId | null;
  confidence: number | null;
  runner_up: number | null;
  margin: number | null;
  candidates: Candidate[];
  status: ClusterStatus;
  link_source: LinkSource | null;
  superseded_by: MeetingSpeakerId[];
  created_at: string;
  updated_at: string | null;
}

interface ClusterSample {
  meeting_speaker_id: MeetingSpeakerId;
  start_ms: number;
  end_ms: number;
  embedding: number[];
}

interface IdentityContext {
  at: string; // ISO 8601, UTC
  actor: "auto" | "user" | "migration" | "system";
}

interface Allocation {
  meeting_speaker_id: MeetingSpeakerId;
  local_label: string;
}

interface ClusterLink {
  meeting_speaker_id: MeetingSpeakerId;
  status: ClusterStatus;
  person_id: PersonId | null;
  profile_id: ProfileId | null;
  confidence: number | null;
  runner_up: number | null;
  margin: number | null;
  candidates: Candidate[];
}

type HistoryAction =
  | "match" | "unmatch" | "merge_clusters" | "split_cluster"
  | "new_person" | "rename" | "merge_people"
  | "profile_create" | "profile_reject" | "profile_stale"
  | "model_migration" | "person_delete";

interface HistoryEventDraft {
  at: string;
  action: HistoryAction;
  actor: IdentityContext["actor"];
  meeting_speaker_id: MeetingSpeakerId | null;
  person_id: PersonId | null;
  payload: Record<string, unknown>;
}

interface SupersededPatch {
  meeting_speaker_id: MeetingSpeakerId;
  status: "superseded";
  person_id: null;
  profile_id: null;
  link_source: null;
  superseded_by: MeetingSpeakerId[];
  updated_at: string;
}
```

---

## 2. Общие правила

### 2.1 Валидация

Все функции вызывают `assertValid*` и при нарушении инварианта бросают
`IdentityError` (см. §9). Ошибка означает «данные/вызов неверны», а не
«человек не найден». Ожидаемые доменные состояния (`new`, `unknown`,
`needs_review`) — это результат, а не ошибка.

Проверяется:

- `embedding` — конечные числа, длина равна `dim`, L2-норма > 0;
- `speech_ms`, `turns`, `quality`, score/margin — в допустимых диапазонах;
- `turns` не пусты, `end_ms > start_ms`, отсортированы;
- `model`, `model_version` не пусты;
- ID соответствуют шаблонам;
- `settings` удовлетворяют ограничениям §4 спецификации;
- `ctx.at` — валидный ISO 8601.

Функции не мутируют входные массивы и объекты. Возвращаемые патчи — новые
объекты.

### 2.2 Детерминизм

- Никаких `Date.now()`, `Math.random()`, `crypto.randomUUID()`, обращений к
  файлам/БД/сети.
- Сортировка кандидатов: `score` убывание, затем `person_id` возрастание,
  затем `profile_id` возрастание.
- Сортировка профилей при лимите: `quality × speech_ms` убывание, затем `id`
  возрастание.
- Числа не округляются до сохранения; репозиторий может округлить до 6 знаков.
- Одинаковый вход + `ctx` → одинаковый выход.

### 2.3 Транзакционность

`matchCluster` — только чтение. Остальные функции возвращают патчи, но сами
ничего не пишут. Репозиторий:

1. атомарно выделяет ID из `counters`;
2. вставляет новые строки;
3. обновляет `superseded`/`person_id`/`profile_id`;
4. дописывает историю в порядке, указанном в результате;
5. коммитит.

Если репозиторий падает на любом шаге, откатывается всё. Частично применённых
merge/split быть не может.

---

## 3. `matchCluster`

```ts
type MatchDecision = "auto" | "needs_review" | "new" | "unknown";

type MatchReason =
  | "CLUSTER_TOO_SHORT"
  | "CLUSTER_SHORT_FOR_AUTO"
  | "LOW_QUALITY"
  | "LOW_QUALITY_FOR_AUTO"
  | "NO_CANDIDATE"
  | "BELOW_AUTO_THRESHOLD"
  | "LOW_MARGIN"
  | "PROFILE_SHORT_FOR_AUTO"
  | "PROFILE_LOW_QUALITY"
  | "EMPTY_REGISTRY"
  | "STALE_PROFILES_EXIST"
  | "CLUSTER_MODEL_MISMATCH";

interface MatchResult {
  decision: MatchDecision;
  person_id: PersonId | null;   // только для auto
  profile_id: ProfileId | null; // только для auto
  score: number | null;
  runner_up: number | null;
  margin: number | null;
  candidates: Candidate[];
  reasons: MatchReason[];
  auto_profile_allowed: boolean; // для decision = new
}

function matchCluster(
  cluster: Cluster,
  profiles: readonly VoiceProfile[], // все профили, включая stale/rejected
  settings: IdentitySettings,
  active_model: EmbeddingModel
): MatchResult;
```

TASK-002 shorthand: `matchCluster(cluster, profiles, settings)`. В v1 добавлен
`active_model` (из `registry.active_model`), иначе нельзя отличить встречу,
посчитанную старой моделью, от пустого реестра.

### 3.1 Алгоритм

1. Валидировать кластер, профили, настройки и `active_model`.
2. `active = profiles.filter(p => p.status === "active")`.
3. `compatible = active.filter(p =>
   p.model === cluster.model &&
   p.model_version === cluster.model_version &&
   p.dim === cluster.dim)`.
4. Если `cluster.speech_ms < settings.min_speech_match_ms`:
   вернуть `unknown`, `candidates = []`, `reasons = ["CLUSTER_TOO_SHORT"]`.
5. Если `cluster.model/model_version/dim ≠ active_model`:
   - при речи `< min_speech_profile_ms` → `unknown`;
   - иначе → `needs_review`;
   - `reasons = ["CLUSTER_MODEL_MISMATCH"]`, кандидаты пусты.
6. Для каждого совместимого профиля посчитать `cos(cluster.embedding,
   profile.embedding)`.
7. Для каждого человека взять максимум по его профилям (лучший профиль).
   Отсортировать людей по §2.2. `score` — лучший; `runner_up` — лучший из
   другого человека или `null`; `margin = score - runner_up` или `null`.
   `candidates` — первые `settings.top_candidates` людей с
   `person_score >= settings.score_review` (ниже порога — «кандидата нет»).
8. Применить решение §3.2.

`score`, `runner_up`, `margin` равны `null`, если совместимых профилей нет.
`candidates` пуст, если речи `< 10 с`.

### 3.2 Решение

Порядок проверок важен:

```
if speech_ms < min_speech_match_ms:
    unknown / CLUSTER_TOO_SHORT

if cluster.model != active_model.model
   || cluster.model_version != active_model.version
   || cluster.dim != active_model.dim:
    if speech_ms < min_speech_profile_ms:
        unknown / CLUSTER_MODEL_MISMATCH
    else:
        needs_review / CLUSTER_MODEL_MISMATCH

if quality < quality_profile_min:
    if speech_ms < min_speech_profile_ms: unknown / LOW_QUALITY
    else: needs_review / LOW_QUALITY

if speech_ms < min_speech_profile_ms:          # 10–30 с
    if score !== null && score >= score_review:
        needs_review / CLUSTER_SHORT_FOR_AUTO
    else:
        unknown / CLUSTER_SHORT_FOR_AUTO

if speech_ms < min_speech_auto_ms:             # 30–120 с
    if score !== null && score >= score_review:
        needs_review / CLUSTER_SHORT_FOR_AUTO
    else if profiles.some(p => p.status === "stale"):
        needs_review / STALE_PROFILES_EXIST
    else if active.length > 0 && compatible.length === 0:
        needs_review / CLUSTER_MODEL_MISMATCH
    else:
        new / CLUSTER_SHORT_FOR_AUTO       # новый spk_XXXX без профиля
        auto_profile_allowed = false

# speech_ms >= min_speech_auto_ms
if quality < quality_auto_min:
    if score !== null && score >= score_review:
        needs_review / LOW_QUALITY_FOR_AUTO
    else if profiles.some(p => p.status === "stale"):
        needs_review / STALE_PROFILES_EXIST
    else if active.length > 0 && compatible.length === 0:
        needs_review / CLUSTER_MODEL_MISMATCH
    else:
        new / LOW_QUALITY_FOR_AUTO         # новый spk_XXXX без профиля
        auto_profile_allowed = false

if active.length > 0 && compatible.length === 0:
    needs_review / CLUSTER_MODEL_MISMATCH

if compatible.length === 0:
    if profiles.some(p => p.status === "stale"):
        needs_review / STALE_PROFILES_EXIST
    new / EMPTY_REGISTRY
    auto_profile_allowed = true

if score >= score_auto:
    if margin !== null && margin < margin_auto:
        needs_review / LOW_MARGIN
    if best_profile.speech_ms < min_speech_auto_ms:
        needs_review / PROFILE_SHORT_FOR_AUTO
    if best_profile.quality < quality_auto_min:
        needs_review / PROFILE_LOW_QUALITY
    return auto

# Авто-новый человек запрещён, пока в реестре есть stale-профили:
# они могут принадлежать этому же говорящему, но несравнимы.
if profiles.some(p => p.status === "stale"):
    needs_review / STALE_PROFILES_EXIST

if score >= score_review:
    needs_review / BELOW_AUTO_THRESHOLD

new / NO_CANDIDATE
auto_profile_allowed = true
```

Уточнения:

- В ветке `new` `auto_profile_allowed = speech_ms >= min_speech_auto_ms &&
  quality >= quality_auto_min`; в остальных ветках `false`.
- `auto` возвращает `person_id` и `profile_id` лучшего профиля.
- `new` не возвращает `person_id`: ID выделяет репозиторий.
- Если `profiles` пуст, `reasons = ["EMPTY_REGISTRY"]`.
- Если `active` не пуст, но `compatible` пуст, это не «пустой реестр»:
  скорее всего, встреча посчитана другой моделью или реестр не мигрирован.
- `margin === null` (в реестре только один человек) не блокирует `auto`:
  сравнивать не с кем.
- `needs_review` при `score >= score_review` обязан вернуть кандидатов;
  `needs_review` без кандидатов — нормальный случай «пользователь решает,
  новый это человек или существующий».

### 3.3 Инварианты

- `decision === "auto"` ⇔ `person_id !== null && profile_id !== null`.
- `decision !== "auto"` ⇒ `person_id === null && profile_id === null`.
- `candidates` содержит разных людей с `score >= settings.score_review`, не
  больше `settings.top_candidates`, отсортирован по §2.2.
- `score` равен лучшему `candidates[0].score`, если кандидаты есть.
- `margin` либо `null`, либо `score - runner_up` (не меньше 0).
- Функция не пишет историю. Маппинг — §3.4.

### 3.4 Что пишется в историю

| Решение | История | Кто применяет |
|---|---|---|
| `auto` | `match` (actor `auto`, `source: "auto"`, score/runner/margin) | репозиторий |
| `new` | `new_person` (actor `auto`); если `auto_profile_allowed` — ещё `profile_create` (source `auto`) | репозиторий после выделения `spk_`/`vp_` |
| `needs_review` | ничего; обновляется только `status`/`candidates` кластера | репозиторий |
| `unknown` | ничего; обновляется только `status` | репозиторий |

Пользовательское подтверждение кандидата пишет `match` с `source: "user"` и
`actor: "user"`; создание нового вручную — `new_person` + при необходимости
`profile_create` (source `user`).

---

## Примечание к реализации TASK-016

Ручные операции `assign` (подтверждение существующего человека), `new`
(создание нового человека) и `rename` (подпись имени) реализованы в Rust
`identity/manual.rs` вместе с `mark_unknown`; команды моста —
`assign_speaker`, `create_speaker_person`, `rename_speaker_person`,
`mark_speaker_unknown` и `search_people`. Merge/split кластеров и `unmatch`
реализованы в TASK-018 (ADR 0009), merge людей — в TASK-017 (ADR 0008).

## Примечание к реализации TASK-017

`mergePeople`, удаление человека и добавление профиля из связанного кластера
реализованы в Rust `identity/people.rs` (ADR 0008), а не в `src/core/identity`.
Merge и удаление пишут `people`, `voice_profiles`, `meeting_speakers` и
историю одной транзакцией; `src/core/identity` остаётся контрактом-заглушкой.
`mergeClusters`, `splitCluster` и `unmatch` реализованы в Rust
`identity/clusters.rs` (TASK-018, ADR 0009).

## 4. `mergeClusters`

```ts
interface MergeClustersResult {
  cluster: Cluster;
  superseded: SupersededPatch[];
  history: HistoryEventDraft;
}

function mergeClusters(
  clusters: readonly Cluster[],
  allocation: Allocation,
  ctx: IdentityContext,
  samples?: readonly ClusterSample[]
): MergeClustersResult;
```

TASK-002 shorthand: `mergeClusters(clusters) -> Cluster`. В v1 возвращается
`MergeClustersResult`, чтобы чисто получить патчи старых кластеров и событие
истории; `result.cluster` — тот самый новый `Cluster`.

### 4.1 Предусловия

- `clusters.length >= 2` и `<= 16`;
- все кластеры одной встречи (`meeting_id` совпадает);
- все `status !== "superseded"`;
- одинаковые `model`, `model_version`, `dim`;
- turn'ы попарно не пересекаются (проверка по интервалам);
- `allocation.meeting_speaker_id` не встречается среди входов и не занят;
- `allocation.local_label` уникален в встрече (проверяет репозиторий; функция
  проверяет только, что метка не совпадает с входными);
- `ctx.at` валиден.

Если `samples` переданы:

- каждый sample принадлежит одному из входных кластеров;
- у каждого кластера есть хотя бы один sample;
- эмбеддинги той же размерности, конечны, L2-норма > 0.

### 4.2 Алгоритм

1. Проверить предусловия.
2. `turns = sort(union(clusters[].turns))`.
3. `speech_ms = sum(clusters[].speech_ms)`.
4. Эмбеддинг:
   - если `samples` есть: взвешенное по длительности среднее sample-эмбеддингов,
     затем L2;
   - иначе: взвешенное по `speech_ms` среднее центроидов, затем L2.
5. Quality:
   - если `samples` есть: `mean_i cos(sample_i, centroid)`;
   - иначе: `min(clusters[].quality)` как оценка (не переоценивает качество
     выше худшего источника).
6. Собрать новый кластер:
   - `status = "needs_review"`, `link_source = null`;
   - `person_id = null`, `profile_id = null`;
   - `confidence = null`, `runner_up = null`, `margin = null`;
   - `candidates = []`, `superseded_by = []`;
   - `created_at = ctx.at`, `updated_at = ctx.at`.
7. `superseded` — по одному патчу на каждый вход:
   `status = "superseded"`, `person_id = null`, `profile_id = null`,
   `link_source = null`, `superseded_by = [new_id]`, `updated_at = ctx.at`.
8. История: `merge_clusters`, actor из `ctx`, `meeting_speaker_id = new_id`,
   `person_id = null`, payload:
   `{ source_ids, target_id, speech_ms, quality }`.

### 4.3 Инварианты

- Новый кластер покрывает ровно `turns` входов, без дублей.
- `speech_ms` равен сумме, а не пересчитан по turn'ам (turns могут иметь
  паузы/перекрытия; сумма — источник истины).
- Старые кластеры не удаляются.
- После merge обязателен повторный `matchCluster` для нового кластера; функция
  сама не матчит.
- Если `samples` не переданы, профиль из нового кластера создаётся только
  вручную (quality — оценка).

### 4.4 Ошибки

`TOO_FEW_CLUSTERS`, `CROSS_MEETING_MERGE`, `INACTIVE_CLUSTER`,
`MODEL_MISMATCH`, `DIM_MISMATCH`, `OVERLAPPING_TURNS`,
`DUPLICATE_CLUSTER`, `ALLOCATION_CONFLICT`, `INVALID_SAMPLE`,
`SAMPLE_CLUSTER_NOT_FOUND`.

---

## 5. `splitCluster`

```ts
interface SplitClustersResult {
  clusters: Cluster[];
  superseded: SupersededPatch;
  history: HistoryEventDraft;
}

function splitCluster(
  cluster: Cluster,
  ranges: readonly TimeRange[],
  samples: readonly ClusterSample[],
  allocations: readonly Allocation[],
  ctx: IdentityContext
): SplitClustersResult;
```

TASK-002 shorthand: `splitCluster(cluster, ranges) -> Cluster[]`. В v1
дополнительно нужны `samples` (без них нельзя честно пересчитать эмбеддинги) и
`allocations` (чистая функция не генерирует ID).

### 5.1 Предусловия

- `cluster.status !== "superseded"`;
- `ranges.length >= 2` и `ranges.length === allocations.length`;
- диапазоны отсортированы, непрерывны (`ranges[i].end_ms ===
  ranges[i+1].start_ms`), начинаются с первого turn'а и заканчиваются последним;
- каждая граница совпадает с границей turn'а;
- каждый диапазон содержит ≥ 1 turn и ≥ 1000 мс речи;
- для каждого диапазона есть ≥ 1 sample с midpoint внутри диапазона;
- samples принадлежат кластеру, конечны, нужной размерности;
- `allocations[].meeting_speaker_id` уникальны и не заняты;
- `allocations[].local_label` уникальны в встрече.

### 5.2 Алгоритм

1. Проверить предусловия.
2. Для каждого диапазона:
   - `turns` — turn'ы, целиком попавшие в диапазон;
   - `speech_ms = sum(turns[].end_ms - turns[].start_ms)`;
   - `embedding` — взвешенное по длительности sample-эмбеддингов среднее, L2;
   - `quality` — mean-to-centroid по samples диапазона;
   - новый кластер: `status = "needs_review"`, `link_source = null`,
     `person_id/profile_id = null`, `confidence/runner_up/margin = null`,
     `candidates = []`, `superseded_by = []`, `created_at/updated_at = ctx.at`.
3. Старый кластер: `status = "superseded"`, `superseded_by = allocations[].id`,
   `person_id/profile_id = null`, `link_source = null`, `updated_at = ctx.at`.
4. История: `split_cluster`, actor из `ctx`, `meeting_speaker_id =
   cluster.id`, payload `{ source_id, new_ids, ranges }`.

### 5.3 Инварианты и ограничения

- Сумма `speech_ms` новых кластеров равна `cluster.speech_ms` (в пределах
  целочисленного округления; если samples покрывают не все turn'ы, source of
  truth — turn'ы).
- Новые кластеры не пересекаются по turn'ам и покрывают исходный.
- Если аудио удалено и samples недоступны — `NO_SAMPLES`; UI не предлагает
  split. Это следствие решения не хранить сегментные эмбеддинги в v1.
- После split каждый новый кластер матчится отдельно.

### 5.4 Ошибки

`TOO_FEW_RANGES`, `RANGE_NOT_CONTIGUOUS`, `RANGE_MISALIGNED`,
`RANGE_TOO_SHORT`, `NO_SAMPLES`, `RANGE_WITHOUT_SAMPLES`,
`SAMPLE_OUTSIDE_CLUSTER`, `ALLOCATION_CONFLICT`, `INACTIVE_CLUSTER`.

---

## 6. `unmatch`

```ts
interface LinkPatch {
  meeting_speaker_id: MeetingSpeakerId;
  set: {
    person_id: null;
    profile_id: null;
    confidence: null;
    runner_up: null;
    margin: null;
    candidates: [];
    status: "rejected";
    link_source: "user";
    updated_at: string;
  };
  history: HistoryEventDraft;
}

function unmatch(
  link: ClusterLink,
  reason: string,
  ctx: IdentityContext
): LinkPatch;
```

TASK-002 shorthand: `unmatch(link) -> LinkPatch`. `reason` вынесен явно,
потому что он попадает в историю (`"user_rejected"`, `"wrong_person"` и т. п.).

### 6.1 Предусловия

- `link.status` — `auto`, `confirmed` или `new`;
- `link.person_id !== null`;
- `link.status !== "superseded"`.

### 6.2 Результат

- Кластер отвязывается от человека и профиля, статус `rejected`,
  `link_source = "user"`, скоринги и кандидаты очищаются.
- Профиль и человек не удаляются; если матч был ошибочным, профиль можно
  отдельно отправить в `rejected` через `profile_reject`.
- История: `unmatch`, actor из `ctx`, `meeting_speaker_id`, `person_id =
  previous_person_id`, payload `{ previous_person_id, previous_profile_id,
  previous_confidence, reason }`.
- `reason` передаётся вызывающим (например, `"user_rejected"`); функция
  требует непустую строку до 200 символов.

### 6.3 Инварианты

- Ни один профиль и ни один человек не меняются.
- `link.source` становится `"user"`: автоматика больше не перезаписывает
  решение.
- Повторный `unmatch` по `rejected` — ошибка `NOT_LINKED`.

### 6.4 Ошибки

`NOT_LINKED`, `SUPERSEDED_CLUSTER`, `INVALID_REASON`.

---

## 7. `mergePeople`

```ts
interface PeopleMergeState {
  profiles: readonly VoiceProfile[];
  clusters: readonly Cluster[];
  settings: IdentitySettings;
}

interface ProfilePatch {
  id: ProfileId;
  person_id: PersonId;
  status?: "rejected";
  rejected_at?: string;
}

interface ClusterPatch {
  id: MeetingSpeakerId;
  person_id: PersonId;
}

interface PeoplePatch {
  target: {
    id: PersonId;
    display_name: string | null;
    aliases: string[];
  };
  source: {
    id: PersonId;
    display_name: null;
    aliases: [];
    notes: null;
    color: null;
    merged_into: PersonId;
  };
  profiles: ProfilePatch[];
  clusters: ClusterPatch[];
  history: HistoryEventDraft[];
}

function mergePeople(
  source: Person,
  target: Person,
  state: PeopleMergeState,
  ctx: IdentityContext
): PeoplePatch;
```

TASK-002 shorthand: `mergePeople(source, target) -> PeoplePatch`. В v1 нужен
`state`, чтобы чисто пересчитать лимит профилей и переназначить кластеры.

### 7.1 Предусловия

- `source.id !== target.id`;
- оба человека существуют, `deleted_at === null`, `merged_into === null`;
- `source` и `target` не являются одним и тем же объектом;
- все профили/кластеры в `state` ссылаются на source/target или не относятся
  к ним; функция не трогает чужие записи;
- `ctx.at` валиден.

### 7.2 Алгоритм

1. Проверить предусловия.
2. `movedProfiles = state.profiles.filter(p => p.person_id === source.id)`.
   Все они получают `person_id = target.id`; статусы (`active`/`stale`/
   `rejected`) сохраняются.
3. `movedClusters = state.clusters.filter(c => c.person_id === source.id &&
   c.status !== "superseded")`; им ставится `person_id = target.id`.
4. Имя:
   - если `target.display_name === null` и `source.display_name !== null`,
     целевой наследует имя, `adopted_name = source.display_name`;
   - иначе, если имена разные, `source.display_name` добавляется в
     `target.aliases` (без дублей, регистронезависимо), `adopted_name =
     source.display_name`;
   - если `target.aliases` уже содержит 32 элемента, имя не добавляется,
     `adopted_name = null` (лимит схемы); история всё равно фиксирует
     `source_person_id`;
   - алиасы источника переносятся в `target.aliases` после имени, без дублей
     (регистронезависимо) и в пределах 32;
   - иначе `adopted_name = null`.
5. Лимит активных профилей:
   - `active = профили target после переноса, status === "active"`;
   - если `active.length > settings.max_profiles_per_person`, отсортировать
     по `quality × speech_ms` убыванию (при равенстве — `id` возрастание),
     оставить первые N, остальные → `status = "rejected"`,
     `rejected_at = ctx.at`, история `profile_reject` с reason
     `"profile_limit"`.
6. Источник: `display_name = null`, `aliases = []`, `notes = null`,
   `color = null`, `merged_into = target.id`. `created_at` не меняется.
7. История:
   - `merge_people`, actor из `ctx`, `person_id = target.id`, payload
     `{ source_person_id, target_person_id, moved_profile_ids, adopted_name }`;
   - затем `profile_reject` на каждый архивный профиль.

### 7.3 Инварианты

- `source.merged_into` указывает на target; циклов нет.
- Ни один профиль не удаляется; максимум меняет статус на `rejected`.
- Все не-superseded кластеры источника получают `person_id = target`.
- `spk_XXXX` источника не переиспользуется.
- `target` не может быть источником другого слияния.
- Повторный merge того же source → `SOURCE_ALREADY_MERGED`.

### 7.4 Ошибки

`SAME_PERSON`, `SOURCE_ALREADY_MERGED`, `TARGET_ALREADY_MERGED`,
`PERSON_DELETED`, `PERSON_NOT_FOUND`, `INVALID_STATE`, `PROFILE_LIMIT`
(если `max_profiles_per_person` < 1).

---

## 8. Вспомогательные чистые функции

Эти функции не входят в публичный контракт, но на них опираются тесты:

```ts
function l2Normalize(vector: readonly number[]): number[];
function cosine(a: readonly number[], b: readonly number[]): number;
function weightedCentroid(
  items: readonly { embedding: number[]; weight_ms: number }[]
): number[];
function meanToCentroidQuality(
  samples: readonly { embedding: number[]; weight_ms: number }[],
  centroid: readonly number[]
): number;
function assignWordsToTurns(
  words: readonly { text: string; start_ms: number; end_ms: number }[],
  turns: readonly { local_label: string; start_ms: number; end_ms: number }[]
): { word_index: number; local_label: string }[];
```

- `cosine` возвращает `[-1, 1]`; для L2-нормализованных векторов — косинус.
- `weightedCentroid` игнорирует вес `0`, требует хотя бы один положительный.
- `assignWordsToTurns` реализует tie-break §9 спецификации: максимальное
  пересечение, затем ранний turn, затем лексикографически меньший `local_label`.
- Все функции валидируют длину/конечность и бросают `INVALID_EMBEDDING`.

> **Реализация v1 (TASK-012):** `assign_words_to_turns` реализован на Rust в
> `src-tauri/src/align/assign.rs` и возвращает назначенные слова с исходным
> `word_index`; отброшенные слова видны в статистике `align_words`. Сверх
> контракта §9 Rust-путь добавляет snap к ближайшему turn'у при разрыве
> ≤ `WORD_SNAP_GAP_MS = 1000` и отбрасывает более далёкие слова. Общий
> источник выбирается по данным `Transcription`; fallback на целые
> `AsrSegment` описан в `docs/speaker-identity.md` §9.1. Причина реализации
> в Rust — `docs/adr/0003-word-alignment-in-rust.md`; `src/core/align` не
> создаётся.

---

## 9. Ошибки

```ts
class IdentityError extends Error {
  code: IdentityErrorCode;
  details?: Record<string, unknown>;
}
```

| Код | Когда |
|---|---|
| `INVALID_CLUSTER` | битые поля/turns/статус кластера |
| `INVALID_PROFILE` | битые поля профиля |
| `INVALID_EMBEDDING` | длина ≠ dim, NaN/Inf, нулевая норма |
| `INVALID_SETTINGS` | пороги вне допустимых соотношений |
| `INVALID_STATE` | несогласованный набор людей/профилей/кластеров |
| `MODEL_MISMATCH` | merge/split разных моделей/версий |
| `DIM_MISMATCH` | разные размерности |
| `CROSS_MEETING_MERGE` | кластеры из разных встреч |
| `TOO_FEW_CLUSTERS` | merge < 2 кластеров |
| `OVERLAPPING_TURNS` | merge пересекающихся turn'ов |
| `INACTIVE_CLUSTER` | merge/split `superseded` |
| `DUPLICATE_CLUSTER` | один и тот же кластер дважды |
| `ALLOCATION_CONFLICT` | новый ID/метка заняты |
| `TOO_FEW_RANGES` | split < 2 диапазонов |
| `RANGE_NOT_CONTIGUOUS` | разрывы/перекрытия диапазонов |
| `RANGE_MISALIGNED` | граница не по turn'у |
| `RANGE_TOO_SHORT` | диапазон < 1000 мс |
| `NO_SAMPLES` | split без сегментных эмбеддингов |
| `RANGE_WITHOUT_SAMPLES` | в диапазоне нет sample |
| `SAMPLE_OUTSIDE_CLUSTER` | sample вне turn'ов кластера |
| `SAMPLE_CLUSTER_NOT_FOUND` | sample ссылается на неизвестный кластер |
| `INVALID_SAMPLE` | битый sample |
| `NOT_LINKED` | unmatch кластера без человека |
| `SUPERSEDED_CLUSTER` | операция над superseded |
| `INVALID_REASON` | пустая/длинная причина |
| `SAME_PERSON` | mergePeople source === target |
| `SOURCE_ALREADY_MERGED` | source уже merged |
| `TARGET_ALREADY_MERGED` | target уже merged |
| `PERSON_DELETED` | человек удалён |
| `PERSON_NOT_FOUND` | человека нет |
| `PROFILE_LIMIT` | неверный лимит профилей |

Сообщения не показываются пользователю напрямую: UI маппит коды в i18n-строки.

---

## 10. Приёмка контракта

Тесты `core/identity` (TASK-011) обязаны покрыть:

1. **Порог 0.80:** score 0.807 + margin 0.571 → `auto`; score 0.770 → не
   `auto`; score 0.663 → `new`/`needs_review` по длительности.
2. **Длительность профиля:** профиль 58 с → `needs_review`; 121 с → `auto`.
3. **Margin:** score 0.85, runner 0.80 → `needs_review` (`LOW_MARGIN`).
4. **Один человек в реестре:** `margin = null`, score 0.85 → `auto`.
5. **Короткий кластер:** 8 с → `unknown`, кандидаты пусты; 20 с + score 0.75
   → `needs_review`; 20 с + score 0.40 → `unknown`. 60 с без кандидата →
   `new` без профиля (голос появляется в «Людях»); 60 с + score 0.75 →
   `needs_review` с кандидатом.
6. **Stale:** единственный профиль stale, кластер 130 с → `needs_review`
   (`STALE_PROFILES_EXIST`), не `new`.
7. **Чужая модель:** `active_model.version = "1"`, кластер версии `"0"`,
   130 с → `needs_review` (`CLUSTER_MODEL_MISMATCH`), кандидаты пусты.
8. **Merge:** два кластера одной встречи, непересекающиеся turn'ы → новый
   кластер, старые `superseded_by = [new_id]`; пересечение → ошибка.
9. **Split:** два диапазона по границам turn'ов → два кластера, сумма речи
   сходится; диапазон не по границе → `RANGE_MISALIGNED`; без samples →
   `NO_SAMPLES`.
10. **Unmatch:** профиль и человек остаются; статус `rejected`, `link_source =
    user`; повторный unmatch → `NOT_LINKED`.
11. **Merge people:** профили и кластеры переходят target; source
    `merged_into`; имена/алиасы по §7.2; лимит профилей архивирует слабые.
12. **Детерминизм:** одинаковый вход → одинаковый `MatchResult` и порядок
    кандидатов.
13. **Отсутствие побочных эффектов:** входные массивы не мутированы.
