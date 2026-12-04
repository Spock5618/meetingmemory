# TASK-011 — IMPL: эмбеддинги + реестр + матчинг

Status: DONE
Type: IMPL (регистрация кластеров, матчинг, `spk_XXXX`; без UI, команд и очереди)
Оценка: 3–5 дней
Зависимости: TASK-002 (спецификация идентичности), TASK-007 (схема и
репозитории), TASK-010 (`Diarization`, центроиды)
Приоритет: следующий после TASK-010

## Цель

Добавить Rust-модуль `identity`, который по результату локальной
диаризации:

- записывает кластеры встречи в `meeting_speakers`;
- сопоставляет центроид кластера с голосовыми профилями реестра;
- возвращает стабильный `spk_XXXX` для существующего человека или создаёт
  нового человека (`spk_`) и профиль (`vp_`) по правилам гейтов;
- пишет статусы, кандидатов и историю связей;
- инициализирует `active_model` при первой регистрации.

Новая embedding-модель не добавляется: используется L2-нормализованный
центроид WeSpeaker из TASK-010. Задача не делает выравнивание слов,
Tauri-команды, UI, очередь и merge/split.

## Текущее состояние

- TASK-007 выполнен: SQLite v1, `IdentitySettings`, `active_model`,
  аллокатор `spk_/vp_/ms_`, append-only `speaker_link_history`,
  репозитории `people`, `profiles`, `meeting_speakers`.
- TASK-010 выполнен: `Diarizer::diarize` возвращает `Diarization`
  (`turns`, `clusters`, `model`, `stats`); у кластера есть `local_label`,
  `turns`, `speech_ms`, L2-нормализованный `embedding`, `dim`, `quality`.
- `src-tauri/src/lib.rs` кладёт в state `Database`, `AudioImporter`,
  `Option<AsrClient>` и `Option<Diarizer>`.
- Матчинга, записи кластеров в БД и `spk_XXXX` ещё нет.
- `src/core/identity/` — заглушка; в TASK-011 остаётся ею, реализация
  идёт в Rust (см. решения).
- Реальных аудио, моделей, эмбеддингов, PII и абсолютных путей в git нет.

Перед началом прочитать:

- `AGENTS.md` — правила, команды, безопасность;
- `PROJECT.md` §4–§7, §9 — пайплайн, слои, roadmap;
- `docs/speaker-identity.md` §2–§6, §17 — сущности, гейты, матчинг;
- `docs/core-identity.md` §1–§3, §8–§10 — контракт `matchCluster`;
- `docs/schemas/registry.schema.json`, `docs/schemas/README.md` —
  инварианты реестра;
- `tasks/TASK-007-sqlite-schema.md`, `tasks/TASK-010-diarization.md`;
- `src-tauri/src/db/`, `src-tauri/src/diarize/`, `src-tauri/src/lib.rs`.

## Зафиксированные решения

- **Реализация — Rust `src-tauri/src/identity/`.** Причины: матчинг нужен
  фоновому пайплайну (TASK-013), БД и транзакции живут в Rust, WebView не
  получает SQL. `docs/core-identity.md` остаётся языко-независимым
  контрактом; отклонение фиксируется в `docs/adr/0002-identity-in-rust.md`.
- **Эмбеддинги не пересчитываются.** Берётся центроид TASK-010; тройка
  `model` / `model_version` / `dim` — из `DiarizationModel`
  (`wespeaker-resnet34-lm`, версия `1`, dim 256).
- **Живой реестр в рамках прогона.** Кластеры обрабатываются в порядке
  `Diarization.clusters` (`SPK_00`, `SPK_01`, …, `SPK_UNKNOWN`). Профиль,
  созданный для одного кластера, сразу добавляется в список и участвует в
  матчинге следующих кластеров этой встречи. Так повторно
  перекластеризованный голос получает тот же `spk_`, а не дубль. Риск
  ложного матча двух похожих голосов одной встречи принимается
  (смягчается порогами и margin; отмена — TASK-018).
- **`active_model`** выставляется при первой регистрации из модели
  диаризации. Если `active_model` нет, но профили уже существуют —
  ошибка `ActiveModelMissing`, а не догадка.
- **`samples` профиля** — число эксклюзивных сегментов, вошедших в
  центроид. В `diarize::Cluster` добавляется поле `samples`; подменять
  его числом turn'ов нельзя.
- **Одна транзакция на встречу.** Кластеры, люди, профили и история —
  либо целиком, либо откат. Репозиториям добавляются варианты
  `*_in(conn: &Connection, ...)` без собственной транзакции; публичные
  методы с `&mut Connection` остаются и оборачивают их.
- **Скоринги хранятся только для `auto` и `needs_review`.** У `new` и
  `unknown` `confidence/runner_up/margin = NULL`, `candidates = []` — как
  требует экспорт (`docs/speaker-identity.md` §6).
- **Повторная регистрация встречи** — ошибка `MeetingAlreadyRegistered`;
  ретраи и идемпотентность — TASK-013.
- **Redacted `Debug`** для `VoiceProfile` и `MeetingSpeaker`: сейчас они
  печатают embedding.
- **Merge/split/unmatch/merge people** — TASK-018, не входят.
- **Tauri-команды, state и UI не меняются.** `pub mod identity` в
  `lib.rs` достаточно для тестов и будущего TASK-013.
- Новых зависимостей и изменений лицензий нет.

## Объём работ

### 1. Фундамент репозиториев

`src-tauri/src/db/`:

- `people.rs` — `create_in(conn: &Connection, new: &NewPerson)`;
- `profiles.rs` — `create_in(...)`, `list_all(conn)` (все профили,
  включая `stale`/`rejected`, `ORDER BY id`);
- `meeting_speakers.rs` — `create_in(...)`, `update_link_in(...)`,
  `has_clusters(conn, meeting_id) -> DbResult<bool>`;
- публичные `create`/`update_link` сохраняют текущее поведение и
  транзакционность, внутри вызывают `*_in`;
- `models.rs` — ручной `Debug` для `VoiceProfile` и `MeetingSpeaker`,
  embedding печатается как `[redacted; dim=N]`;
- тесты: вложенная транзакция больше не нужна, публичные методы
  работают как раньше, `list_all` видит `stale`/`rejected`.

### 2. `diarize::Cluster.samples`

`src-tauri/src/diarize/`:

- поле `samples: i64` в `Cluster`;
- заполнение в `cluster.rs`: `members.len()` эксклюзивных сегментов для
  известных кластеров, `unknown.len()` для `SPK_UNKNOWN`;
- обновить литерал `Cluster` в `diarize/tests.rs`;
- существующие тесты диаризации не меняют поведения.

### 3. `identity/math.rs`

```rust
pub(crate) fn cosine(left: &[f32], right: &[f32]) -> IdentityResult<f64>;
pub(crate) fn l2_normalize(values: &[f32]) -> IdentityResult<Vec<f32>>;
pub(crate) fn round6(value: f64) -> f64;
```

Требования: конечные числа, одинаковая ненулевая длина, L2-норма > 0;
`cosine` аккумулирует в `f64`; ошибки не содержат векторов.

### 4. `identity/matching.rs`

```rust
pub enum MatchDecision { Auto, NeedsReview, New, Unknown }

pub enum MatchReason {
    ClusterTooShort,
    ClusterShortForAuto,
    LowQuality,
    LowQualityForAuto,
    NoCandidate,
    BelowAutoThreshold,
    LowMargin,
    ProfileShortForAuto,
    ProfileLowQuality,
    EmptyRegistry,
    StaleProfilesExist,
    ClusterModelMismatch,
}

pub struct MatchResult {
    pub decision: MatchDecision,
    pub person_id: Option<String>,   // только auto
    pub profile_id: Option<String>,  // только auto
    pub score: Option<f64>,
    pub runner_up: Option<f64>,
    pub margin: Option<f64>,
    pub candidates: Vec<Candidate>,
    pub reasons: Vec<MatchReason>,
    pub auto_profile_allowed: bool,  // только new
}

pub fn match_cluster(
    cluster: &MeetingSpeaker,
    profiles: &[VoiceProfile],
    settings: &IdentitySettings,
    active_model: &EmbeddingModel,
) -> IdentityResult<MatchResult>;
```

Порядок проверок строго по `docs/core-identity.md` §3.2:

1. валидировать кластер, профили, настройки, `active_model`;
2. `active` — профили `status = active`;
3. `compatible` — `active` с теми же `model` / `model_version` / `dim`;
4. `speech_ms < min_speech_match_ms` → `unknown` / `CLUSTER_TOO_SHORT`;
5. тройка кластера ≠ `active_model` → `unknown` при речи
   `< min_speech_profile_ms`, иначе `needs_review` /
   `CLUSTER_MODEL_MISMATCH`;
6. `quality < quality_profile_min` → `unknown` при речи
   `< min_speech_profile_ms`, иначе `needs_review` / `LOW_QUALITY`;
7. `speech_ms < min_speech_profile_ms` (10–30 с): `needs_review` при
   `score >= score_review`, иначе `unknown` / `CLUSTER_SHORT_FOR_AUTO`;
8. `speech_ms < min_speech_auto_ms` (30–120 с) → `needs_review` /
   `CLUSTER_SHORT_FOR_AUTO`;
9. `quality < quality_auto_min` → `needs_review` / `LOW_QUALITY_FOR_AUTO`;
10. `active` не пуст, а `compatible` пуст → `needs_review` /
    `CLUSTER_MODEL_MISMATCH`;
11. `compatible` пуст: есть `stale` → `needs_review` /
    `STALE_PROFILES_EXIST`; иначе `new` / `EMPTY_REGISTRY`,
    `auto_profile_allowed = true`;
12. `score >= score_auto`: проверить `margin >= margin_auto` (если
    `margin` не `null`), `best_profile.speech_ms >= min_speech_auto_ms`,
    `best_profile.quality >= quality_auto_min`; при провале —
    `needs_review` с `LOW_MARGIN` / `PROFILE_SHORT_FOR_AUTO` /
    `PROFILE_LOW_QUALITY`; иначе `auto`;
13. есть `stale` → `needs_review` / `STALE_PROFILES_EXIST`;
14. `score >= score_review` → `needs_review` / `BELOW_AUTO_THRESHOLD`;
15. иначе `new` / `NO_CANDIDATE`, `auto_profile_allowed = speech_ms >=
    min_speech_auto_ms && quality >= quality_auto_min`.

Скоринг и кандидаты:

- `score` — лучший косинус среди профилей человека;
- `person_score` — максимум по профилям одного человека;
- `runner_up` — лучший `person_score` другого человека или `null`;
- `margin = score - runner_up` или `null`; `margin = null` не блокирует
  `auto`;
- кандидаты — до `top_candidates` разных людей с
  `person_score >= score_review`, по лучшему профилю на человека;
- сортировка: `score` убывание, затем `person_id` возрастание, затем
  `profile_id` возрастание;
- если `compatible` пуст, `score/runner_up/margin = null`,
  `candidates = []`;
- сравнения — по неокруглённым значениям, при записи — `round6`;
- входные массивы не мутируются; `Debug` результатов не содержит
  эмбеддингов.

### 5. `identity/registry.rs`

```rust
pub struct RegistrationSummary {
    pub clusters: usize,
    pub auto: usize,
    pub new_people: usize,
    pub needs_review: usize,
    pub unknown: usize,
}

pub fn register_diarization(
    db: &Database,
    meeting_id: &str,
    diarization: &Diarization,
    at: &str,
) -> IdentityResult<RegistrationSummary>;
```

Проверки до транзакции:

- `at` не пустой, встреча существует (`MeetingsRepo::get`);
- `diarization.clusters` не пуст, метки не пусты и уникальны;
- `dim` кластеров совпадает с `DiarizationModel.dim`, длина embedding
  равна `dim`, `model`/`model_version` не пусты, `turns` не пуст.

Транзакция (`db.with_conn` + `conn.transaction()`):

1. если `has_clusters(meeting_id)` → `MeetingAlreadyRegistered`;
2. `settings = SettingsRepo::identity_settings(&tx)`;
3. `profiles = VoiceProfilesRepo::list_all(&tx)`;
4. `active_model = SettingsRepo::active_model(&tx)`;
   - `None` и профилей нет → `set_active_model` моделью диаризации;
   - `None`, а профили есть → `ActiveModelMissing`;
5. для каждого кластера в порядке `Diarization.clusters`:
   - `MeetingSpeakersRepo::create_in` со статусом `unknown`;
   - `match_cluster(&cluster, &profiles, &settings, &active_model)`;
   - применить решение:
     - `auto` → `update_link_in` (`Auto`, `link_source = auto`,
       person/profile из результата, округлённые score/runner/margin,
       `candidates = []`), история `match`;
     - `new` → `PeopleRepo::create_in` (`display_name = null`,
       `aliases = []`), при `auto_profile_allowed` —
       `VoiceProfilesRepo::create_in` (`Active`, `speech_ms`,
       `quality`, `samples = cluster.samples`, `source_meeting_id`);
       `update_link_in` (`New`, `link_source = auto`, person, profile
       если создан, скоринги `NULL`, `candidates = []`); история
       `new_person`, затем `profile_create`; новый профиль добавить в
       `profiles` для следующих кластеров;
     - `needs_review` → `update_link_in` (`NeedsReview`,
       `link_source = null`, кандидаты, округлённые скоринги); без
       истории;
     - `unknown` → `update_link_in` (`Unknown`, `link_source = null`,
       скоринги `NULL`, `candidates = []`); без истории;
6. `tx.commit()`, вернуть сводку.

История (actor `auto`):

| Решение | События | payload |
|---|---|---|
| `auto` | `match` | `source`, `profile_id`, `score`, `runner_up`, `margin` |
| `new` | `new_person` | `source`, `speech_ms`, `quality` |
| `new` + профиль | `profile_create` | `source`, `profile_id`, `speech_ms`, `quality`, `samples` |
| `needs_review` / `unknown` | — | — |

Ошибки (`identity/error.rs`, `thiserror`):

- `Db(#[from] DbError)`;
- `MeetingNotFound`;
- `MeetingAlreadyRegistered`;
- `ActiveModelMissing`;
- `InvalidDiarization(String)`;
- `InvalidData(String)`.

Сообщения не содержат эмбеддингов, ID-векторов и абсолютных путей.

### 6. Интеграция

- `src-tauri/src/lib.rs`: `pub mod identity;`;
- Tauri state, команды, capabilities и frontend не меняются;
- приложение запускается без новых env-переменных.

### 7. Тесты

Чистый матчинг (синтетические векторы, без БД):

- score 0.807 + margin → `auto`; 0.770 → не `auto`; 0.663 → `new`;
- профиль 58 с → `needs_review`, 121 с → `auto`;
- `LOW_MARGIN`; единственный человек (`margin = null`) → `auto`;
- 8 с → `unknown` без кандидатов; 20 с + score 0.75 → `needs_review`;
  20 с + score 0.40 → `unknown`;
- `stale`-профиль блокирует `new`;
- чужая модель → `needs_review`/`unknown` без кандидатов;
- top-N кандидатов, один на человека, детерминированный порядок;
- границы 0.80 / 0.70 / 0.60 / 0.55;
- входные массивы не мутируются; `Debug`/ошибки без эмбеддингов.

Интеграция на `Database::open_in_memory`:

- первая встреча → `spk_0001` / `vp_0001`, статус `new`, история
  `new_person` + `profile_create`;
- вторая встреча с тем же центроидом → `auto` на того же человека,
  история `match`;
- два кластера одной встречи с одинаковым центроидом → второй
  матчится на человека первого, новый `spk_` не создаётся;
- два разных центроида → два человека;
- короткий кластер → `unknown`, история не пишется;
- `stale`-профиль → `needs_review`, авто-новый запрещён;
- несовпадение модели → `needs_review`;
- `active_model` выставляется один раз;
- повторная регистрация → `MeetingAlreadyRegistered`;
- откат транзакции: валидный первый кластер и битый второй → в БД нет
  ни кластеров, ни людей, ни профилей, ни истории.

### 8. Документы

- `docs/adr/0002-identity-in-rust.md` — почему матчинг в Rust, а не в
  `src/core/identity`;
- `docs/core-identity.md` — пометка о Rust-реализации и соответствии
  имён/полей;
- `docs/speaker-identity.md` §2.1 — `active_model` при первой
  регистрации, `samples`, живой реестр в рамках встречи;
- `PROJECT.md` §4/§5/§6/§9 и журнал решений;
- README EN/RU — матчинг на уровне Rust, команд и UI пока нет;
- `CHANGELOG.md` — запись в `Unreleased`;
- `AGENTS.md` — TASK-011 DONE, следующая TASK-012;
- `tasks/TASK-011-embeddings-registry-matching.md` — результат задачи.

## Вне объёма

- Выравнивание слов, `segments`, экспорт — TASK-012/019.
- Очередь, прогресс, ретраи, отмена — TASK-013.
- Retention и cleanup — TASK-014.
- UI, file dialog, Tauri-команды, настройки моделей — TASK-015/016/020.
- Merge/split/unmatch/merge people — TASK-018.
- Миграция embedding-моделей и `stale`-миграция — после TASK-018.
- Бандлинг моделей/ORT, альтернативные модели, GPU — TASK-020/022.
- Изменение `src/core/identity` и генерация zod-схем.
- Реальные аудио, эмбеддинги, имена, PII и абсолютные пути.

## Definition of Done

- [ ] `register_diarization` пишет кластеры, людей, профили и историю
      одной транзакцией; при ошибке откатывается всё.
- [ ] `match_cluster` воспроизводит §3.2 `docs/core-identity.md` и
      пороги §4 `docs/speaker-identity.md`.
- [ ] Первая встреча создаёт `spk_`/`vp_`, вторая узнаёт того же
      человека; `stale` и чужая модель не дают авто-нового человека.
- [ ] Новый профиль участвует в матчинге следующих кластеров той же
      встречи.
- [ ] Повторная регистрация встречи отклоняется.
- [ ] `Debug` и ошибки не содержат эмбеддингов и абсолютных путей.
- [ ] `npm run ci`, `cargo fmt --check`, `cargo clippy -D warnings`,
      `cargo check`, `cargo test`, `npm run tauri build -- --no-bundle`
      проходят.
- [ ] `PROJECT.md`, README EN/RU, CHANGELOG, ADR 0002,
      `docs/speaker-identity.md`, `docs/core-identity.md`, `AGENTS.md`
      и результат задачи обновлены.
- [ ] В git нет реальных аудио, моделей, эмбеддингов, PII, баз, ключей
      и абсолютных путей.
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

ONNX Runtime и модели для тестов TASK-011 не нужны. Дополнительно
локально можно прогнать реальные фикстуры TASK-010 и сверить, что
одинаковые голоса в двух встречах получают один `spk_`, но это не
блокирует DoD.

## Риски

| Риск | Митигация |
|---|---|
| Ложный auto-матч двух похожих кластеров одной встречи | пороги 0.80/0.70, margin, ручная отмена в TASK-018; решение «живой реестр» зафиксировано |
| Вложенные транзакции в репозиториях | `*_in`-варианты, тест на откат всей встречи |
| Случайная утечка эмбеддингов в логи | redacted `Debug`, ошибки без векторов, тесты |
| `samples` подменён числом turn'ов | поле в `Cluster`, заполняется из сегментов центроида |
| `active_model` отсутствует при непустом реестре | явная ошибка `ActiveModelMissing` |
| Дрейф поведения от `docs/core-identity.md` | тесты по §10, ревью порядка проверок |

## Этапы выполнения

Работать одним чатом, но коммитить этапами; после каждого этапа
`cargo fmt/clippy/check/test` должны быть зелёными.

1. Фундамент репозиториев (`*_in`, `list_all`, redacted `Debug`).
2. `diarize::Cluster.samples`.
3. `identity/math.rs` + `identity/matching.rs` + unit-тесты.
4. `identity/registry.rs` + интеграционные тесты.
5. Документы, ADR, файл результата, полный CI.

Если контекст агента заканчивается, резать только после этапа 2: это
единственный шов без нового поведения. Перед завершением чата
обновить блок «Результат/Состояние» ниже: commit hash, что сделано,
что осталось, принятые решения, результаты проверок.

## Результат

TASK-011 выполнен 2026-12-04.

Сделано:

- Rust-модуль `src-tauri/src/identity/`: `math` (`cosine`,
  `l2_normalize`, `round6`), `matching` (`match_cluster` по §3.2
  `docs/core-identity.md`), `registry` (`register_diarization` одной
  транзакцией), типизированные ошибки без эмбеддингов и путей.
- Пороги, margin, top-N кандидатов, stale-профили, несовпадение модели,
  границы длительности/качества и `SPK_UNKNOWN` с нулевым центроидом
  покрыты unit-тестами; интеграционные тесты идут на
  `Database::open_in_memory`.
- Репозитории: `create_in` для people/profiles/meeting_speakers,
  `update_link_in`, `has_clusters`, `VoiceProfilesRepo::list_all`,
  `SettingsRepo::set_active_model_in`; публичные методы сохранили
  транзакционность. `Debug` для `VoiceProfile`/`MeetingSpeaker` редактирует
  эмбеддинг как `[redacted; dim=N]`.
- `diarize::Cluster.samples` — число эксклюзивных сегментов центроида
  (fallback-сегментов для `SPK_UNKNOWN`); значение копируется в профиль.
- Живой реестр в рамках встречи: новый профиль сразу участвует в матчинге
  следующих кластеров. `active_model` выставляется при первой регистрации;
  повторная регистрация встречи отклоняется.
- `lib.rs`: только `pub mod identity`; Tauri state, команды, capabilities и
  frontend не менялись.
- Документы: ADR 0002, пометка в `docs/core-identity.md`, §2.2 в
  `docs/speaker-identity.md`, PROJECT §4–§6/§9 и журнал, README EN/RU,
  CHANGELOG, AGENTS.

Проверки:

- `npm run ci` — зелёный.
- `cargo fmt --check`, `cargo clippy -D warnings`, `cargo check`,
  `cargo test` — зелёные; 116 тестов прошли, 1 ignored (реальные модели).
- `npm run tauri build -- --no-bundle` — собрано.
- `git diff --check` — без ошибок.
- В git нет аудио, моделей, эмбеддингов, PII, БД, ключей и абсолютных путей.

Commit: `bdf0d1d775bd1edda545aaca5a3f0eaeb6302d70`

## Состояние (handoff)

```text
Этап: 5 (документы, проверки, результат)
Коммит: bdf0d1d775bd1edda545aaca5a3f0eaeb6302d70
Сделано: identity/matching/registry, *_in-репозитории, samples, redacted
  Debug, ADR 0002 и обновлённые документы.
Проверено: npm run ci; cargo fmt/clippy/check/test; tauri build --no-bundle.
Осталось: TASK-012 (выравнивание слов по turn'ам); TASK-013 (очередь),
  TASK-018 (merge/split/unmatch/merge people).
Следующий шаг: начать TASK-012.
```

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md §4–§9, docs/adr/0001-speaker-stack.md,
docs/speaker-identity.md §2–§6, docs/core-identity.md §1–§3,
docs/schemas/README.md, tasks/TASK-007-sqlite-schema.md,
tasks/TASK-010-diarization.md и tasks/TASK-011-embeddings-registry-matching.md.
Выполни TASK-011: добавь Rust-модуль identity, который регистрирует
кластеры Diarization в meeting_speakers, матчит центроиды против
реестра и создаёт/возвращает стабильные spk_XXXX по правилам
docs/core-identity.md §3.2. Используй живой реестр в рамках встречи:
новый профиль участвует в матчинге следующих кластеров этой же встречи.
Инициализируй active_model при первой регистрации. Все записи — одной
транзакцией; для этого добавь *_in-варианты репозиториев и
list_all. Добавь samples в diarize::Cluster. Не делай merge/split/
unmatch/merge people, выравнивание, UI, Tauri-команды, очередь и
retention. Работай этапами 1–5 из файла задачи, после каждого этапа
обновляй «Состояние (handoff)» и коммить. Не добавляй реальные данные,
модели, эмбеддинги, PII, секреты и облачные зависимости. Обнови
PROJECT.md, README EN/RU, CHANGELOG, docs/speaker-identity.md,
docs/core-identity.md, ADR 0002, AGENTS.md и результат задачи.
Прогони npm run ci, cargo fmt/clippy/check/test и
npm run tauri build -- --no-bundle. Проверь DoD, сделай коммит.
```
