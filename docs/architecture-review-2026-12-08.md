# Обзор архитектуры под deep modules — 2026-12-08

Статус: **исследование**, не рефакторинг. Продуктовый код, тесты и схема БД
в этой задаче не меняются.

Словарь: `GLOSSARY.md` для предметной области и скил
`.opencode/skills/codebase-design/` для архитектуры: **module**, **interface**,
**implementation**, **depth**, **seam**, **adapter**, **leverage**, **locality**.
Термин «граница» не используется: он перегружен bounded context'ом.

Метод:

1. Прочитать каждый модуль как **interface** (что обязан знать вызывающий) и
   **implementation** (что спрятано).
2. Применить **deletion test**: если удалить модуль, исчезнет ли сложность или
   она вернётся в N местах.
3. Проверить **seam**: один adapter — гипотетический seam, два — реальный.
4. Отранжировать по leverage × locality ÷ риск и предложить один tracer-bullet
   батч.

Ограничения из задачи соблюдены: 5–8 кандидатов, один выбранный, никаких
правок кода до подтверждения пользователя.

## Короткий вывод

Самый выгодный первый батч — **Распознавание речи (ASR)**: у модуля уже два
реальных adapter'а (локальный процесс Whisper и OpenAI-совместимый HTTP), но
выбор между ними протёк в `queue/pipeline.rs`, `runtime.rs` и
`settings/asr.rs`. Один **seam** `Transcriber` убирает ветвление из
**Пайплайна**, не меняет поведение и готовит `TASK-022d` (ASR по API) без
роста числа `Option`-полей в runtime.

Второй по приоритету — **Проверка спикеров** в Rust: семь операций и повторное
чтение `MeetingDetail` размазаны по `commands/service.rs`.
Третий — **слой IPC** во frontend: `invoke` и разбор `{ code }` дублируются по
фичам.

## Что уже глубокое и не является кандидатом

Чтобы отчёт не предлагал «переписать всё», эти модули прошли deletion test и
остаются как есть:

| Module | Interface | Почему глубокий |
|---|---|---|
| **Экспорт** (`export/`) | `build_export(db, meeting_id, exported_at)` + `write_export(directory, meeting_id, transcript, locale)` | Один снимок БД, проверка согласованности, JSON v1 и Markdown за двумя вызовами; тесты на in-memory SQLite. |
| **Выравнивание** (`align/`) | `align_transcription(&Transcription, &Diarization)` + `persist_alignment(db, meeting_id, &Alignment)` | Слова, turn'ы, tie-break, snap, сборка реплик и атомарная замена `segments` спрятаны; ADR 0003 сознательно фиксирует именно этот разрез. |
| **Диаризация** (`diarize/`) | `Diarizer::diarize(&Path) -> Diarization` | fbank, segmentation, эмбеддинги, AHC и gate за одним вызовом; пороги — в `config`, а не у вызывающих. |
| **Обработка** (`queue/`) | `PipelineExecutor` + `enqueue/run_next/cancel/recover_interrupted` | `PipelineExecutor` — реальный seam с двумя adapter'ами (production `LocalPipeline`, синтетический в тестах); переходы job'а и `meetings.status` в одной транзакции. |
| **Матчинг** (`identity/matching.rs`) | `match_cluster(cluster, profiles, settings, active_model)` | Чистая функция без БД; порядок проверок из `docs/core-identity.md` §3.2 в одном месте. |

Кандидаты ниже не отменяют эти решения; они уточняют интерфейсы соседних
модулей.

## Ранжирование

| # | Кандидат | Область | Leverage | Locality | Риск | Оценка |
|---|---|---|---|---|---|---|
| 1 | **Распознавание речи (ASR)** — один `Transcriber` | Rust `asr/`, `queue/pipeline.rs`, `runtime.rs` | высокий | высокий | низкий | 2–3 дня |
| 2 | **Проверка спикеров** — один `ReviewAction` | Rust `identity/manual.rs`, `identity/clusters.rs`, `commands/service.rs` | высокий | высокий | средний | 3–4 дня |
| 3 | **Слой IPC** — `src/lib/ipc.ts` и общий контракт DTO | frontend `features/*/api.ts`, `types.ts` | высокий | средний | низкий | 2–3 дня |
| 4 | **Реестр** — полный `PersonRecord` за одним вызовом | Rust `identity/people.rs`, `db/`, `commands/service.rs` | высокий | высокий | высокий сейчас (UX-016) | 3–5 дней |
| 5 | **Настройки** — `SettingsService` и один runtime-порт | Rust `settings/`, `runtime.rs`, `commands/service.rs` | средний | высокий | средний | 2–3 дня |
| 6 | **Проверка спикеров во frontend** — `useSpeakerReview` | frontend `useMeetingsStore.ts`, `SpeakerReview.tsx`, `SpeakerRow.tsx` | средний | высокий | средний | 3–4 дня |
| 7 | **Граница транзакций `db`** — спрятать `Connection` | Rust `db/mod.rs` и все репозитории | средний | высокий | высокий | 5+ дней |

Ранжирование — не очередь работ: первый батч выбирается отдельно и малым
размером. Кандидаты 4–7 могут подождать.

---

## 1. Распознавание речи (ASR) — один `Transcriber`

**Имя по `GLOSSARY.md`:** Распознавание речи (ASR); результат — `Transcription`,
провенанс — `asr_provider` / `asr_model`.

**Файлы:**

- `src-tauri/src/asr/client.rs` — `AsrClient` (HTTP, `async fn transcribe`);
- `src-tauri/src/asr/local.rs` — `LocalAsrClient` (`fn transcribe`), внутренний
  seam `WhisperRunner`, `ProcessRunner`;
- `src-tauri/src/asr/mod.rs`, `asr/config.rs`, `asr/probe.rs`;
- `src-tauri/src/queue/pipeline.rs` — `LocalPipeline::transcribe` ветвится между
  двумя клиентами;
- `src-tauri/src/runtime.rs` — `RuntimeState { asr, local_asr, … }`,
  `RuntimeSnapshot`, `replace_asr_bundle`;
- `src-tauri/src/settings/asr.rs` — `build_client`, `build_local_client`;
- `src-tauri/src/commands/service.rs` — `runtime_status`.

**Текущий interface.** Вызывающий обязан знать, какой провайдер настроен, и
вызывать разные методы:

```rust
// queue/pipeline.rs, строки 64–88
fn transcribe(&self, meeting: &Meeting, audio: &Path) -> Result<Transcription, PipelineError> {
    if let Some(client) = self.local_asr {
        return client.transcribe(audio, meeting.language.as_deref()).map_err(Into::into);
    }
    let client = self.asr.ok_or(PipelineError::AsrNotConfigured)?;
    let future = client.transcribe(audio, meeting.language.as_deref());
    // scoped thread + block_on
}
```

Один `interface` разъезжается на три факта: синхронный/асинхронный вызов,
`Option`-поле в runtime и мостик `block_on` внутри Пайплайна. `probe` и
`cancel` — отдельные поверхности.

**Эскиз желаемого interface.**

```rust
// asr/transcriber.rs
pub trait Transcriber: Send + Sync {
    fn transcribe(&self, audio: &Path, language: Option<&str>)
        -> AsrResult<Transcription>;
    /// Отмена локального процесса; для HTTP-адаптера — no-op.
    fn cancel(&self) {}
}

pub struct LocalWhisper { /* LocalAsrClient + WhisperRunner */ }
pub struct OpenAiCompatible { /* AsrClient + runtime handle */ }
```

`LocalPipeline::new(asr: Option<&dyn Transcriber>, diarizer: Option<&Diarizer>)`.
`RuntimeState` хранит один `asr: Option<Arc<dyn Transcriber>>` и один
`asr_error`; `Runtime::replace_asr` принимает готовый adapter.
`AsrProbe` остаётся отдельным модулем: probe — metadata-only и не входит в
`Transcriber`.

**Где проходит seam.** Внешний seam — `Transcriber::transcribe` внутри `asr/`.
Внутренние seam'ы — `WhisperRunner` (fake процесса) и HTTP-клиент — остаются
приватными для adapter'ов. Внешний seam очереди `PipelineExecutor` не
расширяется: `LocalPipeline` просто получает один `Transcriber`. Тип
зависимости — local-substitutable для процесса и true external для
OpenAI-совместимого endpoint; в обоих случаях тест подставляет fake
`Transcriber`, без порта в `commands`.

**Leverage.** Один вызов в Пайплайне и один в runtime вместо ветвления в трёх
местах. Новый провайдер `TASK-022d` добавляет один adapter и не трогает
`queue/pipeline.rs` и `runtime.rs`.

**Locality.** Компенсация ведущей тишины, разбор JSON, таймауты, отмена и
маппинг ошибок живут в adapter'ах за одним контрактом, а не в
`LocalPipeline::transcribe`.

**Deletion test.** Удалить `Transcriber` — ветвление вернётся в
`LocalPipeline`, `Runtime`, `settings/asr.rs` и тесты; различия двух
провайдеров снова размажутся по четырём модулям. Модуль зарабатывает своё
место.

**Риск.** Низкий: поведение не меняется. Главное — перенести `block_on` в
HTTP-adapter и не допустить вложенного runtime; сохранить семантику
`cancel`/`timeout`/`leading_silence_ms`; ADR 0013 фиксирует локальный движок,
но не запрещает trait. `Runtime::replace_asr_bundle` и `cancel_local_asr`
нужно переписать на trait-объект, не потеряв статусные коды `RuntimeIssue`.

**Оценка.** 2–3 дня.

**Затронутые тесты и ADR.** `asr/tests.rs`, `queue/tests.rs` (синтетический
`PipelineExecutor`), `runtime.rs` unit-тесты, `commands/tests.rs`
(`runtime_status`), `real_engine_smoke` (`#[ignore]`). ADR 0004
(`PipelineExecutor`), 0011 (runtime и настройки), 0013 (локальный движок).
Конфликта нет; addendum не требуется, если не менять текст ADR.

---

## 2. Проверка спикеров — один `ReviewAction`

**Имя по `GLOSSARY.md`:** Проверка спикеров (`Review`); действующие лица —
**Кластер** и **Человек**.

**Файлы:**

- `src-tauri/src/identity/manual.rs` — `search_people_for_cluster`,
  `assign_existing_person`, `create_person_for_cluster`,
  `rename_linked_person`, `mark_unknown`;
- `src-tauri/src/identity/clusters.rs` — `merge_clusters`, `prepare_split`,
  `apply_split`, `unmatch_cluster`;
- `src-tauri/src/commands/service.rs`, строки 79–230 — семь обёрток, каждая
  после мутации заново собирает `MeetingDetail`;
- `src-tauri/src/commands/dto.rs` — `ClusterEditResult`, `MeetingDetail`,
  `SpeakerView`.

**Текущий interface.** Семь свободных функций с почти одинаковой сигнатурой:

```rust
assign_speaker(db, meeting_id, local_label, person_id, now) -> MeetingDetail
create_speaker_person(db, meeting_id, local_label, name, now) -> MeetingDetail
rename_speaker_person(db, meeting_id, local_label, name, now) -> MeetingDetail
mark_speaker_unknown(db, meeting_id, local_label, now) -> MeetingDetail
merge_speakers(db, meeting_id, local_labels, now) -> ClusterEditResult
split_speaker(db, meeting_id, local_label, ranges, now) -> ClusterEditResult
unmatch_speaker(db, meeting_id, local_label, now) -> MeetingDetail
```

Вызывающий должен знать, какая операция допустима при каком статусе
**Кластера**, и что после каждой нужно перечитать карточку. Повторное
`meeting_detail(db, meeting_id)` встречается в четырёх обёртках почти подряд.

**Эскиз желаемого interface.**

```rust
pub enum ReviewAction {
    Assign { local_label: String, person_id: String },
    Create { local_label: String, name: Option<String> },
    Rename { local_label: String, name: String },
    MarkUnknown { local_label: String },
    Merge { local_labels: Vec<String> },
    Split { local_label: String, ranges: Vec<TimeRange> },
    Unmatch { local_label: String },
}

pub struct ReviewOutcome {
    pub detail: MeetingDetail,       // свежая карточка, как в ADR 0007
    pub notice: ReviewNotice,        // merge/split/unmatch/profile
}

pub fn review_meeting(
    db: &Database,
    runtime: &Runtime,
    meeting_id: &str,
    action: ReviewAction,
    now: &str,
) -> Result<ReviewOutcome, UiError>;
```

Внутри `ReviewAction` маршрутизируется в `manual`/`clusters`; `prepare_split`
и `apply_split` остаются двумя фазами, потому что второй фазе нужны
эмбеддинги из аудио. Tauri-слой становится одним вызовом на действие, а не
семью.

**Где проходит seam.** Внешний seam — `review_meeting` в `commands/service.rs`
(или новый `commands/review.rs`), поверх существующего `Database` с
in-memory adapter'ом. Транзакции и аудит остаются в `identity`; новых trait'ов
не нужно. `MeetingDetail` остаётся DTO-контрактом с WebView.

**Leverage.** Семь обёрток и семь Tauri-команд сжимаются до одного входа;
новая операция Проверки спикеров — вариант enum плюс внутренняя функция.
Frontend уже получает `MeetingDetail`, контракт не меняется.

**Locality.** Предусловия по статусам (`auto`/`confirmed`/`new`/
`needs_review`/`unknown`), запрет правок при активной **Обработке** и правило
«мутация возвращает свежую карточку» (ADR 0007) собираются в одном модуле.

**Deletion test.** Удалить `review_meeting` — повторное чтение карточки,
маппинг ошибок и проверки статусов вернутся в каждую Tauri-команду;
`commands/tests.rs` начнёт дублировать сценарии. Модуль зарабатывает место.

**Риск.** Средний: ADR 0007 и 0009 фиксируют поведение каждой операции и
коды ошибок; enum не должен их менять. `split` по-прежнему требует runtime и
`embed_ranges`, поэтому `Runtime` попадает в сигнатуру, а не прячется.
Frontend-тесты ожидают точную форму `MeetingDetail`.

**Оценка.** 3–4 дня.

**Затронутые тесты и ADR.** `identity/tests.rs` (операции и транзакции),
`commands/tests.rs` (7 сценариев + ошибки), `MeetingsScreen.test.tsx`
(диалоги и уведомления). ADR 0006 (тонкие команды и DTO), 0007
(`manual`), 0009 (`clusters`). Конфликта нет: `manual`/`clusters` остаются
implementation.

---

## 3. Слой IPC — `src/lib/ipc.ts` и общий контракт DTO

**Имя по `GLOSSARY.md`:** прямого термина нет; это adapter между WebView и
Tauri-командами. В отчёте называется «Слой IPC», чтобы не путать с
**Матчингом** и **Проверкой спикеров**.

**Файлы:**

- `src/features/meetings/api.ts` (223 строки) — 21 обёртка `invoke`,
  `convertFileSrc`, drag-and-drop;
- `src/features/people/api.ts`, `src/features/settings/api.ts`,
  `src/features/updates/api.ts` — ещё три набора обёрток;
- `src/features/meetings/types.ts` — `errorCodeFrom`, `isUiErrorCode`,
  `UiErrorCode`, `ErrorCode`; `src/features/people/types.ts` реэкспортирует их
  из meetings, как и settings;
- `src/features/*/types.ts` — DTO каждой фичи.

**Текущий interface.** Каждая фича сама знает имя команды, форму аргументов и
тип ответа; разбор `{ code }` живёт в `meetings/types.ts`, хотя им пользуются
people и settings. Чтобы добавить команду, нужно согласовать `docs/commands.md`,
`api.ts`, `types.ts` и тест-мок `@tauri-apps/api/core`.

**Эскиз желаемого interface.**

```ts
// src/lib/ipc.ts
export type CommandArgs = {
  list_meetings: undefined;
  get_meeting: { meetingId: string };
  assign_speaker: { meetingId: string; localLabel: string; personId: string };
  // … карта команд, одна на весь frontend
};

export function call<K extends keyof CommandArgs>(
  command: K,
  args: CommandArgs[K],
): Promise<CommandResults[K]>;

export function toErrorCode(error: unknown): ErrorCode;
```

`src/features/*/api.ts` остаются тонкими предметными фасадами (или исчезают
там, где обёртка ничего не добавляет). Правило `src/AGENTS.md` «`invoke`
только из `features/*/api.ts`» сохраняется: `ipc.ts` — implementation
адаптера, а не новый прямой вход для компонентов.

**Где проходит seam.** Внешний seam — `call` в `src/lib/ipc.ts`; adapter —
`invoke` из `@tauri-apps/api/core`. В тестах подменяется модуль
`@tauri-apps/api/core` (как сейчас в `MeetingsScreen.test.tsx`), а не
отдельный trait. DTO-типы становятся общей reference, но остаются
`camelCase`-контрактом из `docs/commands.md`.

**Leverage.** Один разбор ошибок, одно место для проверки запрещённых полей
(пути, эмбеддинги, ключи), одна карта команд на 4 фичи. Новая команда — одна
строка в карте, а не три файла.

**Locality.** Изменение формата ошибки или соглашения об аргументах
происходит в одном месте; `people/types.ts` перестаёт импортировать типы из
`meetings`.

**Deletion test.** Удалить `ipc.ts` — `invoke` и `errorCodeFrom` снова
расползутся по фичам; текущий `api.ts` уже тонкий, поэтому выигрыш не в
удалении файлов, а в **общем контракте** и едином разборе ошибок. Это
честная оценка: кандидат не «спасает» модуль от исчезновения, а убирает
дублирование контракта.

**Риск.** Низкий по поведению, средний по объёму: механическая правка всех
фич, тестов и импортов. `docs/commands.md` — источник истины по 41 команде;
карту команд лучше генерировать из него или сверять скриптом, иначе она
устареет. `src/AGENTS.md` придётся уточнить: `ipc.ts` — часть слоя API, а не
новый канал для компонентов.

**Оценка.** 2–3 дня.

**Затронутые тесты и ADR.** `MeetingsScreen.test.tsx` (1960 строк),
`PeopleScreen.test.tsx`, `SettingsScreen.test.tsx`, `updates/api.test.ts`,
`App.test.tsx`; моки `invoke` в `src/test/setup.ts`. ADR 0006 (тонкий
UI-слой, DTO и `{ code }`), `docs/commands.md`. Конфликт с ADR нет; есть
конфликт с буквой `src/AGENTS.md`, его надо оформить явной правкой правила.

---

## 4. Реестр — полный `PersonRecord` за одним вызовом

**Имя по `GLOSSARY.md`:** Реестр; сущности — **Человек**, **Голосовой
профиль**, **Кластер**.

**Файлы:**

- `src-tauri/src/identity/people.rs` — `search_people`, `get_person`,
  `update_person`, `merge_people`, `delete_person`, `add_profile_for_cluster`;
- `src-tauri/src/db/people.rs`, `db/profiles.rs`, `db/name_visibility.rs`,
  `db/history.rs`, `db/segments.rs`;
- `src-tauri/src/commands/service.rs`, строки 348–484 — `build_person_detail`
  и `clips_for_cluster`;
- `src-tauri/src/commands/dto.rs` — `PersonDetail`, `VoiceProfileView`,
  `PersonClusterView`, `ClipView`.

**Текущий interface.** `identity::get_person` возвращает
`PersonDetailData { person, profiles, appearances }`, а полную карточку
собирает `commands/service.rs`: для каждой встречи запрашивает
`NameVisibilityRepo::is_hidden`, `SegmentsRepo::list_by_meeting`, затем
выбирает до трёх вырезок по правилу «длинный текст, до 8 секунд». Вызывающий,
которому нужна готовая карточка, обязан знать четыре репозитория и правило
вырезок.

**Эскиз желаемого interface.**

```rust
pub struct PersonRecord {
    pub person: Person,
    pub profiles: Vec<VoiceProfile>,
    pub meetings: Vec<PersonAppearance>,
    pub hidden_meetings: usize,
    pub clips: Vec<PersonClip>,        // уже отобраны и ограничены
}

impl PeopleDirectory {
    pub fn list(&self, query: Option<&str>) -> IdentityResult<Vec<PersonSummary>>;
    pub fn get(&self, person_id: &str) -> IdentityResult<PersonRecord>;
    pub fn update(&self, person_id: &str, update: PersonUpdate) -> IdentityResult<PersonRecord>;
    pub fn merge(&self, target: &str, source: &str) -> IdentityResult<MergeSummary>;
    pub fn delete(&self, person_id: &str, at: &str) -> IdentityResult<DeleteSummary>;
}
```

`commands/service.rs` только переводит `PersonRecord` в `PersonDetail`;
`clips_for_cluster` и `NameVisibilityRepo` уходят за seam.

**Где проходит seam.** Внешний seam — `PeopleDirectory::get` в
`identity/people.rs` (или новый `identity/directory.rs`); adapter — `Database`
с in-memory SQLite. Новых trait'ов не нужно. Это продолжение ADR 0008, а не
новый слой.

**Leverage.** Один вызов вместо пяти репозиториев; UI и Tauri-команды
получают одну и ту же карточку. Правило вырезок перестаёт быть деталью
`commands/service.rs`.

**Locality.** Семантика удаления **Человека** (UX-016: имена, профили и
скрытие), видимость имени по встрече и лимит профилей собираются в Реестре.
Сейчас удаление/видимость размазаны между `identity/people.rs`,
`db/name_visibility.rs` и `commands/service.rs`.

**Deletion test.** Удалить `PersonRecord` — сборка карточки вернётся в
`commands/service.rs`, и каждый новый потребитель (например, MCP в
`TASK-022e`) начнёт повторять запросы к репозиториям. Модуль зарабатывает
место.

**Риск.** Сейчас высокий: `UX-016` (P0) активно меняет удаление записи и
спикеров; переносить ту же логику параллельно — конфликт. Лучше брать после
UX-016 и не менять формат экспорта и `transcript.json`. `identity/tests.rs`
большой (1718 строк) и уже покрывает часть поведения.

**Оценка.** 3–5 дней, после UX-016.

**Затронутые тесты и ADR.** `identity/tests.rs`, `commands/tests.rs`,
`PeopleScreen.test.tsx`, `SettingsScreen.test.tsx` (миграция модели и
профили). ADR 0008 (справочник в Rust), 0006 (DTO). Конфликта нет; ADR 0008
усиливается, а не переписывается.

---

## 5. Настройки — `SettingsService` и один runtime-порт

**Имя по `GLOSSARY.md`:** прямого термина нет; область — **Активная модель**,
**Локальный режим** и настройки **Распознавания речи**. В отчёте —
«Настройки».

**Файлы:**

- `src-tauri/src/settings/mod.rs` — `AppSettings`, `save_asr`, `set_consent`,
  `load_asr`, `build_current_asr`, `save_retention`, `save_identity`,
  `complete_onboarding`, `load_retention`;
- `src-tauri/src/settings/asr.rs`, `settings/models.rs`,
  `settings/models_download.rs`, `settings/secret.rs`;
- `src-tauri/src/runtime.rs` — `Runtime::build`, `replace_asr_bundle`,
  `replace_asr_state`, `replace_diarizer`;
- `src-tauri/src/commands/service.rs` — `settings_view`,
  `save_asr_settings`, `save_retention_settings`, `save_identity_settings`,
  `migrate_embedding_model` и ещё около десяти обёрток.

**Текущий interface.** `AppSettings` — снимок; дальше около десяти свободных
функций плюс `Runtime`. Порядок «прочитать БД → env-fallback → keychain →
собрать клиент → заменить runtime → записать БД» знает `commands/service.rs`,
а не `settings`. `save_asr` уже пытается держать порядок, но обёртки
дублируют ветки локального/удалённого режима.

**Эскиз желаемого interface.**

```rust
pub struct SettingsService<'a> {
    db: &'a Database,
    env: &'a EnvSettings,
    secrets: &'a dyn SecretStore,       // два adapter'а: keychain и in-memory
    runtime: &'a Runtime,
}

impl SettingsService<'_> {
    pub fn load(&self) -> SettingsResult<AppSettings>;
    pub fn save_asr(&self, input: AsrSettingsInput) -> SettingsResult<AppSettings>;
    pub fn save_retention(&self, days: u32) -> SettingsResult<u32>;
    pub fn save_identity(&self, input: IdentitySettingsInput) -> SettingsResult<AppSettings>;
    pub fn complete_onboarding(&self, completed: bool) -> SettingsResult<bool>;
}
```

`Runtime` остаётся управляемым снаружи (он нужен worker'у и командам), но
сборка и замена adapter'а прячутся за сервисом. `SecretStore` — уже реальный
seam (keychain + in-memory), его не надо переизобретать.

**Где проходит seam.** Внешний seam — `SettingsService::save_asr` и
`load`; `Runtime` — adapter, который можно заменить в тестах на no-op.
Зависимости: БД — local-substitutable, keychain — true external (in-memory
fake), runtime — in-process.

**Leverage.** Около двенадцати Tauri-обёрток сжимаются до вызовов сервиса;
новая настройка — один метод. `SettingsView` остаётся DTO.

**Locality.** Приоритет «БД побеждает env», consent удалённого ASR, миграция
**Активной модели** и порядок замены runtime (ADR 0011) живут в одном модуле.

**Deletion test.** Удалить `SettingsService` — порядок «собрать новый клиент,
заменить runtime, записать БД» и consent снова расползутся по командам;
`save_asr` уже содержит эту сложность, поэтому deletion test показывает:
модуль **почти есть**, но его interface разрезан между `settings` и
`commands/service.rs`. Кандидат — собрать его, а не создать с нуля.

**Риск.** Средний: `Runtime` держит `RwLock` и pipeline-lock; ошибка порядка
может оставить старый клиент при новых настройках. Keychain может быть
недоступен (Linux без secret service); env-fallback нужен для разработки.
Тесты не должны ходить в настоящий keychain.

**Оценка.** 2–3 дня.

**Затронутые тесты и ADR.** `settings/tests.rs` (328 строк, in-memory
`SecretStore`), `commands/tests.rs`, `SettingsScreen.test.tsx` (926 строк),
`AsrForm`, `LocalWhisperSection`. ADR 0011, 0006. Конфликта нет.

---

## 6. Проверка спикеров во frontend — `useSpeakerReview`

**Имя по `GLOSSARY.md`:** Проверка спикеров (`Review`).

**Файлы:**

- `src/features/meetings/useMeetingsStore.ts` (486 строк, ~20 действий);
- `src/features/meetings/MeetingDetail.tsx` (448 строк);
- `src/features/meetings/SpeakerReview.tsx` (242 строки, 15 props);
- `src/features/meetings/SpeakerRow.tsx` (433 строки, 16 props);
- `MergeSpeakersDialog`, `SplitSpeakerDialog`, `UnmatchSpeakerDialog`,
  `SpeakerSelection`, `NewPersonForm`, `SpeakerSearch`, `OtherVoicesRow`.

**Текущий interface.** `SpeakerReview` получает `meetingId`, массив
`SpeakerView`, флаги аудио/диаризатора, `busyLabel`, `blocked` и восемь
колбэков. `SpeakerRow` получает ещё `selected`, `onSelect` и девять
колбэков. `MeetingDetail` вытаскивает из стора 20+ селекторов и прокидывает
их вниз. Правила «какой статус что разрешает» (`canRename`, `canSearch`,
`canCreate`, `canUnmatch`, `canSplit`) зашиты в `SpeakerRow` и дублируют
состояния из `identity`.

**Эскиз желаемого interface.**

```ts
// useSpeakerReview.ts
export interface SpeakerReviewApi {
  selected: string[];
  toggle: (localLabel: string, checked: boolean) => void;
  dialog: "merge" | "split" | "unmatch" | null;
  target: SpeakerView | null;
  notice: "merge" | "split" | "unmatch" | null;
  busy: boolean;
  openMerge: () => void;
  openSplit: (localLabel: string) => void;
  openUnmatch: (localLabel: string) => void;
  confirmMerge: () => Promise<boolean>;
  confirmSplit: (ranges: TimeRangeInput[]) => Promise<boolean>;
  confirmUnmatch: () => Promise<boolean>;
}

export function useSpeakerReview(meetingId: string): SpeakerReviewApi;
```

`SpeakerReview` остаётся презентационным: получает `speakers`,
`audioAvailable`, `diarizerConfigured`, `blocked` и `review`.
`SpeakerRow` получает только `speaker`, `selected`, `busy`, `blocked` и
`review`.

**Где проходит seam.** Внешний seam — hook `useSpeakerReview`; adapter —
`useMeetingsStore` и `api.ts`. Тесты рендерят `SpeakerReview` с фейковым
`review`, без Tauri. Правила статусов остаются производными от
`SpeakerView`; бизнес-решение — по-прежнему в Rust (ADR 0007), UI только
показывает доступные действия.

**Leverage.** Один интерфейс Проверки вместо 15 props; компонент-ряд
становится презентационным, диалоги и уведомления перестают быть заботой
`MeetingDetail`.

**Locality.** Состояние выбора, диалогов и уведомлений, а также правила
доступности действий сосредоточены в одном hook'е.

**Deletion test.** Удалить hook — восемь колбэков, выбор, диалоги и notice
вернутся в `MeetingDetail`, `SpeakerReview` и `SpeakerRow`; добавление
действия снова потребует правки трёх компонентов. Модуль зарабатывает место.

**Риск.** Средний: React-состояние легко сломать, `MeetingsScreen.test.tsx`
почти 2000 строк и проверяет диалоги. Нельзя переносить бизнес-правила
статусов во frontend: только отображение возможностей.

**Оценка.** 3–4 дня.

**Затронутые тесты и ADR.** `MeetingsScreen.test.tsx`, `src/test/setup.ts`,
возможно `SpeakerReview`-тесты. ADR 0006 (UI-слой), 0007 (решения в Rust).
Конфликта нет.

---

## 7. Граница транзакций `db` — спрятать `Connection`

**Имя по `GLOSSARY.md`:** прямого термина нет; это слой хранения **Реестра**,
**Встречи**, **Кластера** и **Реплики**. В отчёте — «граница транзакций `db`».

**Файлы:**

- `src-tauri/src/db/mod.rs` — `Database { conn: Mutex<Connection> }`,
  `with_conn(|conn| ...)`, `open_in_memory`;
- 13 репозиториев: `meetings.rs`, `people.rs`, `profiles.rs`,
  `meeting_speakers.rs`, `segments.rs`, `jobs.rs`, `history.rs`,
  `name_visibility.rs`, `settings.rs`, `codec.rs`, `ids.rs`, `migrations.rs`,
  `models.rs`;
- все вызывающие в `identity/`, `commands/`, `queue/`, `export/`, `retention/`.

**Текущий interface.** `Database::with_conn` отдаёт `&mut rusqlite::Connection`
любому вызывающему. Репозитории прячут SQL, но граница транзакции,
`Mutex`, `foreign_keys` и порядок вызовов остаются знанием вызывающего.
Например, `identity/manual.rs` и `clusters.rs` вручную собирают несколько
репозиториев в одной транзакции.

**Эскиз желаемого interface.**

```rust
impl Database {
    pub fn transaction<T>(&self, f: impl FnOnce(&Tx) -> DbResult<T>) -> DbResult<T>;
}

pub struct Tx<'a> { /* &'a mut Connection, но rusqlite наружу не торчит */ }
impl Tx<'_> {
    pub fn meetings(&self) -> MeetingsRepo<'_>;
    pub fn people(&self) -> PeopleRepo<'_>;
    pub fn clusters(&self) -> MeetingSpeakersRepo<'_>;
    // …
}
```

Либо более узкий вариант: use-case методы в `db` (`with_meeting_edit`,
`with_identity_registration`), которые прячут композицию репозиториев.
Какой вариант лучше — вопрос Design It Twice, до кода.

**Где проходит seam.** Внешний seam — `Database::transaction`; adapter —
`rusqlite::Connection` и `Database::open_in_memory`. Сейчас seam уже есть
(`with_conn`), но он слишком широкий: implementation `rusqlite` протекает в
каждый модуль.

**Leverage.** Транзакционная дисциплина и `Mutex` в одном месте; новые
операции не повторяют `with_conn` и не забывают `BEGIN`. Это скорее
locality, чем сокращение числа вызовов: `with_conn` удобен, поэтому
выигрыш — в защите инвариантов, а не в количестве строк.

**Locality.** SQL, транзакции и обработка `rusqlite::Error` остаются в `db`;
`identity` и `commands` работают с типами домена.

**Deletion test.** `with_conn` уже глубок в том смысле, что прячет `Mutex`,
но его interface отдаёт `Connection`. Удалить его — обработка блокировки
вернётся во все модули. Поэтому кандидат — не «удалить модуль», а **сузить
interface**; deletion test здесь показывает цену широкого seam'а, а не
отсутствующего модуля.

**Риск.** Высокий: правка затрагивает все репозитории и все вызовы,
включая `queue` и `export`; легко получить вложенную блокировку или
`BEGIN` внутри `BEGIN`. SQLite одно соединение в `Mutex` (ADR 0004), поэтому
вложенные транзакции нужно запрещать явно. Это худший первый батч.

**Оценка.** 5+ дней, низкий приоритет.

**Затронутые тесты и ADR.** Все тесты `db/mod.rs` и репозиториев,
`identity/tests.rs`, `commands/tests.rs`, `queue/tests.rs`,
`export/tests.rs`, `retention/tests.rs`. ADR 0002, 0004, 0006. Конфликта
нет, но без явной выгоды трогать не стоит.

---

## Предлагаемый первый батч: `Transcriber` для Распознавания речи

Tracer bullet — один module, один seam, один поведенческий тест.

**Почему он первый.**

- Два adapter'а уже существуют: локальный Whisper и HTTP API. Seam реальный,
  а не гипотетический.
- Поведение пользователя не меняется: это чистый рефакторинг interface.
- `TASK-022d` (ASR по API) и `TASK-022e/f` (MCP) выигрывают: новый провайдер
  не трогает Пайплайн.
- Риск ниже, чем у Проверки спикеров и Реестра, где идут UX-правки.

**Шаги.**

1. Добавить `asr/transcriber.rs` с `Transcriber` и двумя adapter'ами:
   `LocalWhisper` и `OpenAiCompatible`. Перенести `block_on` и разбор ошибок
   в HTTP-adapter; `cancel` — метод trait с no-op по умолчанию.
2. `LocalPipeline` принимает `Option<&dyn Transcriber>` и больше не импортирует
   `AsrClient`/`LocalAsrClient`.
3. `RuntimeState` хранит один `asr: Option<Arc<dyn Transcriber>>`; обновить
   `snapshot`, `replace_asr_bundle`, `cancel_local_asr`, `runtime_status`.
4. `settings/asr.rs` строит и возвращает adapter; Tauri-команды не меняются.
5. Добавить один поведенческий тест: Пайплайн с fake `Transcriber` пишет
   `Transcription` и `segments`; отдельно — тест, что оба adapter'а
   возвращают `Transcription` с провенансом.
6. Удалить старые тесты, которые проверяли ветвление `LocalPipeline` по
   `Option`, если они дублируют новый interface-тест (replace, don't layer).

**Критерий «как поймём, что стало лучше».**

- `queue/pipeline.rs` не содержит `AsrClient`, `LocalAsrClient`,
  `block_on` и scoped thread; `runtime.rs` — одно ASR-поле вместо двух.
- Новый тест на fake `Transcriber` проходит; `cargo test` и `npm run ci`
  зелёные; `real_engine_smoke` с локальным Whisper по-прежнему ok.
- `git diff --stat` не меняет схему БД, `docs/schemas/` и формат экспорта.
- Число мест, где выбирается провайдер ASR, уменьшилось до одного
  (`settings/asr.rs`).

**Решение пользователя (2026-12-08).** Первым берём **Распознавание речи
(ASR)**. Задача на реализацию создаётся отдельно; до её появления продуктовый
код не меняется.

**Не входит в батч.** `AsrProbe`, скачивание моделей, `TASK-022d`,
изменение `PipelineExecutor`, новые ADR.

## Конфликты с ADR и локальными правилами

| Кандидат | ADR / правило | Статус |
|---|---|---|
| ASR | ADR 0004 (`PipelineExecutor`), 0011 (runtime), 0013 (локальный движок) | Конфликта нет: внешний seam очереди сохраняется, движок не меняется. |
| Проверка спикеров | ADR 0006, 0007, 0009 | Конфликта нет: `manual`/`clusters` остаются implementation, меняется только вход. |
| Слой IPC | ADR 0006; `src/AGENTS.md` («`invoke` только из `features/*/api.ts`») | ADR не конфликтует; локальное правило нужно уточнить: `ipc.ts` — implementation слоя API, компоненты по-прежнему не вызывают `invoke` напрямую. |
| Реестр | ADR 0008, 0006 | Конфликта нет; усиливает ADR 0008. Брать после UX-016. |
| Настройки | ADR 0011, 0006 | Конфликта нет; порядок «БД → env → keychain → runtime» сохраняется. |
| Проверка спикеров UI | ADR 0006, 0007 | Конфликта нет: бизнес-правила остаются в Rust. |
| `db` | ADR 0002, 0004, 0006 | Конфликта нет, но менять без задачи не стоит. |

Ни один кандидат не требует менять принятое решение. Если при реализации
окажется, что нужно менять текст ADR 0007/0009 (например, форму
`ReviewOutcome`), это оформляется addendum'ом, а не тихой правкой.

## Что осталось за рамками

- `TASK-022d` (ASR по API), `TASK-022e/f` (MCP) — не проектируются здесь;
  отчёт лишь показывает, где они выиграют от глубокого interface.
- `spike/` и `meeting-worker` не читались как продуктовый код.
- Оценки — в днях одного агента, без учёта ручной проверки.
- Пользователь выбирает первый кандидат; задача на реализацию создаётся
  отдельно, с DoD и «Проверкой».
