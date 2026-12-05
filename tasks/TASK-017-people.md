# TASK-017 — IMPL: раздел «Люди», алиасы и объединение

Status: DONE (2026-12-05)
Type: IMPL (справочник людей: список и поиск, карточка, имя/алиасы/заметки/
цвет, объединение и удаление людей, дополнительный голосовой профиль из
кластера; без merge/split кластеров, unmatch и экспорта)
Оценка: 4–6 дней
Зависимости: TASK-016 (`people`, `identity/manual`, `SpeakerReview`, `samples`,
`search_people`), TASK-015 (UI, Tauri-мост, DTO, asset protocol), TASK-011
(`voice_profiles`, `meeting_speakers`, `active_model`, история), TASK-007
(SQLite-репозитории, append-only история), TASK-002 (`speaker-identity.md`,
`core-identity.md`)
Приоритет: следующий после TASK-016; третий шаг фазы 2

## Цель

Сделать людей полноценным справочником, а не побочным результатом проверки
спикеров. После TASK-016 человек появляется из кластера, но его нельзя ни
найти отдельно, ни отредактировать, ни объединить с дублем.

- добавить раздел «Люди» с поиском по имени и алиасам и карточкой человека;
- показать голосовые профили человека без эмбеддингов и встречи, где он
  говорил;
- редактировать имя, алиасы, заметки и цвет; алиасы должны работать в поиске
  спикеров TASK-016;
- объединять дубли людей: профили и кластеры переходят к целевому человеку,
  имя/алиасы сохраняются по правилам §7.4, источник становится tombstone;
- удалять человека по правилам приватности §7.5: профили удаляются, кластеры
  обезличиваются, текст транскрипта остаётся;
- дать возможность сохранить голос уже связанного кластера как
  дополнительный профиль существующего человека — закрыть ограничение
  TASK-016 «новый микрофон, сходство ниже 0.80»;
- не отдавать во frontend эмбеддинги, SQL, `audio_path`, URL ASR и ключи.

Задача — глобальные операции над `people`, их профилями и связями. Merge/split
кластеров и отмена матча остаются TASK-018, экспорт — TASK-019, настройки
моделей и миграция эмбеддингов — TASK-020.

## Текущее состояние

- `people` уже хранит `display_name`, `aliases_json`, `notes`, `color`,
  `merged_into`, `deleted_at`; миграция v2 добавила `samples` в
  `meeting_speakers`, новых колонок для этой задачи не требуется.
- `PeopleRepo` умеет `create`, `get`, `list`, `update`, `soft_delete`,
  `set_merged_into`; `VoiceProfilesRepo` — `list_by_person`, `list_all`,
  `list_active_by_model`, `set_status`; `HistoryRepo` — только append и
  выборки по кластеру/последним событиям.
- `MeetingSpeakersRepo` умеет `get`, `get_by_label`, `list_by_meeting`,
  `list_labels`, `has_clusters`, `update_link`, но не умеет выбирать кластеры
  по человеку, массово переносить или обезличивать их.
- `VoiceProfilesRepo` не умеет удалять профили, переносить их на другого
  человека и считать профили по людям.
- `identity/manual.rs` реализует только действия по одному кластеру
  (подтверждение, создание человека, переименование, `unknown`); операций над
  человеком вне встречи нет.
- TASK-016 намеренно не создаёт дополнительный профиль: подтверждение
  существующего человека работает только при наличии совместимого активного
  профиля, а низкое сходство не добавляет новый профиль.
- `App.tsx` показывает только `MeetingsScreen`; верхнеуровневой навигации и
  роутера нет.
- `search_people` в TASK-016 уже учитывает `display_name` и `aliases`, поэтому
  после редактирования алиасов поиск спикеров начнёт находить человека без
  изменений в матчинге.
- В git нет реальных аудио, имён, PII, эмбеддингов, баз и абсолютных путей.

Перед началом прочитать:

- `AGENTS.md` — правила, команды, безопасность;
- `PROJECT.md` §3–§7, §9, §14 — сценарий, слои, данные, идентичность,
  приватность, roadmap и журнал решений;
- `docs/speaker-identity.md` §1, §2, §5.4, §6, §7.4, §7.5, §11, §14 —
  сущности, несколько профилей, статусы, merge/delete людей, UI, приватность;
- `docs/core-identity.md` §2, §7, §9 — транзакционность, `mergePeople` и
  ошибки;
- `docs/adr/0002-identity-in-rust.md`, `docs/adr/0006-ui-commands-and-worker.md`,
  `docs/adr/0007-speaker-review-in-rust.md`;
- `tasks/TASK-011-embeddings-registry-matching.md`,
  `tasks/TASK-015-meetings-list-worker.md`,
  `tasks/TASK-016-speaker-review.md`;
- `src-tauri/src/identity/`, `src-tauri/src/db/`, `src-tauri/src/commands/`,
  `src/features/meetings/`, `src/App.tsx`, `src/stores/useAppStore.ts`,
  `src-tauri/migrations/`.

## Зафиксированные решения

- **Раздел «Люди» — верхнеуровневый вид рядом со «Встречами», без
  react-router.** В `useAppStore` добавляется `view: "meetings" | "people"`;
  `App.tsx` рисует две кнопки-вкладки и монтирует нужный экран. TASK-016 уже
  отказался от роутера; новая зависимость не нужна.
- **Справочник master-detail, как встречи.** Слева список с поиском, справа
  карточка выбранного человека. Выбор и загрузка — в отдельном
  `usePeopleStore`; устаревшие ответы отбрасываются по токену.
- **Чтение и запись — в Rust `identity/people.rs`.** Объединение, удаление и
  добавление профиля меняют `people`, `voice_profiles`, `meeting_speakers` и
  историю одной транзакцией. Причины те же, что в ADR 0002/0007: SQLite и
  эмбеддинги не уходят во frontend, частично применённых решений быть не
  должно.
- **Миграций нет.** Схема v2 уже содержит все нужные поля. Меняются только
  репозиторные методы чтения/записи и доменные операции.
- **Имя и алиасы очищаются детерминированно.** Имя — trim, без control-
  символов, ≤ 200; пустая строка означает `NULL` (человек без имени —
  нормальное состояние). Алиас — trim, без control-символов, ≤ 200, непустой;
  не больше 32 алиасов, без дублей без учёта регистра. Заметки — до 4000
  символов, переводы строк и табы сохраняются, остальные control-символы
  удаляются. Цвет — `NULL` или `#RRGGBB`; в БД пишется в верхнем регистре.
  Клиентская валидация повторяет серверную, но сервер — источник истины.
- **Алиасы не уникальны между людьми.** Два человека могут иметь одинаковый
  алиас; поиск покажет обоих. Уникальность проверяется только внутри одного
  человека.
- **Переименование в справочнике пишет историю `rename`.** Меняется только
  `people.display_name`; `meeting_speaker_id = NULL`, payload
  `{ person_id, old_name, new_name }`. Изменение алиасов, заметок и цвета
  историю не пишет: в контракте нет отдельного действия, а PII в аудит не
  добавляется без необходимости.
- **Объединение людей следует §7.4 с одним уточнением про алиасы.** Профили
  всех статусов и не-`superseded` кластеры источника переходят целевому
  человеку; статусы профилей, `status`, `link_source` и `profile_id` кластеров
  не меняются. Имя:
  - если у целевого нет имени, а у источника есть — целевой наследует имя;
  - если имена разные — имя источника добавляется в алиасы целевого;
  - если алиасов уже 32 — имя не добавляется, `adopted_name = null`;
  - **алиасы источника также переносятся** в целевого после имени, без дублей
    (без учёта регистра) и в пределах 32. Это осознанное уточнение §7.4,
    иначе поиск теряет имена источника; правило фиксируется в
    `docs/speaker-identity.md` и `docs/core-identity.md`;
  - источник очищается (`display_name`, `aliases`, `notes`, `color` = null) и
    получает `merged_into = target`.
- **`candidates_json` чужих кластеров не переписывается.** Это исторические
  подсказки, а не ссылки; tombstone-человек исключается из поиска, списка и
  DTO. Если кандидат указывает на merged-человека, UI показывает `spk_XXXX`
  без имени.
- **Лимит профилей применяется при merge и добавлении профиля.** После
  переноса/добавления активные профили целевого сортируются по
  `quality × speech_ms` убыванию (tie-break — `id` возрастание); первые
  `max_profiles_per_person` остаются `active`, остальные переводятся в
  `rejected` с `rejected_at = at` и историей `profile_reject` с reason
  `profile_limit`. Профили не удаляются.
- **Удаление человека следует §7.5.** Человек должен быть активен (не
  deleted/merged). Все его профили удаляются физически; все не-`superseded`
  кластеры обезличиваются: `person_id = NULL`, `profile_id = NULL`,
  `status = unknown`, `link_source = NULL`, `confidence/runner_up/margin =
  NULL`, `candidates = []`; `updated_at = at`. Текст `segments` и история не
  меняются. `people` мягко удаляется: PII-поля очищаются, `deleted_at`
  заполняется, ID не переиспользуется. История — `person_delete` с числами,
  без имён и алиасов.
- **Tombstone-источники, указывающие на удалённого целевого, остаются как
  есть.** Они уже скрыты из справочника; разрывать цепочку `merged_into` в v1
  не нужно. Это фиксируется в ADR.
- **Дополнительный профиль создаётся только из связанного кластера.**
  Команда доступна для `auto`/`confirmed`/`new` с `person_id`; для
  `needs_review`/`unknown`/`rejected`/`superseded` — `profile_not_eligible`.
  Профиль пишется, если:
  - модель кластера совпадает с `active_model`;
  - `speech_ms >= min_speech_profile_ms`;
  - `quality >= quality_profile_min`;
  - центроид не нулевой;
  - у человека ещё нет совместимого активного профиля **или** лучший score
    этого человека `< score_auto` (0.80). Если score уже `≥ 0.80`, профиль не
    нужен: статус `similarity_high`.
- **Идемпотентность добавления профиля — по истории.** Если у кластера уже
  есть событие `profile_create`, повторная команда возвращает
  `ProfileAlreadyRecorded` и ничего не пишет. Это защищает от дублей при
  двойном клике и повторном открытии карточки. Повторное добавление после
  архивации профиля в TASK-017 не поддерживается.
- **`meeting_speakers.profile_id` при добавлении профиля не меняется.**
  Связь хранит профиль, по которому принималось решение; новый профиль
  попадает в реестр и в карточку человека. Это не ломает `auto`-инвариант
  схемы.
- **Мутации из справочника обновляют открытую встречу.** После изменения,
  объединения или удаления человека `usePeopleStore` вызывает
  `useMeetingsStore.refreshSelected()`, если встреча выбрана; иначе карточка
  встречи покажет старое имя до следующего открытия.
- **DTO без эмбеддингов и путей.** `source_meeting_id` — непрозрачный ID и
  допустим; `audio_path`, SQL, URL ASR, ключи и профильные векторы — нет.
  Ошибки — только `UiError { code }`, тексты локализуются на клиенте.
- **Новых зависимостей нет.** Используются существующие `serde`, `rusqlite`,
  `serde_json`, React, zustand, i18next и текущие компоненты shadcn/ui.

## Объём работ

### 1. Репозитории и модель чтения

`src-tauri/src/db/people.rs`:

- `PeopleRepo::list_active(conn) -> DbResult<Vec<Person>>` — все люди, где
  `deleted_at IS NULL AND merged_into IS NULL`, сортировка по `id`;
- общий валидатор/очистка для имени, алиасов, заметок и цвета можно вынести в
  `identity/people.rs`; репозиторий продолжает проверять структурные
  инварианты (`aliases ≤ 32`, непустые, CI-уникальные, цвет `#RRGGBB`);
- `soft_delete` и `set_merged_into` остаются, но вызываются только после
  доменных проверок из `identity/people.rs`.

`src-tauri/src/db/profiles.rs`:

- `VoiceProfilesRepo::reassign_person(conn, from, to)` —
  `UPDATE voice_profiles SET person_id = ?2 WHERE person_id = ?1`; возвращает
  число строк;
- `VoiceProfilesRepo::delete_by_person(conn, person_id)` — физическое удаление
  профилей человека; возвращает число строк; `meeting_speakers.profile_id`
  у не-`superseded` кластеров уже обнулён доменной операцией, у
  `superseded` — `ON DELETE SET NULL`;
- `VoiceProfilesRepo::counts_by_person(conn) -> DbResult<BTreeMap<String,
  ProfileCounts>>`, где `ProfileCounts { active: i64, total: i64 }`;
- `list_by_person` остаётся для карточки; `list_active_by_model` — для
  матчинга и проверки score.

`src-tauri/src/db/meeting_speakers.rs`:

- `MeetingSpeakersRepo::list_by_person(conn, person_id, include_superseded) ->
  DbResult<Vec<MeetingSpeaker>>`;
- `reassign_person(conn, from, to, at)` —
  `UPDATE meeting_speakers SET person_id = ?2, updated_at = ?3
  WHERE person_id = ?1 AND status <> 'superseded'`; возвращает число строк;
- `depersonalize_by_person(conn, person_id, at)` — тот же фильтр
  `status <> 'superseded'`; ставит `person_id = NULL`, `profile_id = NULL`,
  `status = 'unknown'`, `link_source = NULL`, `confidence = NULL`,
  `runner_up = NULL`, `margin = NULL`, `candidates_json = '[]'`,
  `updated_at = at`; возвращает число строк;
- `meeting_counts_by_person(conn) -> DbResult<BTreeMap<String, i64>>` —
  число различных `meeting_id` среди не-`superseded` кластеров с
  `person_id IS NOT NULL`;
- для появлений человека в карточке: либо `list_by_person` + `MeetingsRepo::get`,
  либо отдельный join-запрос `meeting_speakers JOIN meetings` с
  `person_id = ?` и `status <> 'superseded'`, отсортированный по
  `started_at DESC`, затем `local_label`. Выбрать один вариант и покрыть
  тестом; N+1 по местной БД допустим, но join предпочтительнее.

`src-tauri/src/db/history.rs`:

- `HistoryRepo::profile_created_speaker_ids(conn, meeting_id) ->
  DbResult<BTreeSet<String>>` — `SELECT DISTINCT meeting_speaker_id` по
  `action = 'profile_create'` и кластерам встречи. Нужен, чтобы
  `MeetingDetail` не делал по запросу на каждого спикера.

### 2. Rust: `identity/people.rs`

Создать `src-tauri/src/identity/people.rs` (и `pub mod people;` в `mod.rs`):

```rust
pub struct PersonUpdate {
    pub display_name: Option<String>,
    pub aliases: Vec<String>,
    pub notes: Option<String>,
    pub color: Option<String>,
}

pub struct MergeSummary {
    pub adopted_name: Option<String>,
    pub moved_profiles: usize,
    pub moved_clusters: usize,
    pub rejected_profiles: Vec<String>,
}

pub struct DeleteSummary {
    pub profiles_deleted: usize,
    pub clusters_depersonalized: usize,
}

pub struct ProfileAddOutcome {
    pub profile_id: String,
    pub active: bool,
    pub archived_profile_id: Option<String>,
}

pub fn search_people(
    db: &Database,
    query: &str,
    limit: usize,
) -> IdentityResult<Vec<PersonSummary>>;

pub fn get_person(db: &Database, person_id: &str) -> IdentityResult<PersonDetailData>;

pub fn update_person(
    db: &Database,
    person_id: &str,
    update: &PersonUpdate,
    at: &str,
) -> IdentityResult<()>;

pub fn merge_people(
    db: &Database,
    source_id: &str,
    target_id: &str,
    at: &str,
) -> IdentityResult<MergeSummary>;

pub fn delete_person(
    db: &Database,
    person_id: &str,
    at: &str,
) -> IdentityResult<DeleteSummary>;

pub fn add_profile_for_cluster(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    at: &str,
) -> IdentityResult<ProfileAddOutcome>;
```

`PersonSummary` — доменная сводка: `id`, `display_name`, `aliases`,
`color`, `active_profiles`, `total_profiles`, `meetings`. `PersonDetailData` —
человек, профили и появления; DTO-сборка может остаться в `commands`, чтобы
не смешивать доменные имена с UI-полями.

Общее:

- валидировать `person_id` (формат `spk_XXXX`), `at` и `meeting_id` там, где
  он есть; ошибки без имён, алиасов, эмбеддингов и путей;
- все записи одной транзакцией `conn.transaction()`;
- `Debug`/ошибки не содержат PII и векторов;
- поиск — в Rust, а не `LIKE`: SQLite `LIKE` регистронезависим только для
  ASCII, а имена могут быть на кириллице. Загрузить `list_active`, отфильтровать
  `display_name`/`aliases` через `to_lowercase().contains(query)`, отсортировать
  по отображаемому имени (CI), затем `id`, ограничить `limit` (вызывающий
  передаёт 200);
- `PersonSummary` заполняет счётчики из `counts_by_person` и
  `meeting_counts_by_person`; люди без имени всё равно попадают в список и
  отображаются как `spk_XXXX`.

`update_person`:

1. Человек существует, `deleted_at IS NULL`, `merged_into IS NULL`; иначе
   `PersonUnavailable`.
2. Очистить имя, алиасы, заметки, цвет; ошибки — `InvalidName`,
   `InvalidAlias`, `InvalidNotes`, `InvalidColor`.
3. Если `display_name` изменился — `rename` в историю (actor `user`,
   `meeting_speaker_id = NULL`, payload `{ person_id, old_name, new_name }`).
   Если имя не изменилось, историю не писать.
4. `PeopleRepo::update` с новыми полями; вернуть свежие данные через
   `get_person`.

`merge_people`:

1. `source_id != target_id`, иначе `SamePerson`.
2. Оба человека существуют, не deleted и не merged; иначе
   `PersonUnavailable` (в том числе `TargetAlreadyMerged`).
3. Собрать все профили источника (`list_by_person`, включая `stale` и
   `rejected`) и не-`superseded` кластеры; перенести их на целевого.
4. Применить правила имени и алиасов из «Зафиксированных решений»; при
   переносе алиасов соблюдать лимит 32 и CI-уникальность.
5. Пересчитать лимит активных профилей целевого; лишние — `rejected` с
   `rejected_at = at`; для каждого записать `profile_reject` (reason
   `profile_limit`, `quality`, `speech_ms`).
6. Очистить источник и выставить `merged_into = target`; `created_at`
   не меняется.
7. История `merge_people`: actor `user`, `person_id = target`, payload
   `{ source_person_id, target_person_id, moved_profile_ids, adopted_name }`.
   `moved_cluster_ids` в payload не добавлять: контракт §7.4 фиксирует четыре
   поля.
8. Циклы запрещены: целевой не может быть merged; источник может быть
   целевым для других tombstone-людей — цепочки допустимы, циклов не
   возникает.

`delete_person`:

1. Человек существует, активен и не merged; иначе `PersonUnavailable`.
2. Удалить все профили человека (физически).
3. Обезличить все не-`superseded` кластеры.
4. `PeopleRepo::soft_delete` (очищает имя, алиасы, заметки, цвет и ставит
   `deleted_at`).
5. История `person_delete`: actor `user`, `person_id`, payload
   `{ profiles_deleted, clusters_depersonalized }`; без имён/алиасов.
6. Если на удаляемого человека ссылаются tombstone-источники, их
   `merged_into` не трогать.

`add_profile_for_cluster`:

1. Загрузить кластер по `meeting_id` + `local_label`; отсутствие —
   `ClusterNotFound`.
2. Кластер должен иметь `person_id` и статус `auto`/`confirmed`/`new`;
   иначе `ProfileNotEligible`.
3. Человек существует и активен; иначе `PersonUnavailable`.
4. Если в истории кластера уже есть `profile_create` —
   `ProfileAlreadyRecorded`.
5. Проверить `active_model`, `speech_ms`, `quality`, ненулевой центроид.
6. Найти совместимые активные профили человека; если есть и лучший score
   `>= score_auto` — `ProfileNotEligible` (UI заранее показывает
   `similarity_high`).
7. Создать `VoiceProfile` (`status = active`, `source_meeting_id =
   cluster.meeting_id`, `samples = cluster.samples`, embedding/quality/
   speech_ms из кластера).
8. Применить лимит активных профилей, как при merge.
9. История `profile_create`: actor `user`, `meeting_speaker_id`,
   `person_id`, payload `{ profile_id, person_id, speech_ms, quality,
   samples, source: "user" }`. Если профиль сразу архивирован — ещё
   `profile_reject` с reason `profile_limit`.
10. Вернуть `ProfileAddOutcome`; `meeting_speakers.profile_id` не менять.

`src-tauri/src/identity/error.rs`: добавить варианты `SamePerson`,
`ProfileAlreadyRecorded`, `ProfileNotEligible`, `InvalidAlias`,
`InvalidColor`, `InvalidNotes`. Сообщения без PII.

### 3. Tauri-команды, DTO и сервисы

`src-tauri/src/commands/dto.rs`:

```rust
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonListItem {
    pub id: String,
    pub name: Option<String>,
    pub aliases: Vec<String>,
    pub color: Option<String>,
    pub active_profiles: i64,
    pub total_profiles: i64,
    pub meetings: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonView {
    pub id: String,
    pub name: Option<String>,
    pub aliases: Vec<String>,
    pub notes: Option<String>,
    pub color: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceProfileView {
    pub id: String,
    pub model: String,
    pub model_version: String,
    pub speech_ms: i64,
    pub samples: i64,
    pub quality: f64,
    pub status: ProfileStatus,
    pub source_meeting_id: Option<String>,
    pub source_meeting_title: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonClusterView {
    pub local_label: String,
    pub status: SpeakerStatus,
    pub speech_ms: i64,
    pub confidence: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonMeetingView {
    pub meeting_id: String,
    pub title: Option<String>,
    pub started_at: String,
    pub clusters: Vec<PersonClusterView>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonDetail {
    pub person: PersonView,
    pub profiles: Vec<VoiceProfileView>,
    pub meetings: Vec<PersonMeetingView>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonUpdateInput {
    pub name: Option<String>,
    pub aliases: Vec<String>,
    pub notes: Option<String>,
    pub color: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MergePeopleResult {
    pub person: PersonDetail,
    pub adopted_name: Option<String>,
    pub moved_profiles: i64,
    pub moved_clusters: i64,
    pub rejected_profiles: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileAddStatus {
    Available,
    Recorded,
    NotLinked,
    SimilarityHigh,
    SpeechTooShort,
    QualityTooLow,
    ModelMismatch,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddSpeakerProfileResult {
    pub detail: MeetingDetail,
    pub profile_id: String,
    pub active: bool,
    pub archived_profile_id: Option<String>,
}
```

Расширить `SpeakerView` полем `profile_add: ProfileAddStatus`; остальные поля
не меняются. `ProfileEligibility` остаётся для формы нового человека.

Сервисы в `src-tauri/src/commands/service.rs`:

```rust
pub fn list_people(db: &Database, query: &str) -> Result<Vec<PersonListItem>, UiError>;
pub fn get_person(db: &Database, person_id: &str) -> Result<PersonDetail, UiError>;
pub fn update_person(
    db: &Database,
    person_id: &str,
    input: PersonUpdateInput,
    now: &str,
) -> Result<PersonDetail, UiError>;
pub fn merge_people(
    db: &Database,
    source_person_id: &str,
    target_person_id: &str,
    now: &str,
) -> Result<MergePeopleResult, UiError>;
pub fn delete_person(db: &Database, person_id: &str, now: &str) -> Result<(), UiError>;
pub fn add_speaker_profile(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    now: &str,
) -> Result<AddSpeakerProfileResult, UiError>;
```

- `build_meeting_detail` один раз загружает активные профили (или все профили)
  и историю `profile_create` встречи, чтобы посчитать `profile_add` без N+1:
  - нет `person_id` или статус не `auto`/`confirmed`/`new` → `NotLinked`;
  - есть событие `profile_create` → `Recorded`;
  - модель не совпадает с `active_model` → `ModelMismatch`;
  - речь короче порога → `SpeechTooShort`;
  - качество ниже порога или нулевой центроид → `QualityTooLow`;
  - у человека есть совместимый активный профиль с лучшим score
    `>= settings.score_auto` → `SimilarityHigh`;
  - иначе `Available`.
- `list_people` читает `PersonSummary` через `identity::people::search_people` и
  добавляет счётчики/имена; сортировка — по отображаемому имени (CI), затем
  `id`.
- `get_person` собирает профили (`ProfileStatus` сериализуется как
  `active`/`stale`/`rejected`) и встречи; `source_meeting_title` берётся из
  `MeetingsRepo`, `audio_path` не читается.
- `update_person`/`merge_people`/`delete_person` вызывают `identity::people` и
  возвращают свежий DTO; `delete_person` — без DTO.
- `add_speaker_profile` вызывает доменную операцию, затем `meeting_detail` и
  складывает результат в `AddSpeakerProfileResult`; worker не уведомляется.

Tauri-команды в `commands/mod.rs`:

```text
list_people(query?) -> PersonListItem[]
get_person(personId) -> PersonDetail
update_person(personId, input) -> PersonDetail
merge_people(sourcePersonId, targetPersonId) -> MergePeopleResult
delete_person(personId) -> ()
add_speaker_profile(meetingId, localLabel) -> AddSpeakerProfileResult
```

- команды только достают `Database` и вызывают сервис;
- `Worker::notify` не вызывается;
- `spawn_blocking` не нужен: операции короткие и работают только с SQLite.

`UiErrorCode`: добавить `SamePerson`, `InvalidAlias`, `InvalidColor`,
`InvalidNotes`, `ProfileAlreadyRecorded`, `ProfileNotEligible`
(`snake_case` в JSON: `same_person`, `invalid_alias`, `invalid_color`,
`invalid_notes`, `profile_already_recorded`, `profile_not_eligible`).
Маппинг `IdentityError`:

- `SamePerson` → `SamePerson`;
- `InvalidAlias` → `InvalidAlias`;
- `InvalidColor` → `InvalidColor`;
- `InvalidNotes` → `InvalidNotes`;
- `ProfileAlreadyRecorded` → `ProfileAlreadyRecorded`;
- `ProfileNotEligible` → `ProfileNotEligible`;
- `PersonNotFound`/`PersonUnavailable` — существующие коды;
- `ClusterNotFound`/`ClusterNotAssignable` — `SpeakerNotFound`/
  `ProfileNotEligible` в зависимости от команды;
- `Db` → `DatabaseError`;
- остальные — `InternalError`.

### 4. Frontend: навигация и справочник

`src/stores/useAppStore.ts`:

- `view: "meetings" | "people"`, `setView(view)`;
- `view` не сохраняется в localStorage: при запуске открываются «Встречи».

`src/App.tsx`:

- кнопки-вкладки «Встречи» / «Люди» рядом с заголовком или под ним, с
  `aria-pressed`;
- `MeetingsScreen` и `PeopleScreen` рендерятся по `view`; переключение не
  создаёт роутер;
- при возврате на «Встречи» ранее выбранная встреча остаётся выбранной.

`src/features/people/types.ts`:

- `PersonListItem`, `PersonView`, `VoiceProfileView`, `PersonClusterView`,
  `PersonMeetingView`, `PersonDetail`, `PersonUpdateInput`,
  `MergePeopleResult`, `ProfileAddStatus`, `AddSpeakerProfileResult`;
- новые коды ошибок в `uiErrorCodes`.

`src/features/people/api.ts`:

```ts
listPeople(query: string | null): Promise<PersonListItem[]>
getPerson(personId: string): Promise<PersonDetail>
updatePerson(personId: string, input: PersonUpdateInput): Promise<PersonDetail>
mergePeople(sourcePersonId: string, targetPersonId: string): Promise<MergePeopleResult>
deletePerson(personId: string): Promise<void>
```

`src/features/people/usePeopleStore.ts`:

- состояние: `people`, `selectedId`, `detail`, `query`, `listLoading`,
  `detailLoading`, `busy`, `error`;
- `loadPeople(query?)` — с токеном, устаревшие ответы игнорируются;
- `selectPerson(id)` — загружает карточку;
- `updateSelected(input)`, `mergeSelected(targetId)`, `deleteSelected()`:
  ставят `busy`, вызывают API, обновляют список/карточку, сбрасывают `busy`;
  ошибка — в общий `error`;
- после мутаций вызывать `useMeetingsStore.getState().refreshSelected()` (если
  встреча выбрана), чтобы имя/статус спикера обновились;
- после merge выбирать целевого человека; после delete очищать выбор и
  выбирать первого из списка;
- поиск с debounce 250 мс живёт в компоненте и вызывает `loadPeople(query)`.

Новые компоненты в `src/features/people/`:

```text
PeopleScreen.tsx      верхний экран: список слева, карточка справа
PeopleList.tsx        поиск, список, счётчики, выбор
PersonDetail.tsx      карточка: заголовок, действия, профили, встречи, форма
PersonForm.tsx        имя, алиасы, заметки, цвет
AliasEditor.tsx       добавление/удаление алиасов с валидацией
MergePersonDialog.tsx поиск целевого человека и подтверждение
DeletePersonDialog.tsx подтверждение удаления
```

Поведение:

- **Список.** Показывает имя, первый алиас или `spk_XXXX`, цветную точку,
  число активных профилей и число встреч. Пустой справочник — пояснение, что
  люди появляются после проверки спикеров. Поиск по имени/алиасам без учёта
  регистра; строка «Ничего не найдено» при пустом результате.
- **Карточка.** Заголовок — имя или `spk_XXXX`; рядом кнопки «Изменить»,
  «Объединить», «Удалить». Секции: алиасы, заметки, профили, встречи.
  Профили показывают модель, версию, `speech_ms`, `samples`, качество, статус,
  источник (название встречи или `source_meeting_id`). Встречи сгруппированы
  по `meeting_id`; внутри — `local_label`, статус, длительность речи,
  `confidence`. Клик по встрече переключает `view` на `meetings` и вызывает
  `selectMeeting(meetingId)`.
- **Форма.** Имя необязательно; пустое поле сохраняется как `NULL`. Алиасы —
  чипы с удалением и полем добавления; Enter/кнопка добавляет; дубли без
  учёта регистра и пустые значения не добавляются; показывается лимит 32.
  Заметки — `textarea`. Цвет — `<input type="color">` и кнопка «Без цвета».
  Кнопки «Сохранить»/«Отмена»; во время сохранения поля disabled.
- **Объединение.** Диалог сначала просит найти целевого человека (исключая
  текущего), затем показывает подтверждение: профили и встречи перейдут к
  целевому, источник станет недоступен, имя источника станет алиасом, если
  отличается. Кнопка подтверждения disabled без цели. После успеха —
  сообщение и выбор целевого человека.
- **Удаление.** Явное подтверждение с объяснением: профили будут удалены,
  спикеры во встречах станут «неизвестными», имя/алиасы/заметки/цвет
  исчезнут, история сохранит только ID и счётчики. Кнопка подтверждения
  красная/ destructive, но без новой зависимости.
- **Доступность.** Кнопки — настоящие `<button>`; у полей есть `<label>`;
  фокус видим; все строки из i18n; ошибки локализованы.

`src/features/meetings/types.ts`:

- добавить `profileAdd: ProfileAddStatus` в `SpeakerView`;
- добавить `ProfileAddStatus`, `AddSpeakerProfileResult`.

`src/features/meetings/api.ts`:

```ts
addSpeakerProfile(meetingId, localLabel): Promise<AddSpeakerProfileResult>
```

`src/features/meetings/useMeetingsStore.ts`:

- `addSpeakerProfile(localLabel)`: busy, вызов API, обновление `detail` из
  `result.detail`, возврат/сохранение `result` для сообщения;
- ошибка — в общий `error`; после успеха список встреч не меняется.

`SpeakerRow.tsx`:

- если `speaker.profileAdd === "available"` — кнопка «Запомнить этот голос»
  (i18n) рядом с именем/вырезкой; disabled при `blocked`/`busy`;
- если `recorded` — короткая пометка «Голос сохранён в профиль»;
- если `similarity_high` — пометка «Голос уже уверенно узнаётся, профиль не
  нужен»;
- если `speech_too_short`/`quality_too_low`/`model_mismatch` — подсказка,
  почему профиль не будет создан (переиспользовать тексты
  `speakerReview.profile_*`, но не блокировать остальные действия);
- `not_linked` — ничего не показывать.

`MeetingDetail.tsx`:

- передать в `SpeakerReview` обработчик `onAddProfile`;
- после успеха показать локальное сообщение: профиль создан; если
  `archivedProfileId` не null — «самый слабый профиль перемещён в архив по
  лимиту».

### 5. i18n

Добавить одинаковый набор ключей в `src/i18n/locales/ru.json` и `en.json`:

- `nav.meetings`, `nav.people`, `nav.label`;
- `people.*`: заголовок, поиск и placeholder, пустой список, «ничего не
  найдено», имя, алиасы, добавить/удалить алиас, заметки, цвет, без цвета,
  сохранить/отмена, профили, встречи, нет профилей, нет встреч, активных
  профилей, всего профилей, источник, статус профиля, объединить, объединение,
  поиск целевого, подтверждение объединения, удалить, подтверждение удаления,
  сообщения об успехе, лимит алиасов, слишком длинное имя/заметки, неверный
  цвет, «человек без имени»;
- `profileStatus.active`, `profileStatus.stale`, `profileStatus.rejected`;
- `speakerReview.addProfile`, `speakerReview.profileRecorded`,
  `speakerReview.profileSimilarityHigh`, `speakerReview.addProfileSuccess`,
  `speakerReview.addProfileArchived`;
- `errors.*`: `same_person`, `invalid_alias`, `invalid_color`, `invalid_notes`,
  `profile_already_recorded`, `profile_not_eligible`.

`npm run i18n:check` должен проходить; хардкода строк в компонентах нет.

### 6. Тесты

Rust (`db/`, `identity/people.rs`, `commands/tests.rs`):

- `PeopleRepo::list_active` не возвращает deleted и merged; `search_people`
  находит по имени и алиасу без учёта регистра (включая кириллицу),
  сортирует детерминированно и соблюдает `limit`;
- `update_person` очищает имя/алиасы/заметки/цвет; пустое имя даёт `NULL`;
  отклоняет пустой/дублирующийся/слишком длинный алиас, неверный цвет и
  слишком длинные заметки;
- переименование пишет `rename` с `old_name`/`new_name` и
  `meeting_speaker_id = NULL`; изменение только алиасов/заметок/цвета
  историю не пишет; повторное сохранение того же имени — no-op;
- `merge_people` переносит все профили (включая `stale`/`rejected`) и
  не-`superseded` кластеры, сохраняет статусы и `link_source`;
- `merge_people` при пустом имени целевого наследует имя источника; при
  разных именах добавляет имя источника в алиасы; при одинаковых — не
  добавляет; при 32 алиасах — не добавляет и `adopted_name = null`;
- алиасы источника переносятся без дублей и в пределах 32;
- источник после merge — tombstone (`merged_into = target`, PII очищена),
  `spk_` не переиспользуется;
- `merge_people` отклоняет `source == target`, deleted/merged source и target;
- лимит профилей: при превышении самые слабые по `quality × speech_ms`
  становятся `rejected`, пишется `profile_reject` с `profile_limit`;
- `delete_person` удаляет профили, обезличивает только не-`superseded`
  кластеры, сохраняет `segments` и `superseded`, очищает PII, пишет
  `person_delete` со счётчиками; повторное удаление — `PersonUnavailable`;
- `add_profile_for_cluster` создаёт профиль для `confirmed`/`auto`/`new` при
  прохождении гейтов и score `< 0.80`; пишет `profile_create` и не меняет
  `meeting_speakers.profile_id`;
- `add_profile_for_cluster` при score `>= 0.80` — `ProfileNotEligible`;
  при `needs_review`/`unknown`/`rejected`/`superseded` — `ProfileNotEligible`;
  при короткой речи/низком качестве/чужой модели — `ProfileNotEligible`;
- повторный `add_profile_for_cluster` — `ProfileAlreadyRecorded`, новых
  профилей и истории нет;
- при лимите профилей новый профиль может быть архивирован; это видно в
  `ProfileAddOutcome` и истории;
- DTO `PersonDetail`/`VoiceProfileView` не содержат `embedding`, `audio_path`,
  SQL и путей; `SpeakerView.profileAdd` считается по правилам выше;
- `UiError` сериализуется только с `code`; новые коды покрыты маппингом;
- люди, профили и история не меняют `meetings.status`, `jobs` и `segments`;
- worker не требуется для операций справочника.

Frontend (Vitest + Testing Library, mock `invoke`):

- вкладка «Люди» открывает `PeopleScreen`, вкладка «Встречи» возвращает
  список встреч;
- список показывает имя/алиас/`spk_XXXX`, счётчики и фильтруется поиском;
- выбор человека загружает карточку; клик по встрече переключает вкладку и
  выбирает встречу;
- форма сохраняет имя, алиасы, заметки, цвет; пустые алиасы и дубли не
  добавляются; ошибки показываются локализованно;
- объединение: поиск целевого, подтверждение, вызов `merge_people`, выбор
  целевого;
- удаление: подтверждение, вызов `delete_person`, очистка выбора;
- `SpeakerRow` показывает кнопку «Запомнить голос» только при
  `profileAdd === "available"`, вызывает `add_speaker_profile`, обновляет
  detail и показывает сообщение; при `recorded`/`similarity_high`/гейтах
  кнопки нет;
- `App.test.tsx` и `MeetingsScreen.test.tsx` обновлены под новую навигацию и
  поле `profileAdd`;
- новые коды ошибок есть в RU/EN.

### 7. Документы

- `docs/adr/0008-people-directory-in-rust.md` — почему справочник, merge,
  delete и добавление профиля живут в Rust `identity/people.rs`; почему нет
  роутера; правила merge/delete; добавление профиля и лимит; tombstone-цепочки
  и не переписанные `candidates_json`;
- `PROJECT.md` §3 (сценарий справочника), §4 (`identity/people`, команды), §5
  (DTO, отсутствие утечек), §6 (merge/delete людей, дополнительный профиль),
  §7 (приватность), §9 (статус, следующая задача), §14 (журнал решений);
- `docs/speaker-identity.md` §5.4 (ручное добавление профиля), §7.4 (алиасы
  источника и реализация merge), §7.5 (удаление), §11 (экран «Люди»), §14
  (приватность);
- `docs/core-identity.md` — примечание, что `mergePeople` и удаление/добавление
  профиля реализованы в Rust `identity/people.rs`, а `mergeClusters`/`split`/
  `unmatch` — TASK-018;
- README EN/RU — что уже работает: справочник людей, алиасы, объединение и
  дополнительный профиль;
- `CHANGELOG.md` — запись в `Unreleased`;
- `AGENTS.md` — TASK-017 DONE, следующая TASK-018, ссылка на это задание;
- этот файл — статус, результат, проверки, handoff.

## Вне объёма

- `unmatch` (`rejected`) и merge/split кластеров — TASK-018.
- Экспорт `transcript.json` и Markdown — TASK-019.
- Онбординг, настройки порогов, выбор моделей, изменение
  `audio_retention_days` и миграция `stale`-профилей — TASK-020.
- Ручное создание человека без голоса и привязка произвольного кластера к
  человеку из справочника: в v0.1 человек появляется из проверки спикеров.
- Ручная архивация/восстановление отдельного профиля, кроме автоматического
  `profile_limit`; управление лимитом профилей — TASK-020.
- Переписывание `candidates_json` после merge и удаления человека.
- Поиск по встречам, редактирование текста транскрипта, запись с микрофона,
  саммари, решения, задачи и LLM.
- Новые Tauri-события/event bus: обновление остаётся polling'ом TASK-015.
- Реальные аудио, имена, PII, ключи, эмбеддинги, базы и абсолютные пути в git.

## Definition of Done

- [ ] В приложении есть раздел «Люди» с поиском, списком и карточкой человека;
      переключение вкладок не ломает выбранную встречу.
- [ ] Карточка показывает имя, алиасы, заметки, цвет, профили без эмбеддингов
      и встречи, где человек говорил; клик по встрече открывает её.
- [ ] Имя, алиасы, заметки и цвет редактируются; алиасы участвуют в поиске
      спикеров; переименование пишет `rename`, остальные поля — без истории.
- [ ] Объединение людей переносит профили и кластеры, применяет правила
      имени/алиасов, соблюдает лимит профилей, оставляет tombstone и историю;
      циклы и повторный merge запрещены.
- [ ] Удаление человека удаляет профили, обезличивает не-`superseded`
      кластеры, очищает PII и пишет `person_delete`; текст транскрипта остаётся.
- [ ] Из связанного кластера можно добавить дополнительный голосовой профиль
      при прохождении гейтов и score `< 0.80`; повторная команда не создаёт
      дубль; при лимите слабый профиль архивируется с историей.
- [ ] DTO не содержат `embedding`, `audio_path`, SQL, URL ASR и ключей;
      `UiError` содержит только код; asset protocol не расширяется.
- [ ] RU/EN покрывают все новые строки; `npm run i18n:check` проходит.
- [ ] Rust- и frontend-тесты покрывают поиск, редактирование, merge, delete,
      добавление профиля, DTO, навигацию и ошибки; реальные данные не нужны.
- [ ] `npm run ci`, `cargo fmt --check`, `cargo clippy -D warnings`,
      `cargo check`, `cargo test`, `npm run tauri build -- --no-bundle`
      проходят.
- [ ] `PROJECT.md`, `docs/speaker-identity.md`, `docs/core-identity.md`,
      ADR 0008, README EN/RU, CHANGELOG, `AGENTS.md` и результат задачи
      обновлены.
- [ ] В git нет реальных аудио, транскриптов, имён, PII, эмбеддингов, баз,
      ключей и абсолютных путей.
- [ ] Сделан осмысленный коммит; CI зелёный.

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

Дополнительно:

- на синтетической встрече создать двух людей, открыть «Люди», найти человека
  по имени и по алиасу;
- изменить имя, алиасы, заметки и цвет; вернуться к встрече и убедиться, что
  имя спикера обновилось, а поиск спикеров находит человека по новому алиасу;
- объединить дубль в целевого человека: профили и встречи видны у целевого,
  источник исчез, в истории есть `merge_people`; при превышении лимита
  появляются `profile_reject`;
- удалить человека: его профили больше не читаются, спикеры во встрече
  показываются как неизвестные, текст транскрипта на месте, в истории есть
  `person_delete`;
- подтвердить низкое сходство, добавить голосовой профиль из кластера,
  убедиться, что появился `vp_` и `profile_create`; повторный клик не создаёт
  второй профиль;
- проверить, что в ответах команд нет `embedding`, `audio_path`, URL ASR,
  ключей и абсолютных путей;
- проверить, что человек без имени и алиасов отображается как `spk_XXXX` и
  не ломает список.

## Риски

| Риск | Митигация |
|---|---|
| Объединение теряет имя/алиасы | правила §7.4 + перенос алиасов источника; тесты на все ветки; подтверждение в UI |
| Случайное удаление человека | явное подтверждение с объяснением; мягкое удаление строки, ID не переиспользуется; история без PII |
| Удаление/merge ломает связи | одна транзакция; обезличивание кластеров и перенос профилей до tombstone; откат при ошибке |
| Дополнительный профиль создаётся для чужого голоса | доступно только связанному кластеру, при score `< 0.80`, гейтах и подтверждении пользователя; повторный вызов идемпотентен |
| Лимит профилей архивирует не тот профиль | сортировка `quality × speech_ms` убыванию, tie-break `id`; история `profile_reject`; результат виден в UI |
| Дубли профилей из-за повторного клика | проверка `profile_create` в истории и `busy` в store; ошибка `profile_already_recorded` |
| Устаревшее имя в открытой встрече | после мутаций справочника вызывается `refreshSelected`; вкладка «Встречи» при возврате сохраняет выбор |
| Кириллица не находится через SQL `LIKE` | поиск в Rust по `to_lowercase().contains`, а не SQL `LIKE`; тест на кириллицу |
| Большой справочник тормозит UI | `limit = 200`, поиск по локальной БД, debounce 250 мс; при росте — отдельная оптимизация |
| PII в истории `rename`/`merge_people` | история локальная и append-only; `person_delete` не пишет имена; это осознанно фиксируется в ADR |
| `candidates_json` указывает на удалённого/merged человека | это историческая подсказка; tombstone исключён из поиска, UI показывает `spk_XXXX` без имени |
| Merge во время обработки встречи | SQLite-мьютекс и транзакции; новые кластеры после merge не матчатся на tombstone, потому что профили уже перенесены |
| Расхождение Rust/TS DTO | `camelCase`-сериализация, типы в `types.ts`, тесты на ключевые поля |
| Модели/ONNX/ASR нужны для тестов | справочник и merge/delete тестируются на in-memory SQLite и синтетических профилях; ASR/ONNX не нужны |

## Этапы выполнения

1. Репозитории: `list_active`, `counts_by_person`, `meeting_counts_by_person`,
   `list_by_person`, `reassign_person`, `depersonalize_by_person`,
   `delete_by_person`, `profile_created_speaker_ids`; тесты.
2. `identity/people.rs`: поиск, обновление, merge, delete, добавление профиля,
   ошибки, тесты на синтетических людях/профилях/кластерах.
3. DTO, сервисы, `UiError`, Tauri-команды и Rust-тесты команд; `profile_add`
   в `SpeakerView`.
4. Frontend: вкладки в `App`, `usePeopleStore`, `PeopleScreen`,
   `PeopleList`, `PersonDetail`, `PersonForm`, `AliasEditor`,
   `MergePersonDialog`, `DeletePersonDialog`, переходы на встречи.
5. Дополнительный профиль в `SpeakerRow`/`SpeakerReview`/`MeetingDetail`,
   i18n, frontend-тесты, ручные проверки.
6. ADR 0008, PROJECT/README/CHANGELOG/AGENTS/identity-документы, полный CI,
   результат и коммит.

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md §3–§7/§9/§14, docs/speaker-identity.md
§1/§2/§5.4/§6/§7.4/§7.5/§11/§14, docs/core-identity.md §2/§7/§9,
docs/adr/0002-identity-in-rust.md, docs/adr/0006-ui-commands-and-worker.md,
docs/adr/0007-speaker-review-in-rust.md,
tasks/TASK-011-embeddings-registry-matching.md,
tasks/TASK-015-meetings-list-worker.md и tasks/TASK-016-speaker-review.md.
Выполни TASK-017: раздел «Люди», алиасы, объединение и дополнительный
голосовой профиль. Добавь Rust-модуль identity/people (поиск, редактирование
имени/алиасов/заметок/цвета, merge людей по §7.4, удаление по §7.5,
add_profile_for_cluster), репозиторные методы для профилей и кластеров,
безопасные DTO и команды list_people/get_person/update_person/merge_people/
delete_person/add_speaker_profile, вкладку «Люди» без роутера, карточку
человека с профилями и встречами, форму, объединение, удаление, кнопку
«Запомнить голос» в проверке спикеров, RU/EN, тесты, ADR 0008 и документы.
Не добавляй merge/split кластеров, unmatch, экспорт, настройки моделей,
LLM, ручное создание человека без голоса, реальные данные, PII, секреты,
облачные зависимости и абсолютные пути. Не отдавай во frontend audio_path,
эмбеддинги, SQL и ключи. Не расширяй asset protocol. Работай этапами из
файла задачи, после каждого этапа обновляй «Состояние (handoff)» и коммить.
Прогони npm run ci, cargo fmt/clippy/check/test и сборку Tauri.
```

## Состояние (handoff) — DONE

Задача выполнена 2026-12-05.

Реализовано:

- репозитории: `PeopleRepo::list_active`, `VoiceProfilesRepo::reassign_person`
  /`delete_by_person`/`counts_by_person`, `MeetingSpeakersRepo::list_by_person`
  /`reassign_person`/`depersonalize_by_person`/`meeting_counts_by_person`,
  `HistoryRepo::profile_created_speaker_ids`; структурная проверка цвета в
  `PeopleRepo`;
- `identity/people.rs`: поиск по имени/алиасам без SQL `LIKE`, карточка,
  очистка и валидация полей, `rename` в истории, merge по §7.4 с переносом
  алиасов источника, лимит активных профилей, удаление по §7.5,
  `add_profile_for_cluster` с гейтами и идемпотентностью по истории;
- DTO `PersonListItem`/`PersonDetail`/`VoiceProfileView`/`PersonClusterView`/
  `PersonMeetingView`/`MergePeopleResult`/`AddSpeakerProfileResult`,
  `SpeakerView.profile_add`; сервисы и команды `list_people`, `get_person`,
  `update_person`, `merge_people`, `delete_person`, `add_speaker_profile`;
- новые коды ошибок `same_person`, `invalid_alias`, `invalid_color`,
  `invalid_notes`, `profile_already_recorded`, `profile_not_eligible`;
- frontend: вкладки «Встречи»/«Люди» без роутера, `usePeopleStore`,
  `PeopleScreen`, `PeopleList`, `PersonDetail`, `PersonForm`, `AliasEditor`,
  `MergePersonDialog`, `DeletePersonDialog`, переход по встрече, обновление
  открытой встречи после мутаций, кнопка «Запомнить этот голос» и сообщения в
  проверке спикеров; RU/EN;
- тесты: Rust (поиск, очистка полей, merge/алиасы, лимит профилей, удаление,
  добавление профиля и гейты, DTO, коды ошибок) и frontend (навигация,
  справочник, поиск, форма, merge, delete, `profile_add`);
- документы: ADR 0008, `PROJECT.md`, `docs/speaker-identity.md`,
  `docs/core-identity.md`, README EN/RU, `CHANGELOG.md`, `AGENTS.md`.

Проверки: `npm run ci` (lint, typecheck, 35 frontend-тестов, i18n, build),
`cargo fmt --check`, `cargo clippy -D warnings`, `cargo check`,
`cargo test` (244 passed, 1 ignored), `npm run tauri build -- --no-bundle`.
Для Linux-сборки окружение использует подготовленный sysroot
`/tmp/opencode/sysroot` через `PKG_CONFIG_PATH`/`PKG_CONFIG_SYSROOT_DIR`;
в CI зависимости ставятся штатно.

Следующая задача — TASK-018: merge/split кластеров и отмена матча. Спорные
места ADR 0008 зафиксированы: перенос алиасов источника, неизменность
`candidates_json`, tombstone-цепочки и правило `profile_add = similarity_high`.
