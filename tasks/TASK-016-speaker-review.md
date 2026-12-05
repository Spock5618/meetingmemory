# TASK-016 — IMPL: экран проверки спикеров (вырезка + имя)

Status: DONE (2026-12-05)
Type: IMPL (проверка спикеров в карточке встречи: прослушать вырезку,
подтвердить матч, подписать имя, создать нового человека; без merge/split,
unmatch и экспорта)
Оценка: 3–5 дней
Зависимости: TASK-015 (UI, Tauri-команды, asset protocol), TASK-011
(`identity`, `meeting_speakers`, `people`, `voice_profiles`), TASK-012
(`segments`), TASK-007 (SQLite-репозитории и история), TASK-014 (retention
аудио)
Приоритет: следующий после TASK-015; второй шаг фазы 2

## Цель

Замкнуть главный продуктовый цикл: после автоматического матчинга пользователь
может проверить каждого спикера и закрепить голос за человеком.

- показать в карточке встречи блок проверки спикеров: локальная метка, имя,
  статус, длительность речи, качество и результат матчинга;
- дать прослушать короткую вырезку кластера прямо в существующем плеере;
- подтвердить автоматический матч (`auto` → `confirmed`);
- выбрать одного из кандидатов `needs_review` или найти человека вручную;
- создать нового человека, при достаточной речи и качестве — сразу с голосовым
  профилем, чтобы он узнавался в следующих встречах;
- подписать имя уже связанного человека (`auto`, `confirmed`, `new`), не меняя
  статус связи;
- отметить `needs_review` как `unknown` («Не знаю») или оставить без решения
  («Пропустить»);
- показывать понятное состояние, если аудио уже удалено retention'ом;
- не отдавать во frontend эмбеддинги, SQL, пути и сырые векторы.

Задача — только ручные решения по спикерам одной встречи. Merge/split
кластеров, отмена существующего матча, справочник людей с алиасами и экспорт
остаются другим задачам.

## Текущее состояние

- TASK-015 добавил `src-tauri/src/commands/` (`dto`, `error`, `service`, `mod`)
  и `src/features/meetings/`: импорт, список, карточка, транскрипт, плеер,
  запуск/отмена, polling, asset protocol `$APPDATA/audio/**`.
- `MeetingDetail.speakers` содержит только `local_label`, `person_id`, `name`,
  `status`, `confidence`, `speech_ms`, `color`. Нет `ms_`-ID, качества,
  `margin`, кандидатов и таймкодов для вырезки.
- `MeetingSpeakersRepo` умеет `get`, `list_by_meeting`, `list_labels`,
  `has_clusters`, `update_link`/`update_link_in` и `set_superseded`. Метода
  `get_by_label` нет.
- `PeopleRepo` умеет создавать, читать, редактировать и мягко удалять людей;
  `VoiceProfilesRepo` — создавать профили и менять статус; `HistoryRepo` —
  только дописывать историю.
- `identity::registry` реализует только автоматический матчинг и регистрацию
  кластеров. Ручных операций `assign`/`new`/`rename` в `identity` нет.
- `identity::matching::score_compatible` и `math::cosine` считают сходство, но
  `score_compatible` приватна.
- `meeting_speakers` не хранит число эксклюзивных сегментов (`samples`),
  поэтому после регистрации нельзя честно создать профиль вручную.
- Аудио проигрывается через штатный `<audio>` и `convertFileSrc`; клик по
  реплике уже ставит `currentTime`. Вырезка по кластеру не реализована.
- Retention удаляет WAV и обнуляет `audio_path`, но оставляет транскрипт,
  кластеры, людей, профили и историю.
- В git нет реальных аудио, имён, PII, эмбеддингов, баз и абсолютных путей.

Перед началом прочитать:

- `AGENTS.md` — правила, команды, безопасность;
- `PROJECT.md` §3–§7, §9, §14 — сценарий, слои, данные, идентичность,
  приватность, roadmap и журнал решений;
- `docs/speaker-identity.md` §2, §3, §4, §5, §6, §11, §14 — схема,
  пороги, статусы, `needs_review` и приватность;
- `docs/core-identity.md` §3, §6, §9 — матчинг, unmatch и коды ошибок;
- `docs/adr/0002-identity-in-rust.md`, `docs/adr/0004-queue-in-rust.md`,
  `docs/adr/0006-ui-commands-and-worker.md`;
- `tasks/TASK-011-embeddings-registry-matching.md`,
  `tasks/TASK-012-word-alignment.md`, `tasks/TASK-014-retention-audio-cleanup.md`,
  `tasks/TASK-015-meetings-list-worker.md`;
- `src-tauri/src/identity/`, `src-tauri/src/db/`, `src-tauri/src/commands/`,
  `src/features/meetings/`, `src-tauri/migrations/`.

## Зафиксированные решения

- **Блок проверки — часть карточки встречи, без нового экрана и роутера.**
  TASK-015 уже выбрал master-detail; `SpeakerReview` встраивается между
  метаданными и транскриптом. `react-router` не добавляется.
- **Вырезка — диапазон времени, а не отдельный файл.** Rust выбирает самый
  длинный turn кластера и возвращает окно до 8 секунд; frontend перематывает
  существующий `<audio>` и ставит паузу на `end_ms`. Новые аудиофайлы не
  создаются, retention и asset protocol не меняются.
- **Подтверждать можно только существующий совместимый профиль.**
  `assign_speaker` и поиск людей работают только с `voice_profiles` той же
  тройки `model`/`model_version`/`dim`, что и кластер, и только со статусом
  `active`. Оценка пересчитывается на сервере; `score` от клиента не
  принимается. Это сохраняет валидный payload истории `match` и не создаёт
  фиктивных чисел.
- **Новый человек создаётся с профилем по гейтам.** Профиль пишется, если
  `speech_ms >= min_speech_profile_ms` и `quality >= quality_profile_min`, а
  модель кластера совпадает с `active_model` (или `active_model` ещё не задан
  и реестр пуст). Иначе человек создаётся без профиля, а UI объясняет, что
  голос не будет узнан.
- **Дополнительный профиль под существующего человека — вне задачи.**
  Сценарий «новый микрофон, сходство ниже 0.80» требует отдельного управления
  профилями и относится к TASK-017/TASK-018. В TASK-016 человек из поиска
  доступен только при наличии совместимого активного профиля.
- **Статусы меняются только по таблице `docs/speaker-identity.md` §6.**
  - `auto`, `needs_review`, `unknown`, `rejected` → `confirmed`
    (`assign_speaker`);
  - `needs_review`, `unknown`, `rejected` → `new`
    (`create_speaker_person`);
  - `needs_review` → `unknown` (`mark_speaker_unknown`);
  - `confirmed` и `new` — липкие: их не перезаписывает ручная связь;
  - `superseded` не редактируется;
  - отмена матча (`rejected`) и переход `auto` → `new` — TASK-018.
- **Имя подписывается отдельной командой.** `rename_speaker_person` меняет
  только `people.display_name` связанного человека и пишет `rename` в историю.
  Она не меняет статус кластера, поэтому `new` остаётся `new`, а `confirmed` —
  `confirmed`.
- **Ручные операции — в Rust `identity/manual.rs`.** Они читают настройки и
  профили, считают косинус, пишут кластер, человека, профиль и историю в одной
  транзакции. Причины те же, что в ADR 0002: эмбеддинги и SQLite не уходят во
  frontend, а частично применённых решений быть не должно. Tauri-команды —
  тонкий слой над сервисами, как в ADR 0006.
- **`meeting_speakers` получает `samples`.** Без него ручной профиль не может
  записать честное число сегментов центроида. Добавляется миграция v2
  `0002_speaker_samples.sql`; у старых строк значение `0`, восстановить его
  нельзя. `identity::registry` пишет `cluster.samples` при регистрации.
- **`mark_unknown` не пишет историю.** Так задано §11: `unknown` и
  «Пропустить» — отсутствие решения, а не действие; история появляется только
  после `match`/`new_person`.
- **Мутации возвращают свежий `MeetingDetail`.** Frontend не делает второй
  запрос и не ждёт polling. Worker не уведомляется: очередь и пайплайн не
  участвуют.
- **DTO без эмбеддингов и путей.** Новые поля — `id` кластера, `quality`,
  `margin`, кандидаты с именами, диапазон вырезки и `profileEligibility`.
  `embedding`, `audio_path`, SQL, URL ASR и ключи не сериализуются.
- **Новых зависимостей нет.** Используются существующие `serde`, `rusqlite`,
  `serde_json`, React, zustand и i18next.

## Объём работ

### 1. Миграция и модель БД

Создать `src-tauri/migrations/0002_speaker_samples.sql`:

```sql
-- Number of exclusive centroid segments behind a cluster.
-- Existing rows get 0: diarization did not persist this value in schema v1.
ALTER TABLE meeting_speakers
    ADD COLUMN samples INTEGER NOT NULL DEFAULT 0 CHECK (samples >= 0);
```

`src-tauri/src/db/migrations.rs`: зарегистрировать миграцию второй, поднять
версию схемы до 2, обновить тест идемпотентности.

`src-tauri/src/db/meeting_speakers.rs`:

- `NewMeetingSpeaker.samples: i64`, валидация `samples >= 0`;
- вставка `samples` в `INSERT`;
- `MeetingSpeaker.samples: i64` (доменная модель и redacted `Debug`);
- все `SELECT` и `cluster_from_row` читают новую колонку;
- `MeetingSpeakersRepo::get_by_label(conn, meeting_id, local_label)` —
  `SELECT ... WHERE meeting_id = ?1 AND local_label = ?2`, возвращает
  `Option<MeetingSpeaker>`.

`src-tauri/src/identity/registry.rs`: передавать `samples: cluster.samples` в
`NewMeetingSpeaker`.

Обновить существующие фикстуры и тесты: `src-tauri/src/db/mod.rs`,
`identity/tests.rs`, `commands/tests.rs` и другие места, где создаётся
`NewMeetingSpeaker`, плюс проверки `schema_version() == 1` → `2`.

### 2. Rust: `identity/manual.rs`

Создать `src-tauri/src/identity/manual.rs` (и `pub mod manual;` в `mod.rs`):

```rust
#[derive(Debug, Clone, PartialEq)]
pub struct PersonMatch {
    pub person_id: String,
    pub profile_id: String,
    pub score: f64,
}

pub fn search_people_for_cluster(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    query: &str,
    limit: usize,
) -> IdentityResult<Vec<PersonMatch>>;

pub fn assign_existing_person(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    person_id: &str,
    at: &str,
) -> IdentityResult<()>;

pub fn create_person_for_cluster(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    name: Option<&str>,
    at: &str,
) -> IdentityResult<()>;

pub fn rename_linked_person(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    name: &str,
    at: &str,
) -> IdentityResult<()>;

pub fn mark_unknown(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    at: &str,
) -> IdentityResult<()>;
```

Общее:

- валидировать `meeting_id`, `local_label` и `at`; ошибки без путей и PII;
- загружать кластер через `get_by_label`; отсутствие — `ClusterNotFound`;
- `superseded` не редактируется — `ClusterNotAssignable`;
- имя очищается от control-символов, trim, не длиннее 200 символов; пустое
  имя у создания означает `display_name = NULL`, пустое имя у переименования —
  `InvalidName`;
- все записи одной транзакцией `conn.transaction()`;
- оценки округлять `round6`, сравнивать по неокруглённым значениям;
- `Debug`/ошибки не содержат эмбеддингов и имён.

`search_people_for_cluster`:

1. Загрузить кластер и настройки `IdentitySettings`.
2. Если центроид нулевой (`SPK_UNKNOWN` без сегментов) — вернуть пустой список.
3. Взять `VoiceProfilesRepo::list_active_by_model(model, model_version, dim)`.
4. Сгруппировать профили по `person_id`, для каждого человека оставить лучший
   профиль по косинусу (tie-break: меньший `profile_id`).
5. Исключить людей с `deleted_at IS NOT NULL` и `merged_into IS NOT NULL`.
6. Если `query` непустой — оставить людей, у которых `display_name` или любой
   alias содержит `query` без учёта регистра.
7. Отсортировать по `score` убыванию, затем `person_id` возрастанию; вернуть
   не больше `limit` (вызывающий передаёт 20).
8. `score` — косинус, зажатый в `[0, 1]`, округлённый до 6 знаков.

`assign_existing_person`:

1. Разрешить статусы `auto`, `needs_review`, `unknown`, `rejected`.
   `confirmed`/`new` с тем же человеком — идемпотентный no-op; с другим
   человеком — `ClusterNotAssignable`; `superseded` — `ClusterNotAssignable`.
2. Проверить человека: существует, `deleted_at IS NULL`,
   `merged_into IS NULL`; иначе `PersonNotFound`/`PersonUnavailable`.
3. Найти лучший активный профиль этого человека той же тройки. Нет профиля —
   `ProfileUnavailable`.
4. Записать `SpeakerLinkUpdate`:
   `status = confirmed`, `link_source = user`, `person_id`, `profile_id`,
   `confidence = score`, `runner_up = NULL`, `margin = NULL`,
   `candidates = []`, `updated_at = at`.
5. Дописать историю `match`: actor `user`, `meeting_speaker_id`, `person_id`,
   payload `{ "person_id", "profile_id", "score", "source": "user" }`.
6. Не менять имя человека; для этого есть отдельная команда.

`create_person_for_cluster`:

1. Разрешить `needs_review`, `unknown`, `rejected`; иначе
   `ClusterNotAssignable`.
2. Создать `people` с `display_name` из очищенного имени (или `NULL`),
   `aliases = []`, `notes = NULL`, `color = NULL`.
3. Определить `active_model`: если он `None` и профилей нет — записать тройку
   кластера (как при первой регистрации); если профили есть, а модели нет —
   `ActiveModelMissing`.
4. Создать профиль, если модель кластера совпадает с `active_model` и
   `speech_ms >= min_speech_profile_ms` и
   `quality >= quality_profile_min`. Поля профиля: эмбеддинг кластера,
   `source_meeting_id`, `speech_ms`, `samples = cluster.samples`, `quality`,
   `status = active`, `rejected_at = NULL`.
5. Записать `SpeakerLinkUpdate`: `status = new`, `link_source = user`,
   `person_id`, `profile_id` (может быть `NULL`), `confidence/runner_up/margin =
   NULL`, `candidates = []`.
6. История: `new_person` (actor `user`, payload
   `{ "person_id", "source": "user" }`); если профиль создан — ещё
   `profile_create` (payload `{ "profile_id", "person_id", "speech_ms",
   "quality", "source": "user" }`).

`rename_linked_person`:

1. Кластер должен быть `auto`/`confirmed`/`new` с `person_id`; иначе
   `ClusterNotAssignable` или `PersonNotFound`.
2. Человек существует, не удалён и не merged; иначе `PersonUnavailable`.
3. Очистить имя (trim, control-символы, ≤ 200); пустое — `InvalidName`.
4. Если имя совпадает с текущим — no-op без истории.
5. `PeopleRepo::update` с существующими `aliases`/`notes`/`color` и новым
   `display_name`.
6. История `rename`: actor `user`, `meeting_speaker_id`, `person_id`, payload
   `{ "person_id", "old_name", "new_name" }` (по `renamePayload`).

`mark_unknown`:

1. Разрешить `needs_review`; `unknown` — идемпотентный no-op; остальные
   статусы — `ClusterNotAssignable`.
2. `SpeakerLinkUpdate`: `status = unknown`, `link_source = NULL`,
   `person_id/profile_id = NULL`, `confidence/runner_up/margin = NULL`,
   `candidates = []`.
3. Историю не писать.

`src-tauri/src/identity/error.rs`: добавить варианты `ClusterNotFound`,
`ClusterNotAssignable`, `PersonNotFound`, `PersonUnavailable`,
`ProfileUnavailable`, `InvalidName`. Сообщения без PII.

### 3. Tauri-команды, DTO и сервисы

Расширить `src-tauri/src/commands/dto.rs`:

```rust
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExcerptView {
    pub start_ms: i64,
    pub end_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileEligibility {
    Eligible,
    SpeechTooShort,
    QualityTooLow,
    ModelMismatch,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CandidateView {
    pub person_id: String,
    pub name: Option<String>,
    pub score: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SpeakerView {
    pub id: String,
    pub local_label: String,
    pub person_id: Option<String>,
    pub profile_id: Option<String>,
    pub name: Option<String>,
    pub status: SpeakerStatus,
    pub confidence: Option<f64>,
    pub margin: Option<f64>,
    pub quality: f64,
    pub speech_ms: i64,
    pub color: Option<String>,
    pub candidates: Vec<CandidateView>,
    pub excerpt: Option<ExcerptView>,
    pub profile_eligibility: ProfileEligibility,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PersonMatchView {
    pub person_id: String,
    pub name: Option<String>,
    pub color: Option<String>,
    pub score: f64,
}
```

Правила:

- `excerpt` — самый длинный turn; если он длиннее `EXCERPT_MAX_MS = 8_000`,
  окно центрируется внутри turn'а; границы не выходят за turn;
- `profile_eligibility` — `ModelMismatch`, если `active_model` задан и не
  совпадает с тройкой кластера; иначе `SpeechTooShort` при
  `speech_ms < min_speech_profile_ms`; иначе `QualityTooLow` при
  `quality < quality_profile_min`; иначе `Eligible`;
- `candidates` — из `candidates_json`, имя подставляется через `PeopleRepo`;
  эмбеддинги и профильные векторы не попадают в DTO;
- `margin` и `quality` — числа `0..1` или `null`;
- спикеры в `MeetingDetail` сортируются по первому turn'у, затем по
  `local_label`, чтобы порядок не зависел от порядка `ms_`-ID.

Сервисы в `src-tauri/src/commands/service.rs`:

```rust
pub fn assign_speaker(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    person_id: &str,
    now: &str,
) -> Result<MeetingDetail, UiError>;

pub fn create_speaker_person(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    name: Option<&str>,
    now: &str,
) -> Result<MeetingDetail, UiError>;

pub fn rename_speaker_person(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    name: &str,
    now: &str,
) -> Result<MeetingDetail, UiError>;

pub fn mark_speaker_unknown(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    now: &str,
) -> Result<MeetingDetail, UiError>;

pub fn search_people(
    db: &Database,
    meeting_id: &str,
    local_label: &str,
    query: &str,
) -> Result<Vec<PersonMatchView>, UiError>;
```

- мутации вызывают `identity::manual`, затем `meeting_detail` для свежего DTO;
- поиск вызывает `search_people_for_cluster(..., limit = 20)` и подставляет
  имена/цвета людей;
- `meeting_detail` вынести в приватный `build_meeting_detail(conn, meeting_id)`,
  чтобы мутации и чтение собирали DTO одинаково;
- в `meeting_detail` один раз читать `IdentitySettings` и `active_model` для
  `profile_eligibility`.

Tauri-команды в `commands/mod.rs`:

```text
assign_speaker(meetingId, localLabel, personId) -> MeetingDetail
create_speaker_person(meetingId, localLabel, name?) -> MeetingDetail
rename_speaker_person(meetingId, localLabel, name) -> MeetingDetail
mark_speaker_unknown(meetingId, localLabel) -> MeetingDetail
search_people(meetingId, localLabel, query) -> PersonMatchView[]
```

- команды только достают `Database` и вызывают сервис;
- `Worker::notify` не вызывается;
- `spawn_blocking` не нужен: операции короткие и работают только с SQLite.

`UiErrorCode`: добавить `SpeakerNotFound`, `SpeakerNotAssignable`,
`PersonNotFound`, `PersonUnavailable`, `VoiceProfileMissing`,
`IdentityNotReady`, `InvalidName` (`snake_case` в JSON: `speaker_not_found`,
`speaker_not_assignable`, `person_not_found`, `person_unavailable`,
`voice_profile_missing`, `identity_not_ready`, `invalid_name`).
Маппинг `IdentityError`:

- `ClusterNotFound` → `SpeakerNotFound`;
- `ClusterNotAssignable` → `SpeakerNotAssignable`;
- `PersonNotFound` → `PersonNotFound`;
- `PersonUnavailable` → `PersonUnavailable`;
- `ProfileUnavailable` → `VoiceProfileMissing`;
- `InvalidName` → `InvalidName`;
- `ActiveModelMissing` → `IdentityNotReady`;
- `Db` → `DatabaseError`;
- остальные — `InternalError`.

`MeetingNotFound` для неизвестной встречи сохраняется.

### 4. Frontend

`src/features/meetings/types.ts`:

- расширить `SpeakerView` полями `id`, `profileId`, `margin`, `quality`,
  `candidates`, `excerpt`, `profileEligibility`;
- добавить `ExcerptView`, `CandidateView`, `PersonMatchView`,
  `ProfileEligibility`;
- добавить новые коды в `uiErrorCodes`.

`src/features/meetings/api.ts`:

```ts
assignSpeaker(meetingId, localLabel, personId): Promise<MeetingDetail>
createSpeakerPerson(meetingId, localLabel, name: string | null): Promise<MeetingDetail>
renameSpeakerPerson(meetingId, localLabel, name: string): Promise<MeetingDetail>
markSpeakerUnknown(meetingId, localLabel): Promise<MeetingDetail>
searchPeople(meetingId, localLabel, query): Promise<PersonMatchView[]>
```

`src/features/meetings/useMeetingsStore.ts`:

- `speakerBusy: string | null` — `localLabel` выполняющейся операции;
- `assignSpeaker`, `createSpeakerPerson`, `renameSpeakerPerson`,
  `markSpeakerUnknown`: проверяют `selectedId`, ставят busy, вызывают API,
  проверяют, что выбранная встреча не сменилась, обновляют `detail`, очищают
  busy; ошибка — в общий `error` через `errorCodeFrom`;
- после мутации `loadMeetings` не обязателен: статус встречи не меняется;
- поиск остаётся локальным в компоненте: он зависит от строки запроса и не
  должен попадать в глобальный store.

Новые компоненты в `src/features/meetings/`:

```text
SpeakerReview.tsx    секция проверки: список спикеров, подсказки, lock
SpeakerRow.tsx       карточка спикера: статус, вырезка, действия, имя
SpeakerSearch.tsx    поиск людей с debounce и защитой от устаревших ответов
NewPersonForm.tsx    имя и создание нового человека
```

Поведение:

- **Показ.** Секция видна, если в detail есть спикеры. `superseded` не
  показывается; `rejected` показывается только как «Матч отклонён» без
  действий.
- **Статусы.**
  - `auto`: «Похоже на X · 91%», кнопка «Подтвердить» (assign текущего
    человека), поле имени (rename), при желании — смена на другого
    существующего человека через поиск.
  - `needs_review`: кандидаты «Это X · 91%», поиск, «Новый человек»,
    «Не знаю», «Пропустить».
  - `unknown`: «Неизвестный спикер», поиск и «Новый человек».
  - `confirmed`: «Подтверждено: X», поле имени.
  - `new`: «Новый человек: X» или «Без имени», поле имени.
  - `rejected`: «Матч отклонён», read-only.
- **Имя.** Поле «Имя» показывается для `auto`/`confirmed`/`new`; сохранение
  вызывает `renameSpeakerPerson`, не меняя статус. Пустое значение не
  отправляется. Для `needs_review`/`unknown` имя вводится только в форме
  нового человека.
- **Поиск.** Запрос запускается при длине ≥ 2 символов, debounce 250 мс;
  устаревшие ответы игнорируются по токену. Результат: имя или `spk_XXXX`,
  score в процентах. Клик вызывает `assignSpeaker`.
- **Новый человек.** Имя необязательно. Под формой показывается подсказка по
  `profileEligibility`: «Голосовой профиль будет создан», «Речь короче 30 с —
  профиль не создастся», «Качество ниже порога — профиль не создастся»,
  «Другая модель эмбеддингов — профиль не создастся». Подсказка не блокирует
  создание.
- **Вырезка.** Кнопка «Прослушать» у каждого спикера; при отсутствии аудио
  (`audioUrl === null`) кнопка disabled и показывается «Аудио удалено —
  вырезка недоступна». Проигрывание вырезки не мешает клику по реплике:
  клик по реплике сбрасывает конец вырезки и играет дальше.
- **Блокировка.** Пока job в `pending` или `running`, действия спикеров
  disabled с подсказкой «Дождитесь завершения обработки». `failed` с
  `next_retry_at` не блокирует: связи уже зарегистрированы, повторный прогон
  не перезаписывает их.
- **Busy.** На время операции кнопки строки disabled; повторный клик не
  отправляет второй запрос.
- **Доступность.** Кнопки — настоящие `<button>`, у статусов есть текст, у
  вырезки — `aria-label` с временем; все строки из i18n; фокус видим.

`MeetingDetail.tsx`:

- добавить состояние `clipEndMs: number | null` (с привязкой к `meetingId`);
- `playExcerpt(startMs, endMs)` ставит `currentTime`, `clipEndMs`, вызывает
  `play()`;
- в `onTimeUpdate` при `clipEndMs !== null && positionMs >= clipEndMs`
  вызывать `audio.pause()`, сбрасывать `clipEndMs`; погрешность ~250 мс от
  `timeupdate` допустима;
- клик по реплике сбрасывает `clipEndMs` и играет обычным образом;
- при смене встречи или `audioUrl` сбрасывать `clipEndMs`;
- вставить `<SpeakerReview ... />` перед секцией транскрипта, передать
  `audioAvailable`, `busyLabel`, обработчики и `onPlayExcerpt`.

### 5. i18n

Добавить одинаковый набор ключей в `src/i18n/locales/ru.json` и `en.json`:

- `speakerReview.*`: заголовок, подсказка, «длительность речи», «качество»,
  «кандидаты», «подтвердить», «это X», «изменить», «найти человека», «новый
  человек», «имя», «создать», «без имени», «не знаю», «пропустить»,
  «подтверждено», «новый человек создан», «профиль создан», «профиль не
  создан» и причины, «матч отклонён», «неизвестный спикер», «прослушать
  вырезку», «аудио удалено», «дождитесь обработки», «нет результатов»;
- `errors.*`: новые коды `speaker_not_found`, `speaker_not_assignable`,
  `person_not_found`, `person_unavailable`, `voice_profile_missing`,
  `identity_not_ready`, `invalid_name`;
- `status.*` уже покрывает статусы спикеров.

`npm run i18n:check` должен проходить; хардкода строк в компонентах нет.

### 6. Тесты

Rust (`identity/manual.rs`, `commands/tests.rs`, `db/`):

- миграция v1 → v2: `schema_version() == 2`, повторный `apply` идемпотентен,
  у старых кластеров `samples = 0`;
- `register_diarization` пишет `samples` из `Cluster`;
- `assign_existing_person` переводит `needs_review` в `confirmed`, ставит
  `link_source = user`, профиль и `confidence`, пишет `match`;
- `assign_existing_person` из `auto` подтверждает того же человека;
- `assign_existing_person` для человека без совместимого профиля —
  `ProfileUnavailable`, кластер не меняется;
- `assign_existing_person` для удалённого/merged человека — `PersonUnavailable`;
- `create_person_for_cluster` при 120 с и quality 0.9 создаёт человека,
  активный профиль с `samples` и историю `new_person` + `profile_create`;
- `create_person_for_cluster` при 20 с или quality 0.5 создаёт человека без
  профиля и только `new_person`;
- создание нового человека с пустым именем даёт `display_name = NULL`; с
  control-символами — очищенное имя;
- `rename_linked_person` меняет только имя, сохраняет `aliases`/`notes`/`color`,
  пишет `rename` и не меняет статус;
- `mark_unknown` из `needs_review` очищает кандидатов и скоринги, историю не
  пишет; повторный — no-op; из `auto` — `SpeakerNotAssignable`;
- `search_people_for_cluster` исключает людей без совместимого активного
  профиля, deleted/merged, фильтрует по имени и алиасам, сортирует по score;
- `search_people_for_cluster` на нулевом центроиде возвращает пустой список;
- DTO: `SpeakerView` содержит кандидатов с именами и вырезку, но не содержит
  `embedding`, `audio_path` и профильных векторов;
- `excerpt` не выходит за turn и не длиннее 8 секунд;
- `UiError` сериализуется только с `code`; новые коды покрыты маппингом;
- мутация не меняет `meetings.status`, `jobs`, `segments` и не требует
  worker'а;
- повторный прогон пайплайна после ручной связи не перезаписывает кластер
  (queue пропускает matching, если кластеры уже есть).

Frontend (Vitest + Testing Library, mock `invoke` и `HTMLMediaElement`):

- секция показывает статусы, качество, длительность и кандидатов;
- «Подтвердить» вызывает `assign_speaker` и обновляет detail;
- клик по кандидату вызывает `assign_speaker` с его `personId`;
- поиск ≥ 2 символов вызывает `search_people`, устаревший ответ игнорируется,
  выбор результата отправляет `assign_speaker`;
- форма нового человека вызывает `create_speaker_person` с именем и без него;
- `profileEligibility` показывает правильную подсказку;
- переименование вызывает `rename_speaker_person` и не меняет статус;
- «Не знаю» вызывает `mark_speaker_unknown`; «Пропустить» не вызывает API;
- при активном job действия disabled; при `failed` с retry — доступны;
- вырезка ставит `currentTime`, запускает `play`, а на `timeupdate` за
  `end_ms` вызывает `pause`;
- клик по реплике сбрасывает вырезку и играет дальше;
- без аудио кнопка вырезки disabled, транскрипт остаётся;
- ошибки отображаются локализованно; новые коды есть в RU/EN;
- `App.test.tsx` и `MeetingsScreen.test.tsx` обновлены под новый DTO.

### 7. Документы

- `docs/adr/0007-speaker-review-in-rust.md` — почему ручные связи и профиль
  создаются в Rust, почему вырезка — диапазон, почему подтверждение ограничено
  совместимым профилем, почему имя меняется отдельной командой, почему
  unmatch/merge/split остаются TASK-018;
- `PROJECT.md` §3 (сценарий проверки), §4 (identity/manual, команды), §5
  (`samples`, DTO, lack of leaks), §6 (ручные решения, профиль, вырезка), §7
  (приватность), §9 (статус, следующая задача), §14 (журнал решений);
- `docs/speaker-identity.md` §2.1 (`samples` в `meeting_speakers`), §5.3–5.4
  (что реализовано вручную), §11 (экран и действия), §14 (приватность);
- `docs/core-identity.md` — примечание, что `assign`/`new`/`rename`/`unknown`
  реализованы в Rust `identity/manual.rs`, а `merge`/`split`/`unmatch` —
  TASK-018;
- README EN/RU — что уже работает: проверка спикеров, вырезка, подпись,
  создание человека и профиля;
- `CHANGELOG.md` — запись в `Unreleased`;
- `AGENTS.md` — TASK-016 DONE, следующая TASK-017, ссылка на это задание;
- этот файл — статус, результат, проверки, handoff.

## Вне объёма

- Отмена матча (`unmatch`, `rejected`) и merge/split кластеров — TASK-018.
- Слияние людей, алиасы, заметки, цвета и полный справочник «Люди» —
  TASK-017.
- Дополнительный голосовой профиль под существующего человека, когда
  совместимого профиля нет; управление лимитом профилей — TASK-017/TASK-018.
- Экспорт `transcript.json` и Markdown — TASK-019.
- Онбординг, настройки порогов, выбор моделей и изменение
  `audio_retention_days` — TASK-020.
- Запись с микрофона, редактирование текста транскрипта, поиск по встречам,
  саммари, решения, задачи и LLM.
- Split после удаления аудио, пересчёт профилей при смене модели эмбеддингов.
- Новые Tauri-события/event bus: обновление остаётся polling'ом TASK-015.
- Реальные аудио, имена, PII, ключи, эмбеддинги, базы и абсолютные пути в git.

## Definition of Done

- [ ] Миграция v2 добавляет `meeting_speakers.samples`; старые БД
      открываются, повторное применение идемпотентно, регистрация пишет
      `samples`.
- [ ] `identity/manual` реализует поиск, подтверждение, создание нового
      человека, переименование и `unknown` в одной транзакции с историей.
- [ ] Новый человек при достаточной речи и качестве получает активный
      голосовой профиль; при короткой речи/низком качестве профиль не
      создаётся, и UI это объясняет.
- [ ] Подтверждение доступно только для совместимого активного профиля;
      score пересчитывается на сервере.
- [ ] Карточка показывает блок проверки спикеров со статусом, качеством,
      кандидатами и вырезкой; вырезка играет и останавливается на `end_ms`.
- [ ] Имя связанного человека можно сохранить без изменения статуса;
      `new` остаётся `new`, `confirmed` — `confirmed`.
- [ ] `needs_review` можно перевести в `unknown`; «Пропустить» не пишет
      историю; `confirmed`/`new` не перезаписываются ручной связью.
- [ ] При удалённом аудио вырезка недоступна, но проверка спикеров и
      транскрипт работают.
- [ ] DTO не содержат `embedding`, `audio_path`, SQL, URL и ключей;
      `UiError` содержит только код; asset protocol не расширяется.
- [ ] RU/EN покрывают все новые строки; `npm run i18n:check` проходит.
- [ ] Rust- и frontend-тесты покрывают миграцию, ручные операции, поиск,
      DTO, вырезку, блокировки и ошибки; реальные данные не нужны.
- [ ] `npm run ci`, `cargo fmt --check`, `cargo clippy -D warnings`,
      `cargo check`, `cargo test`, `npm run tauri build -- --no-bundle`
      проходят.
- [ ] `PROJECT.md`, `docs/speaker-identity.md`, `docs/core-identity.md`,
      ADR 0007, README EN/RU, CHANGELOG, `AGENTS.md` и результат задачи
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

- открыть существующую БД v1 и убедиться, что миграция v2 применилась,
  старые встречи и кластеры читаются, `samples` равен 0;
- на синтетической встрече с `needs_review` и кандидатом подтвердить матч:
  статус `confirmed`, история `match`, профиль не дублируется;
- создать нового человека с 120 с речи и quality ≥ 0.60: появляется `spk_`,
  `vp_` с `source_meeting_id`, `samples` и история `new_person` +
  `profile_create`;
- создать нового человека с 20 с речи: человек есть, профиля нет, подсказка
  объясняет причину;
- переименовать `new`-человека и убедиться, что статус остался `new`, а в
  истории появился `rename`;
- перевести `needs_review` в `unknown`: кандидаты очищены, история не выросла;
- прослушать вырезку: плеер перематывается и останавливается, клик по реплике
  снова играет обычным образом;
- удалить WAV и обнулить `audio_path` в тестовой БД: вырезка disabled,
  проверка и транскрипт доступны;
- проверить, что в ответах команд нет `embedding`, `audio_path`, URL ASR,
  ключей и абсолютных путей.

## Риски

| Риск | Митигация |
|---|---|
| Пользователь подтверждает неверного человека | показывается вырезка и score; подтверждение явное; отмена матча — TASK-018; ложный матч не создаёт новый профиль |
| Кандидат устарел между загрузкой и подтверждением | сервер заново выбирает профиль и считает score; `profileId`/score от клиента не используются |
| Дубли людей из-за «Нового человека» | поиск показывает похожих людей со score; автоматического merge нет; слияние — TASK-017 |
| Профиль создаётся с неверным `samples` | миграция v2 и запись `cluster.samples` при регистрации; старые строки явно `0` |
| Ручная связь конфликтует с пайплайном | очередь не перезапускает matching при существующих кластерах; UI блокирует действия на `pending`/`running`; SQLite-мьютекс и транзакции |
| Ошибка в середине ручной операции | кластер, человек, профиль и история пишутся одной транзакцией; при ошибке откат |
| Вырезка выходит за turn или играет слишком долго | окно ≤ 8 с, центрируется внутри turn'а, ограничивается `turn.end`; пауза на `timeupdate` |
| `timeupdate` редко обновляется | допускается перебег ~250 мс; вырезка остаётся короткой |
| Аудио удалено retention'ом | вырезка disabled, текст и проверка остаются; split и так недоступен |
| Имя/PII попадает в историю `rename` | история локальная и append-only; удаление человека очищает `people`, но история остаётся аудитом; это осознанно фиксируется в ADR 0007 |
| Новые коды ошибок не переведены | Rust-тест сериализации + `i18n:check` + frontend-тест каждого кода |
| Большой список людей в поиске | `limit = 20`, индекс `voice_profiles_model_idx`, фильтрация после загрузки активных профилей |
| Модель кластера не совпадает с `active_model` | профиль не создаётся, статус `new` без `profile_id`; UI показывает `ModelMismatch` |
| `active_model` отсутствует при непустом реестре | `create_speaker_person` возвращает `identity_not_ready`; поиск и подтверждение существующих профилей работают; восстановление модели — TASK-020 |
| Расхождение Rust/TS DTO | `camelCase`-сериализация, типы в `types.ts`, тесты на ключевые поля |
| Модели/ONNX/ASR требуются для тестов | ручные операции и DTO тестируются на in-memory SQLite и синтетических эмбеддингах; ASR/ONNX не нужны |

## Этапы выполнения

1. Миграция v2, `samples` в `meeting_speakers`, обновление репозитория,
   модели и тестов БД.
2. `identity/manual.rs`: поиск, assign, create, rename, unknown, ошибки,
   тесты на синтетических профилях.
3. DTO, сервисы, `UiError`, Tauri-команды и Rust-тесты команд.
4. Frontend: типы, API, store, `SpeakerReview`, `SpeakerRow`,
   `SpeakerSearch`, `NewPersonForm`, вырезка в `MeetingDetail`.
5. i18n, frontend-тесты, ручные проверки.
6. ADR 0007, PROJECT/README/CHANGELOG/AGENTS/identity-документы, полный CI,
   результат и коммит.

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md §3–§7/§9/§14, docs/speaker-identity.md
§2/§3/§4/§5/§6/§11/§14, docs/core-identity.md §3/§6/§9,
docs/adr/0002-identity-in-rust.md, docs/adr/0006-ui-commands-and-worker.md,
tasks/TASK-011-embeddings-registry-matching.md,
tasks/TASK-012-word-alignment.md,
tasks/TASK-014-retention-audio-cleanup.md,
tasks/TASK-015-meetings-list-worker.md и tasks/TASK-016-speaker-review.md.
Выполни TASK-016: экран проверки спикеров в карточке встречи. Добавь миграцию
v2 с meeting_speakers.samples, Rust-модуль identity/manual (поиск, подтверждение
существующего человека, создание нового человека с профилем по гейтам,
переименование и unknown), безопасные DTO и команды assign_speaker/
create_speaker_person/rename_speaker_person/mark_speaker_unknown/search_people,
блок проверки с вырезкой до 8 секунд через существующий плеер, кандидатов,
поиск людей, форму нового человека, RU/EN, тесты, ADR 0007 и документы.
Не добавляй unmatch, merge/split, людей/алиасы, экспорт, настройки моделей,
LLM, реальные данные, PII, секреты, облачные зависимости и абсолютные пути.
Не отдавай во frontend audio_path, эмбеддинги, SQL и ключи. Не расширяй
asset protocol. Работай этапами из файла задачи, после каждого этапа обновляй
«Состояние (handoff)» и коммить. Прогони npm run ci, cargo
fmt/clippy/check/test и сборку Tauri.
```

## Состояние (handoff) — DONE (2026-12-05)

Реализовано:

- миграция `0002_speaker_samples.sql` (`meeting_speakers.samples`), схема v2,
  `NewMeetingSpeaker.samples`, `MeetingSpeakersRepo::get_by_label`; регистрация
  диаризации пишет `Cluster.samples`;
- `identity/manual.rs`: поиск совместимых людей, подтверждение существующего
  (score пересчитывается сервером), создание человека с профилем по гейтам,
  переименование без смены статуса, `mark_unknown`; всё в одной транзакции,
  `superseded`/`confirmed`/`new` защищены контрактом статусов;
- DTO `ExcerptView`, `CandidateView`, `PersonMatchView`,
  `ProfileEligibility` и расширенный `SpeakerView`; сервисы и Tauri-команды
  `assign_speaker`, `create_speaker_person`, `rename_speaker_person`,
  `mark_speaker_unknown`, `search_people` возвращают свежий `MeetingDetail`;
- frontend: `SpeakerReview`, `SpeakerRow`, `SpeakerSearch`, `NewPersonForm`,
  `speakerBusy` в store, вырезка ≤ 8 с в существующем `<audio>`, блокировка на
  `pending`/`running`, RU/EN;
- ADR 0007, PROJECT/docs/speaker-identity/docs/core-identity, README EN/RU,
  CHANGELOG, AGENTS.

Проверки:

- `npm run ci` — зелёный (lint, typecheck, 27 frontend-тестов, i18n, build);
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo check --all-targets`, `cargo test --all-targets` — зелёные (228
  тестов, 1 игнорируемый);
- окружение для Rust-сборки: в контейнере нет dev-пакетов GTK/WebKit, поэтому
  проверки запускались с `DOCS_RS=1` и локальным `dbus-1.pc`; это не меняет
  код и не требуется на CI с системными зависимостями Tauri.

Handoff:

- TASK-017: справочник людей, алиасы/заметки/цвета, дополнительный профиль под
  существующего человека и merge людей;
- TASK-018: unmatch (`rejected`), merge/split кластеров;
- TASK-019: экспорт; TASK-020: настройки порогов и моделей.
- Открытых дефектов TASK-016 нет. `meeting_speakers.samples = 0` у строк v1 —
  ожидаемое ограничение миграции.
