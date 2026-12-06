# TASK-020 — IMPL: онбординг, настройки и выбор моделей

Status: DONE (2026-12-06)
Type: IMPL (первый запуск, экран настроек, ASR-endpoint и ключ в OS keychain,
retention, пороги идентичности, каталог и смена модели эмбеддингов; без
скачивания/упаковки моделей, автообновления и релизных сборок)
Оценка: 7–10 дней
Зависимости: TASK-019 (экспорт и провенанс моделей), TASK-018
(`identity/clusters`, `Diarizer::embed_ranges`), TASK-017 (`people`,
`voice_profiles`, лимит профилей), TASK-016 (`identity/manual`, ручные
решения), TASK-015 (UI, Tauri-мост, DTO, `RuntimeStatus`, worker), TASK-014
(`retention`, `audio_retention_days`), TASK-013 (очередь, `jobs`), TASK-011
(`active_model`, матчинг, профили), TASK-010 (`Diarizer`, ONNX), TASK-009
(`AsrConfig`, endpoint, ключ), TASK-007 (SQLite, `settings`), TASK-002
(`docs/speaker-identity.md` §4, §8, §14), ADR 0001, 0005, 0006, 0008, 0010
Приоритет: следующий после TASK-019; первый шаг фазы 3

## Цель

Сделать приложение настраиваемым из интерфейса, а не через переменные
окружения и терминал. После установки пользователь должен пройти короткий
онбординг, указать ASR-endpoint, проверить локальные модели, выбрать политику
хранения аудио и начать работу; позже — изменить эти настройки без перезапуска
и без потери голосового реестра.

- показать онбординг при первом запуске: приватность, ASR-endpoint, язык,
  локальные модели, retention; шаги можно пропустить, приложение остаётся
  работоспособным;
- добавить раздел «Настройки»: ASR, хранение аудио, модели, пороги
  идентичности, диагностика;
- хранить ASR-endpoint, модель, провайдера и язык в `settings`, а API-ключ —
  только в OS keychain; ключ никогда не попадает в SQLite, логи и DTO;
- не отправлять аудио на не-loopback endpoint без явного согласия; показывать
  «локальный режим» или «аудио уходит на настроенный endpoint» в зависимости
  от конфигурации;
- применять настройки без перезапуска: пересоздавать `AsrClient` и `Diarizer`
  в управляемом runtime, не ломая текущую очередь;
- дать каталог установленных моделей и выбор модели эмбеддингов; смена модели
  — явная миграция: `active_model`, `stale`-профили, пересчёт из доступного
  аудио, архив профилей без аудио, запись истории;
- редактировать retention и пороги идентичности с серверной валидацией;
- запускать retention-cleanup периодически, пока приложение открыто, а не
  только при старте;
- обновлять `RuntimeStatus` и баннеры так, чтобы UI объяснял, почему обработка
  недоступна, и вёл в настройки.

Задача — настройки и миграция моделей. Скачивание альтернативных моделей,
проверка SHA-256, бандлинг ONNX Runtime/моделей, установочные пакеты, подпись и
автообновление остаются TASK-021/TASK-022. Повторная диаризация старых встреч,
сегментные эмбеддинги и LLM-анализ не входят.

## Текущее состояние

- `settings` — таблица `key TEXT, value_json TEXT`; миграций для неё не нужно.
  В `0001_init.sql` уже лежат пороги идентичности (`score_auto`,
  `margin_auto`, `score_review`, `min_speech_*`, `quality_*`,
  `max_profiles_per_person`, `top_candidates`), а `SettingsRepo` умеет читать
  и писать `IdentitySettings`, `audio_retention_days` и `active_model`.
- `onboarding_completed`, ключи ASR и согласие на облако в БД отсутствуют.
- ASR настраивается **только** переменными `MEETINGMEMORY_ASR_URL`,
  `_MODEL`, `_LANGUAGE`, `_API_KEY`, `_PROVIDER` (TASK-009). `AsrConfig`
  хранит ключ в памяти, `Debug` его скрывает, `http` разрешён только для
  loopback, редиректы отключены.
- Диаризация настраивается только `MEETINGMEMORY_DIARIZATION_SEGMENTATION_MODEL`,
  `_EMBEDDING_MODEL`, `_THREADS` (TASK-010). Модели не бандлятся; ONNX Runtime
  берётся из `ORT_DYLIB_PATH`. `DiarizeConfig` хранит фиксированные
  `segmentation_model_id = "pyannote-segmentation-3.0"`,
  `embedding_model_id = "wespeaker-resnet34-lm"`, `model_version = "1"` и
  путь к файлу.
- В Tauri `setup` `AsrConfig::from_env()?` и `DiarizeConfig::from_env()?`
  создают `Option<AsrClient>`/`Option<Diarizer>` и **аварийно завершают
  запуск** при невалидной конфигурации. Сохранённые пользователем настройки
  должны вести себя мягче: приложение открывается, а ошибка видна в UI.
- `RuntimeStatus { asrConfigured, diarizerConfigured, audioRetentionDays,
  appVersion }` уже отдаётся во frontend; в `MeetingsScreen` есть баннер о
  неконфигурированных ASR/диаризации, но он не ведёт в настройки. Футер всегда
  говорит «Все данные остаются на вашем устройстве» — при удалённом ASR это
  неверно.
- `worker` — один фоновый поток, который вызывает `queue::run_next` и спит на
  `Condvar`; `retention::cleanup` вызывается только в `setup` (TASK-014).
  ADR 0005 прямо оставляет фоновый планировщик на TASK-020.
- `retention` читает `audio_retention_days` (по умолчанию 7, `0` выключает
  автоудаление) и удаляет WAV по пер-встречному `audio_delete_after`.
  Глобальная настройка **не пересчитывает старые встречи**; массовый пересчёт
  отложен на TASK-020.
- `active_model` выставляется при первой регистрации диаризации и хранит
  тройку `model`/`version`/`dim`. Профили и кластеры сравнимы только внутри
  одной тройки. Профили имеют статусы `active`/`stale`/`rejected`; `stale` уже
  блокирует авто-создание нового человека (`STALE_PROFILES_EXIST`). Явной
  миграции модели, пересчёта профилей и архивации stale-профилей нет — это
  много раз отложено на TASK-020 (`speaker-identity.md` §8).
- `HistoryAction::ModelMigration`, `ProfileStale`, `ProfileReject` уже есть в
  схеме и `HistoryRepo`; `VoiceProfilesRepo::list_all`, `set_status`,
  `get`, `create_in` доступны, но методов пересчёта эмбеддинга профиля и
  поиска исходного кластера профиля нет.
- В `speaker_link_history` событие `profile_create` уже хранит
  `meeting_speaker_id` и `payload.profile_id` (и для авто-, и для ручного
  создания). Это позволяет найти кластер-источник профиля и его turn'ы для
  пересчёта.
- `Diarizer::embed_ranges` умеет считать L2-нормализованный центроид и
  `quality`/`samples` по диапазонам turn'ов; `Diarizer` не `Clone`, но может
  жить в `Arc`. `AsrClient` — `Clone`.
- Каталога моделей нет: доступны только файлы, переданные через env. В spike
  проверены WeSpeaker ResNet34-LM (256), CAM++ (512), ERes2NetV2 (192) с общим
  kaldi-fbank front-end; размеры и лицензии — ADR 0001 §6/§9 и
  `THIRD_PARTY_LICENSES.md`.
- В `Cargo.toml` нет библиотеки для OS keychain. `tauri-plugin-dialog` есть,
  но `tauri-plugin-fs`/`dialog:allow-save` нет; новые права не нужны.
- Во frontend две вкладки — «Встречи» и «Люди», без react-router; `AppView` в
  `useAppStore`. Экрана настроек и онбординга нет.
- В git нет реальных аудио, имён, PII, эмбеддингов, баз, моделей и абсолютных
  путей. Модели и ONNX Runtime в репозиторий не добавляются.

Перед началом прочитать:

- `AGENTS.md` — правила, команды, безопасность, запрет на реальные данные;
- `PROJECT.md` §3–§9, §12, §14 — сценарий, слои, данные, приватность,
  roadmap, вопросы по моделям и журнал решений;
- `docs/speaker-identity.md` §4, §5.4, §6, §8, §11, §14 — пороги, профили,
  stale, смена модели, UI и приватность;
- `docs/adr/0001-speaker-stack.md`, `0005-audio-retention-in-rust.md`,
  `0006-ui-commands-and-worker.md`, `0008-people-directory-in-rust.md`,
  `0010-export-in-rust.md`;
- `tasks/TASK-009-asr-adapter.md`, `TASK-010-diarization.md`,
  `TASK-011-embeddings-registry-matching.md`,
  `TASK-014-retention-audio-cleanup.md`,
  `TASK-015-meetings-list-worker.md`, `TASK-016-speaker-review.md`,
  `TASK-017-people.md`, `TASK-018-merge-split-unmatch.md`,
  `TASK-019-export-json-markdown.md`;
- `src-tauri/src/lib.rs`, `asr/`, `diarize/`, `db/settings.rs`,
  `db/models.rs`, `db/profiles.rs`, `db/history.rs`, `identity/`, `queue/`,
  `retention/`, `worker/`, `commands/`, `migrations/`;
- `src/App.tsx`, `src/stores/useAppStore.ts`, `src/features/meetings/`,
  `src/features/people/`, `src/i18n/locales/`.

## Зафиксированные решения

1. **Источник истины — `settings` в SQLite; env — только fallback для
   разработки и CI.** Для ASR добавляются ключи `asr_provider`,
   `asr_base_url`, `asr_model`, `asr_language`, `asr_cloud_consent`; для
   онбординга — `onboarding_completed`. Существующие ключи идентичности,
   `audio_retention_days` и `active_model` не переименовываются, миграция не
   нужна. Если ключ в БД отсутствует, читается соответствующая env-переменная;
   если есть — БД побеждает. UI показывает источник (`database`,
   `environment`, `none`), чтобы изменения не выглядели «неприменившимися».
   Env-ключ остаётся аварийным вариантом, но в БД не копируется.

2. **API-ключ — только OS keychain.** Добавляется абстракция `SecretStore`
   (`get`/`set`/`delete`) с боевой реализацией на `keyring` и тестовой
   in-memory. Сервис/аккаунт — `io.github.spock5618.meetingmemory` /
   `asr_api_key`. Ключ никогда не сериализуется во frontend, не пишется в
   `settings`, не попадает в `Debug`, `Display`, логи и ошибки. Во frontend
   отдаётся только `apiKeySet: bool`; поле ввода write-only, отдельная
   команда очищает ключ. Если keychain недоступен, сохранение ключа
   возвращает `secret_store_unavailable`; приложение продолжает работать без
   ключа (и с env-ключом, если он задан). Тихий fallback в SQLite запрещён.

3. **Настройки применяются без перезапуска через управляемый `Runtime`.**
   Вместо `manage(Option<AsrClient>)`/`manage(Option<Diarizer>)` появляется
   `Runtime` с `RwLock<RuntimeState>`, где лежат `Option<Arc<AsrClient>>` и
   `Option<Arc<Diarizer>>`. `setup` собирает runtime **best-effort**: невалидный
   URL, отсутствующая модель или ONNX Runtime не прерывают запуск, а дают
   безопасный код ошибки в статусе. Сохранение настроек сначала валидирует и
   строит новый клиент/диарайзер, затем меняет runtime и только после этого
   (или в той же операции) пишет БД; при ошибке старое состояние сохраняется.
   Worker на каждой итерации берёт `Arc` из runtime, поэтому новый job
   использует новые настройки, а уже начатый — старые. Перезапуск приложения
   не требуется.

4. **Локальный и удалённый ASR различаются, удалённый требует согласия.**
   Endpoint считается локальным, если host — loopback (`127.0.0.0/8`, `::1`,
   `localhost`); `http` разрешён только для него. Для не-loopback endpoint
   (обычно `https`) сохранение возможно, но обработка блокируется, пока
   `asr_cloud_consent = false`: `start_meeting` возвращает
   `asr_consent_required`. Онбординг объясняет, что именно уходит наружу
   (нормализованный WAV), и просит согласие. Отзыв согласия блокирует новые
   запуски и кооперативно отменяет `pending`/`running`/ждущие ретрая job'ы,
   чтобы приложение не продолжило отправку аудио; уже отправленный сетевой
   запрос не прерывается, но его результат не используется, а следующий job
   не стартует. Футер и баннер показывают `local`, `remote` или
   `not_configured`, а не безусловное «всё локально».

5. **URL ASR виден только на экране настроек; ключ — никогда.** Это уточнение
   прежнего правила «WebView не получает URL ASR»: пользователь должен
   редактировать свой endpoint. `SettingsView.asr.baseUrl` содержит URL без
   credentials, query и fragment; `apiKey` отсутствует, есть только
   `apiKeySet`. DTO встреч, экспорт, `Debug`, ошибки и логи по-прежнему URL не
   содержат. Ключ не попадает даже в `SettingsView`. Правило фиксируется в
   `PROJECT.md` §7.

6. **Каталог моделей — фиксированный список совместимых ONNX-файлов, без
   скачивания.** Сегментация v1 — `pyannote-segmentation-3.0` (не выбирается).
   Эмбеддинги:
   - `wespeaker-resnet34-lm`, версия `1`, dim 256, CC-BY-4.0 — дефолт и
     текущий `active_model` (ID не меняем, чтобы не инвалидировать
     существующие профили);
   - `campplus-en-voxceleb`, версия `1`, dim 512, Apache-2.0;
   - `eres2netv2-zh-cn`, версия `1`, dim 192, Apache-2.0.

   Все три используют тот же kaldi-fbank 80 mel front-end, проверенный в
   spike. `Diarizer` получает метод `embedding_dim()` (из ONNX-выхода);
   фактическая размерность обязана совпасть с каталогом, иначе модель
   считается несовместимой. Пути ищутся в порядке: env-переменная → каталог
   `models/` в app data → `models/` в ресурсах приложения. Во frontend
   отдаются только id, подпись, версия, dim, лицензия, `installed` и
   `compatible`; абсолютные пути и имена файлов не сериализуются. Скачивание,
   SHA-256, бандлинг и ONNX Runtime — TASK-022. Если файлов нет, приложение
   открывается, показывает «модели не установлены» и не даёт запускать
   обработку.

7. **Смена модели — явная миграция реестра, а не тихая подмена.** Активная
   модель меняется только командой миграции после preview и подтверждения.
   Предусловия: нет активной миграции, нет `pending`/`running`/ждущих retry
   job'ов, целевая модель установлена и загружается. Миграция берёт
   эксклюзивную блокировку runtime (worker ждёт или не стартует), затем:
   - в одной транзакции выставляет `active_model` в целевую тройку, переводит
     все `active`-профили с другой тройкой в `stale`, пишет
     `model_migration` с `from`/`to` и счётчиками;
   - для каждого stale-профиля пытается пересчитать эмбеддинг из аудио:
     находит кластер-источник через `profile_create` (`meeting_speaker_id` и
     `payload.profile_id`), берёт его turn'ы, вызывает `embed_ranges` новой
     моделью, объединяет центроиды по `speech_ms` и обновляет
     `embedding`/`model`/`model_version`/`dim`/`speech_ms`/`samples`/`quality`;
     успех — профиль снова `active` с новой тройкой и отдельной записью
     истории;
   - если аудио удалено retention'ом, кластер-superseded или исходник не
     найден — профиль остаётся `stale`;
   - ошибка загрузки/инференса не архивирует профиль автоматически: это
     временная ошибка, и миграцию можно повторить;
   - по явному флагу `archiveMissingAudio` только профили с **подтверждённо
     отсутствующим аудио** (`audio_path IS NULL` или файла нет) переводятся в
     `rejected` с причиной `audio_deleted` и записью `profile_reject`, чтобы
     завершить миграцию и разблокировать авто-создание людей.

   Существующие связи `meeting_speakers` и `segments` не переписываются:
   старые встречи продолжают экспортироваться с прежними ID. Повторная
   диаризация старых встреч, пересчёт кластеров и откат миграции не входят.
   Повторный запуск с той же целевой моделью — no-op; после частичной
   миграции обрабатываются только оставшиеся `stale`.

8. **Retention: настройка по умолчанию влияет на новые встречи, массовый
   пересчёт — явное действие.** Сохранение `audio_retention_days` не удаляет
   файлы. В настройках есть отдельная кнопка «Применить к существующим» с
   preview: для встреч без активного job и с аудио новый дедлайн считается от
   старого (`audio_delete_after − old_days + new_days`), если
   `old_days > 0`; при отключённом retention или отсутствующем дедлайне
   база — текущий момент. `0` очищает дедлайны (`audio_delete_after =
   NULL`), чтобы автоудаление действительно выключилось. После подтверждения
   пересчёт выполняется одной операцией, затем один `cleanup`; отчёт содержит
   `updated`, `skippedBusy`, `expired` и результат cleanup. Уменьшение
   retention может немедленно удалить аудио — UI обязан предупредить и
   показать `expired` до подтверждения. Конкретный `audio_delete_after`
   остаётся авторитетным; фоновый cleanup не пересчитывает его сам.

9. **Планировщик retention живёт в worker.** Помимо стартового cleanup,
   worker раз в 6 часов (константа) при простое вызывает
   `retention::cleanup`. Ошибка cleanup логируется без путей и не убивает
   worker. Таймер не зависит от системного времени для расписания (монотонный
   `Instant`), а `now` для cleanup берётся каноническим RFC 3339. Тесты
   используют внедряемые часы/интервал, без `sleep` на 6 часов.

10. **Пороги идентичности редактируются как «дополнительные».** UI показывает
    `score_auto`, `margin_auto`, `score_review`, `min_speech_*`,
    `quality_*`, `max_profiles_per_person`, `top_candidates` с текущими
    значениями и кнопкой «Сбросить к умолчаниям». Валидация — существующая
    `IdentitySettings::validate` на сервере; клиент повторяет её для подсказок,
    но источник истины — Rust. Понижение `max_profiles_per_person` не
    архивирует существующие профили задним числом: лимит применяется к новым
    профилям. Изменения порогов не пересчитывают старые решения матчинга.

11. **Онбординг не блокирует приложение.** При `onboarding_completed =
    false` показывается полноэкранный/модальный мастер; «Пропустить» пишет
    `true` и открывает «Встречи». Шаги: приватность и локальный режим; ASR
    (URL, провайдер, модель, язык, ключ, согласие); локальные модели
    (установлены/нет, активная модель); retention; готово. Настройки можно
    открыть повторно из раздела «Настройки». Если модели/ASR не настроены,
    приложение всё равно открывается и позволяет импортировать запись.

12. **Настройки — третья вкладка без react-router.** `AppView` расширяется
    до `meetings | people | settings`; `App.tsx` рисует кнопки-вкладки.
    Онбординг — отдельный gate поверх контента, не маршрут. Баннер
    неконфигурированного runtime получает кнопку «Открыть настройки».
    Сохранение настроек обновляет общий `RuntimeStatus` (через
    `useMeetingsStore.loadRuntime` или перенос runtime в `useAppStore`), чтобы
    баннеры и кнопка «Запустить» сразу отражали изменения.

13. **Новых миграций схемы нет.** Все новые значения — JSON в `settings`;
    `active_model`, пороги, retention и история уже поддержаны. Новые
    зависимости — только `keyring` (или эквивалент) для keychain. Тесты не
    обращаются к OS keychain, ONNX, ASR-сети и реальным аудио: используются
    in-memory `SecretStore`, синтетические профили/кластеры и внедряемые
    фабрики.

## Объём работ

### 1. Слой настроек и keychain

Создать `src-tauri/src/settings/` (не путать с `db::settings`):

```text
settings/
  mod.rs        AppSettings, load/save, публичные операции
  asr.rs        ASR settings, consent, mode, keychain
  models.rs     ModelCatalog, установленные модели, model options
  input.rs      валидированные входные типы для команд
  error.rs      SettingsError и стабильные коды
  tests.rs
```

`settings/mod.rs`:

- `AppSettings { onboarding_completed, asr: AsrSettings, retention,
  identity: IdentitySettings, active_model: Option<EmbeddingModel> }`;
- `load(db, secret_store, env) -> SettingsResult<AppSettings>` — читает
  `settings` и keychain, применяет env-fallback, не падает на отсутствующих
  ключах;
- `save_asr`, `save_retention`, `save_identity`, `complete_onboarding`,
  `set_consent`, `clear_api_key` — каждая операция валидирует и пишет только
  свои ключи;
- `settings_view(db, runtime, secret_store) -> SettingsView` — безопасный DTO
  без ключа и путей;
- `runtime_status(db, runtime) -> RuntimeStatus` — расширенный статус.

`db/settings.rs`:

- добавить `pub(crate) fn read_json`/`write_json` либо типизированные
  `asr_settings`/`set_asr_settings`/`onboarding_completed`/
  `set_onboarding_completed`;
- сохранить существующее поведение `identity_settings`,
  `audio_retention_days`, `active_model`;
- все новые текстовые значения ограничить по длине, URL/язык/провайдер
  валидировать до записи.

`settings/asr.rs`:

- `AsrSettings { provider, base_url, model, language, consent, api_key_set }`;
- `is_local(base_url) -> bool` по loopback; `mode` — `local|remote|
  not_configured`;
- `consent_required` = remote && !consent;
- `build_client(settings, key) -> AsrResult<AsrClient>` переиспользует
  `AsrConfig` и те же правила URL/редиректов/таймаутов;
- ключ читается из `SecretStore`, но в `Debug`/`Serialize` не попадает;
- `save` валидирует URL, provider, model, language и длину; пустой
  language = auto;
- `clear_key` удаляет запись keychain; ошибка keychain — `secret_store_unavailable`.

`settings/error.rs`:

```rust
pub enum SettingsError {
    InvalidAsrUrl,
    InvalidAsrModel,
    InvalidLanguage,
    InvalidRetention,
    InvalidIdentitySettings,
    SecretStoreUnavailable,
    AsrBuildFailed,
    ModelUnavailable,
    ModelNotInstalled,
    ModelIncompatible,
    MigrationBusy,
    MigrationFailed,
    Db(DbError),
}
```

`Display`/`Debug` не содержат ключ, URL, пути и эмбеддинги.

### 2. Runtime и безопасный старт

Создать `src-tauri/src/runtime.rs` (или `runtime/mod.rs`):

```rust
pub struct Runtime {
    state: RwLock<RuntimeState>,
    pipeline: RwLock<()>,       // worker читает, миграция пишет
    migrating: AtomicBool,
}

pub struct RuntimeState {
    pub asr: Option<Arc<AsrClient>>,
    pub diarizer: Option<Arc<Diarizer>>,
    pub asr_error: Option<AsrRuntimeError>,
    pub diarizer_error: Option<DiarizerRuntimeError>,
}
```

- `Runtime::build(settings, models, secret_store)` — best-effort: ASR
  создаётся, если URL/model валидны; `Diarizer` — если оба файла существуют и
  загружаются; иначе сохраняет безопасный код ошибки;
- `Runtime::status()` — `asrConfigured`, `diarizerConfigured`, `asrMode`,
  `asrConsentRequired`, `activeEmbeddingModel`, `modelsReady`, `staleProfiles`;
- `Runtime::replace_asr` / `replace_diarizer` — строят новое значение до
  записи, меняют `RuntimeState` под write-lock; при ошибке старое остаётся;
- `Runtime::with_pipeline` — worker берёт read-lock на всё время
  `run_next`; миграция берёт write-lock, поэтому не пересекается с job'ом;
- `Runtime::begin_migration`/`end_migration` — `AtomicBool` и проверка, что
  нет активных job'ов; `start_meeting` при миграции возвращает `meeting_busy`.

`src-tauri/src/lib.rs`:

- убрать `AsrConfig::from_env()?`/`DiarizeConfig::from_env()?` с фатальным
  `?`;
- открыть БД, восстановить очередь, выполнить стартовый cleanup, загрузить
  настройки, собрать `Runtime` best-effort, `manage(runtime)`, запустить
  worker;
- зарегистрировать новые команды;
- worker получает `Runtime` и `AudioImporter` из state.

`src-tauri/src/worker/mod.rs`:

- `run_loop` берёт `Arc<AsrClient>`/`Arc<Diarizer>` из `Runtime` на итерацию;
- если runtime не готов, job не стартует (очередь уже не должна получать
  такие job'ы);
- добавить housekeeping: при `Idle` и истечении 6 часов вызвать
  `retention::cleanup`; ошибка — только код/`io::ErrorKind` в лог;
- таймер тестируется через внедряемые `now`/`elapsed` или маленький интервал
  в тестах, без реального ожидания.

`src-tauri/src/commands/service.rs`:

- `start_meeting` принимает расширенный `RuntimeStatus` и проверяет
  `asr_configured`, `diarizer_configured` и `asr_consent_required` до
  `queue::enqueue`;
- `runtime_status` собирает статус из `Runtime` + БД (retention, stale count,
  active model), не раскрывая путей и URL.

### 3. Каталог моделей и миграция реестра

`src-tauri/src/settings/models.rs`:

- `ModelCatalog` с фиксированными записями из решения 6;
- `resolve(env, app_data_dir, resource_dir) -> ModelResolution` — пути и
  `installed`/`compatible`; env имеет приоритет; symlink/каталог/пустой файл
  считаются невалидными; пути не покидают Rust;
- `ModelOptionView { id, label, version, dim, license, installed, compatible,
  active, size_bytes }`;
- `Diarizer` получает `embedding_dim()`; при выборе проверяется, что dim
  совпадает с каталогом, иначе `model_incompatible`.

`src-tauri/src/identity/migration.rs`:

- `preview(db, target) -> MigrationPreview`:
  - `from`, `to`;
  - количество `active`/`stale`/`rejected` профилей;
  - `reembeddable` (есть источник + аудио) и `without_audio`;
  - `active_jobs` (если > 0 — миграция недоступна);
  - предупреждение о том, что старые встречи не передиаризуются.
- `migrate(db, runtime, target, archive_missing_audio, now) ->
  MigrationReport`:
  1. проверить целевую модель, отсутствие активных job'ов и миграции;
  2. построить `Diarizer` с целевой моделью и получить dim;
  3. в одной транзакции: `active_model = target`; `active`-профили с другой
     тройкой → `stale`; `model_migration` (`from`, `to`, счётчики, `at`);
     после успешного commit заменить `Diarizer` в `Runtime` на уже
     построенный целевой, чтобы новые встречи сразу считались новой моделью,
     даже если часть профилей останется `stale`;
  4. для каждого stale-профиля найти `profile_create`-событие и кластер,
     проверить, что кластер не `superseded` и аудио источника доступно;
     вызвать `embed_ranges` по turn'ам, объединить центроиды с весом
     `speech_ms`, записать обновлённые
     `embedding`/`model`/`model_version`/`dim`/`speech_ms`/`samples`/`quality`,
     статус `active` и событие миграции профиля;
  5. при отсутствии аудио, `superseded`-кластере или ошибке инференса —
     оставить `stale`; при `archive_missing_audio` архивировать только
     профили с подтверждённо отсутствующим аудио:
     `set_status(Rejected, Some(now))` и `profile_reject` с
     `reason: "audio_deleted"`;
  6. вернуть `MigrationReport { from, to, stale, reembedded, archived,
     skipped, failed }`.
- Репозиторные дополнения:
  - `VoiceProfilesRepo::reembed(conn, id, embedding, model, version, dim,
    speech_ms, samples, quality)`; метод очищает `rejected_at`, но не меняет
    `person_id` и `source_meeting_id`;
  - `HistoryRepo::profile_source(conn, profile_id)` — возвращает
    `meeting_speaker_id` и `person_id` по `profile_create` (SQL `json_extract`
    или чтение событий в Rust);
  - при необходимости `MeetingSpeakersRepo::get` уже есть; `turns` доступны.
- Миграция не трогает `segments`, `meeting_speakers` и старые ссылки;
  `superseded`-кластеры не воскрешаются.
- Пустой реестр: `active_model` выставляется без mass-миграции, но с
  `model_migration` или отдельным событием; повторная миграция на ту же
  модель — `model_already_active`/no-op.

### 4. Retention: настройка, пересчёт и планировщик

- UI-настройка `audio_retention_days` (`0..=3650`, `0` — не удалять);
- `preview_retention_change(days) -> RetentionPreview` — сколько встреч
  затронуто, сколько станет `expired` сразу, сколько пропущено из-за
  активного job;
- `apply_retention_to_existing(days, now) -> RetentionApplyReport`:
  - только встречи с `audio_path IS NOT NULL`, без активного job, статусы
    `imported`/`ready`/`failed`;
  - `new_days == 0` → `audio_delete_after = NULL`;
  - иначе `base = old_deadline − old_days`, если дедлайн есть и
    `old_days > 0`; при `old_days == 0` или отсутствующем дедлайне
    `base = now` (нельзя выводить базу из отключённого retention);
    `new_deadline = base + new_days`;
  - обновление через `MeetingsRepo::update_audio_delete_after`;
  - после пересчёта один `retention::cleanup`; вернуть счётчики.
- `save_retention_settings` только пишет настройку; никакого удаления без
  подтверждённого apply.
- Housekeeping в worker (см. §2); стартовый cleanup остаётся.
- Ошибки `retention` маппятся в существующие коды; новые —
  `invalid_retention_days`, `retention_apply_failed` при необходимости.

### 5. Команды, DTO и ошибки

`src-tauri/src/commands/dto.rs`:

```rust
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub onboarding_completed: bool,
    pub asr: AsrSettingsView,
    pub retention: RetentionSettingsView,
    pub identity: IdentitySettingsView,
    pub models: ModelsView,
    pub diagnostics: DiagnosticsView,
}

#[serde(rename_all = "camelCase")]
pub struct AsrSettingsView {
    pub provider: String,
    pub base_url: Option<String>,
    pub model: Option<String>,
    pub language: Option<String>,
    pub api_key_set: bool,
    pub source: SettingsSource,       // database | environment | none
    pub mode: AsrMode,                // local | remote | not_configured
    pub consent_given: bool,
    pub consent_required: bool,
    pub error: Option<String>,        // безопасный код, не текст
}
```

- `ModelsView { active, segmentation, embedding: Vec<ModelOptionView>,
  diarizer_error }`;
- `RetentionSettingsView { days, max_days }`;
- `IdentitySettingsView` — те же поля, что `IdentitySettings`, в camelCase;
- `DiagnosticsView { app_version, schema_version, stale_profiles,
  active_jobs }`;
- `ModelMigrationPreview`, `ModelMigrationReport`, `RetentionPreview`,
  `RetentionApplyReport`;
- `RuntimeStatus` расширяется: `asr_mode`, `asr_consent_required`,
  `active_embedding_model`, `stale_profiles`, `onboarding_completed`;
  `asr_configured` остаётся «клиент построен», а не «можно запускать»;
  гейт запуска учитывает согласие.
- Никаких путей, ключей, эмбеддингов и SQL.

Команды (`commands/mod.rs`), тонкий слой над сервисом:

```text
get_settings() -> SettingsView
save_asr_settings(input: AsrSettingsInput) -> SettingsView
save_audio_retention(days) -> SettingsView
preview_retention_change(days) -> RetentionPreview
apply_retention_to_existing(days) -> RetentionApplyReport
save_identity_settings(input: IdentitySettingsInput) -> SettingsView
set_onboarding_completed(completed: bool) -> SettingsView
clear_asr_api_key() -> SettingsView
get_model_migration_preview(model_id) -> ModelMigrationPreview
migrate_embedding_model(model_id, archive_missing_audio) -> MigrationReport
```

- `save_asr_settings` принимает `api_key: Option<String>` (пустая строка =
  не менять), `clear_api_key: bool`, `consent: bool`;
- миграция — `async` + `spawn_blocking`, как `split_speaker`, потому что
  загрузка ONNX и пересчёт могут занять секунды/минуты;
- `commands/error.rs` добавляет коды:
  `invalid_asr_config`, `asr_consent_required`, `secret_store_unavailable`,
  `model_unavailable`, `model_not_installed`, `model_incompatible`,
  `model_migration_busy`, `model_migration_failed`,
  `invalid_retention_days`, `invalid_identity_settings`, `model_already_active`;
- `UiError` остаётся `{ code }`; текст keychain/OS/FS не сериализуется.

### 6. Frontend: онбординг и настройки

Новый feature `src/features/settings/`:

```text
SettingsScreen.tsx
Onboarding.tsx
AsrSection.tsx
RetentionSection.tsx
ModelsSection.tsx
IdentitySection.tsx
DiagnosticsSection.tsx
useSettingsStore.ts
api.ts
types.ts
tests
```

`src/features/settings/api.ts`:

- `getSettings`, `saveAsrSettings`, `saveAudioRetention`,
  `previewRetentionChange`, `applyRetentionToExisting`,
  `saveIdentitySettings`, `setOnboardingCompleted`, `clearAsrApiKey`,
  `getModelMigrationPreview`, `migrateEmbeddingModel`;
- все вызовы через `invoke`, без новых плагинов и прав.

`Onboarding.tsx`:

- шаги с прогрессом; «Назад/Далее/Пропустить»;
- ASR: URL, provider, model, language, пароль-ключ, чекбокс согласия для
  remote; после сохранения — статус `local/remote/not configured`;
- модели: список установленных/неустановленных, активная модель; если нет
  файлов — инструкция для разработчика и кнопка «Продолжить»;
- retention: число дней, `0` — не удалять; объяснение;
- финал: `onboarding_completed = true`, загрузка runtime, переход на
  «Встречи»;
- онбординг не блокирует импорт: «Пропустить» доступен на всех шагах.

`SettingsScreen.tsx`:

- секции `AsrSection`, `RetentionSection`, `ModelsSection`,
  `IdentitySection`, `DiagnosticsSection`;
- ASR: ключ не показывается; `apiKeySet` → «Ключ сохранён», кнопка
  «Удалить ключ»; URL виден; при remote — предупреждение и согласие;
- retention: число, «Применить только к новым» по умолчанию, отдельная
  кнопка «Применить к существующим» с preview и подтверждением; при
  `expired > 0` — явное предупреждение об удалении;
- модели: активная модель, список с лицензиями и dim; кнопка «Сменить
  модель» открывает preview и подтверждение; при активных job'ах —
  disabled с объяснением; прогресс/результат миграции;
- пороги: числовые поля, подсказки, сброс к умолчаниям; ошибки — по кодам;
- диагностика: версия приложения и схемы, ASR mode, активная модель,
  `stale_profiles`, активные job'ы; без путей;
- успех/ошибка — `role="status"`/существующий баннер; строки только из i18n.

`App.tsx`, `useAppStore`, `MeetingsScreen`:

- `AppView = "meetings" | "people" | "settings"`;
- третья вкладка `nav.settings`;
- при первом запуске `Onboarding` поверх контента; после завершения —
  основной экран;
- баннер runtime получает кнопку «Настройки»/«Открыть настройки»;
- футер: `runtime.localMode`, `runtime.remoteMode`, `runtime.notConfigured`;
- после сохранения ASR/модели/retention обновлять `runtime` (или перенести
  runtime в `useAppStore`), чтобы кнопка «Запустить» перестала быть disabled;
- экран «Встречи» не должен показывать «всё локально», если выбран remote
  endpoint.

`src/i18n/locales/ru.json`, `en.json`:

- `nav.settings`, `onboarding.*`, `settings.*`, `models.*`, `retention.*`,
  `identity.*`, `runtime.localMode/remoteMode/notConfigured`,
  `errors.*` для новых кодов;
- одинаковый набор ключей, `npm run i18n:check`.

### 7. Тесты

Rust:

- `settings`: отсутствие ключей → defaults; env-fallback только при пустой БД;
  БД важнее env; валидация URL (`https`, loopback `http`, credentials/query/
  fragment запрещены), provider/model/language; retention 0..3650; пороги;
- keychain: in-memory `SecretStore`; ключ не попадает в `SettingsView`,
  `Debug`, ошибки; `clear_asr_api_key`; недоступный store → код, но не
  SQLite;
- runtime: невалидная сохранённая конфигурация не валит старт; замена ASR
  применяется к следующему job; ошибка построения оставляет старое состояние;
  worker использует `Arc` из runtime;
- consent: loopback без согласия работает; remote без согласия →
  `asr_consent_required`; отзыв блокирует запуск и отменяет активные job'ы;
- retention: preview/apply на синтетических встречах; `0` очищает дедлайн;
  старый дедлайн сдвигается на дельту; встречи с активным job пропускаются;
  `expired` считается; cleanup вызывается после apply; scheduler с
  внедряемыми часами;
- models: каталог, приоритет env/app data/resources, symlink/каталог/пустой
  файл; dim-проверка; `active_model`/пустой реестр; миграция: нет активных
  job'ов, stale, `model_migration`, пересчёт из синтетического `Diarizer`,
  объединение центроидов, missing audio → stale/archive, повторная миграция,
  idempotency; `segments`/`meeting_speakers` не изменились;
- DTO: `SettingsView` без ключа/путей, `camelCase`, новые коды ошибок;
  `RuntimeStatus` с mode/consent/stale;
- существующие тесты TASK-007…TASK-019 проходят; новых миграций нет.

Frontend (Vitest + Testing Library, mock `invoke`):

- онбординг показывается при `onboardingCompleted = false`, «Пропустить»
  пишет `true`, после завершения виден основной экран;
- шаги ASR/retention/модели валидируют и вызывают нужные команды;
- remote endpoint показывает предупреждение и требует согласие;
- ключ не отображается после сохранения, есть «Удалить ключ»;
- баннер неконфигурированного runtime ведёт в настройки;
- смена модели: preview, подтверждение, disabled при активных job'ах, отчёт;
- retention apply: preview с `expired`, подтверждение, отчёт;
- ошибки `invalid_asr_config`, `asr_consent_required`,
  `secret_store_unavailable`, `model_*`, `invalid_retention_days`,
  `invalid_identity_settings` локализованы;
- футер/баннер меняются между local/remote/not configured;
- `App.test.tsx`, `MeetingsScreen.test.tsx` обновлены; RU/EN без хардкода.

### 8. Документы

- `docs/adr/0011-settings-and-models.md` — почему настройки и runtime в Rust,
  keychain, consent, источники конфигурации, каталог моделей, миграция,
  retention-планировщик, границы TASK-022;
- `PROJECT.md` §4 (settings/runtime), §5 (ключи settings, DTO), §6
  (онбординг, миграция, retention), §7 (URL только в настройках, ключ только
  keychain, remote consent), §8/§9 (статус, ссылка на задание), §12 (модели
  бандлятся в TASK-022), §14 (журнал решений — после выполнения);
- `docs/speaker-identity.md` §8 — отметить реализацию миграции, пересчёт
  профилей, архивацию stale; §11/§14 — UI и приватность;
- `docs/adr/0005-audio-retention-in-rust.md` — планировщик и массовый
  пересчёт реализованы в TASK-020;
- `README.md` и `README.ru.md` — настройки из UI, env как fallback, keychain,
  согласие для remote, локальные модели до упаковки;
- `THIRD_PARTY_LICENSES.md` — альтернативные модели и `keyring`;
- `CHANGELOG.md` — запись в `Unreleased`;
- `AGENTS.md` — TASK-020 DONE, следующая TASK-021, ссылка на это задание;
- этот файл — статус, результат, проверки, handoff.

## Вне объёма

- Скачивание моделей, проверка SHA-256, показ лицензии перед скачиванием,
  бандлинг ONNX Runtime/моделей, `tauri.conf.json` resources — TASK-022.
- Автообновление, подпись, установочные пакеты, winget/brew — TASK-021/022.
- Повторная диаризация старых встреч новой моделью, пересчёт кластеров,
  сегментные эмбеддинги, undo миграции, откат `active_model`.
- Автоматическая архивация профилей при понижении
  `max_profiles_per_person`; управление отдельными профилями сверх
  архивации stale при миграции.
- Новые ASR-провайдеры, provider-specific auth, OAuth, тест-запрос к
  endpoint, загрузка аудио в облако по умолчанию.
- Синхронизация настроек, аккаунты, телеметрия, несколько пользователей.
- Реальные аудио, имена, PII, ключи, эмбеддинги, базы, модели и абсолютные
  пути в git.
- `tauri-plugin-fs`, `dialog:allow-save`, новые capability-права.
- LLM-анализ, саммари, задачи, Notion/Confluence.

## Definition of Done

- [ ] При первом запуске показывается онбординг; шаги можно пропустить,
      `onboarding_completed` сохраняется, приложение не блокируется.
- [ ] Раздел «Настройки» доступен из навигации; ASR, retention, модели,
      пороги и диагностика редактируются и сохраняются.
- [ ] ASR-endpoint/model/provider/language хранятся в `settings`; API-ключ —
      только в OS keychain; ключ не попадает в SQLite, DTO, логи и ошибки;
      есть `apiKeySet` и очистка ключа.
- [ ] Приложение запускается с невалидной/отсутствующей конфигурацией, не
      падает и объясняет ошибку в UI; сохранение настроек применяется без
      перезапуска.
- [ ] Remote ASR без согласия блокируется `asr_consent_required`; отзыв
      согласия блокирует новые job'ы и кооперативно отменяет активные; UI
      различает local/remote/not configured и не пишет «всё локально» при
      remote.
- [ ] Каталог моделей показывает установленные/совместимые модели без путей;
      активная модель выбирается только после preview; dim проверяется.
- [ ] Миграция модели: `active_model`, stale-профили, `model_migration`,
      пересчёт из аудио, архив профилей без аудио по флагу, отчёт; старые
      ссылки и `segments` не меняются; повторная миграция идемпотентна.
- [ ] Retention: настройка сохраняется; preview/apply существующих встреч
      считает дедлайны и `expired`; `0` очищает дедлайны; cleanup выполняется
      после apply и периодически в worker.
- [ ] Пороги идентичности валидируются на сервере, сбрасываются к умолчаниям;
      понижение лимита профилей не переписывает историю.
- [ ] RU/EN покрывают все новые строки; `npm run i18n:check` проходит.
- [ ] Rust- и frontend-тесты покрывают настройки, keychain, consent, runtime,
      каталог, миграцию, retention, DTO и UI; ONNX, ASR-сеть, OS keychain и
      реальные аудио не нужны.
- [ ] `npm run ci`, `cargo fmt --check`, `cargo clippy -D warnings`,
      `cargo check`, `cargo test`, `npm run tauri build -- --no-bundle`
      проходят.
- [ ] ADR 0011, `PROJECT.md`, `docs/speaker-identity.md`, ADR 0005, README
      EN/RU, `THIRD_PARTY_LICENSES.md`, CHANGELOG, `AGENTS.md` и этот файл
      обновлены.
- [ ] В git нет реальных аудио, транскриптов, имён, PII, эмбеддингов, баз,
      ключей, моделей и абсолютных путей.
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

Дополнительно, на синтетической установке без env:

- удалить/переименовать `settings`-ключи ASR, запустить приложение: оно
  открывается, показывает онбординг и не падает;
- пройти онбординг с loopback endpoint: обработка доступна; с `https`
  remote без согласия — `asr_consent_required`; с согласием — доступна;
- сохранить API-ключ, перезапустить приложение: ключ не виден, `apiKeySet =
  true`, обработка использует его; удалить ключ — запрос без ключа;
- проверить, что `meetingmemory.sqlite3` не содержит ключ и URL в логах; URL
  виден только на экране настроек;
- сменить retention на меньшее значение, открыть preview: видно число
  `expired`; подтвердить — дедлайны пересчитаны, аудио удалено по cleanup;
  `0` выключает автоудаление;
- выбрать другую установленную модель: preview, миграция, stale/active
  профили, отчёт; при отсутствии аудио — stale или архив по флагу;
- проверить, что старые встречи, `segments` и экспорт не изменились после
  миграции;
- проверить, что при активном job миграция и apply недоступны с понятным
  сообщением;
- проверить, что футер и баннеры соответствуют local/remote/not configured.

## Риски

| Риск | Митигация |
|---|---|
| OS keychain недоступен (Linux без secret service, CI) | абстракция `SecretStore`; in-memory в тестах; ключ опционален; `secret_store_unavailable`; env-ключ как fallback для разработки |
| Ключ или URL утекают в DTO/логи | `apiKeySet` вместо ключа; URL только в `SettingsView`; `Debug`/`Display`/ошибки без секретов; тесты сериализации |
| Невалидные сохранённые настройки валят запуск | runtime строится best-effort; ошибка в статусе; приложение открывает настройки |
| Смена модели теряет голосовые профили | профили не удаляются; stale/active/rejected; пересчёт из аудио; preview; архив только по явному флагу; история |
| Миграция пересекается с обработкой | проверка активных job'ов + эксклюзивная блокировка runtime; UI disabled; отчёт |
| Долгая миграция блокирует UI | `spawn_blocking`, прогресс/статус, отключение повторного запуска; worker ждёт |
| Retention-настройка удаляет аудио раньше ожидаемого | сохранение не удаляет; preview/`expired`; явное подтверждение apply; `0` очищает дедлайны |
| Модель несовместима по front-end/dim | каталог только проверенных моделей; `embedding_dim()` и проверка dim; `model_incompatible` |
| Модели/ORT отсутствуют у пользователя | приложение открывается; настройки объясняют; упаковка TASK-022 |
| Remote ASR без согласия | `asr_consent_required`; consent в onboarding и настройках; отзыв отменяет активные job'ы; индикатор режима |
| Порог/лимит профилей ломает реестр | серверная `IdentitySettings::validate`; клиентские подсказки; сброс к умолчаниям; история не переписывается |
| Новые строки хардкодятся | все строки в RU/EN, `i18n:check`; ESLint |
| `keyring` тянет системные зависимости | feature-флаги под Windows/macOS/Linux; CI собирает без обращения к keychain; тесты не используют OS |
| Скачивание моделей случайно попадает в задачу | явный out-of-scope; TASK-022; в git только код и документация |

## Этапы выполнения

1. `db/settings.rs`: чтение/запись новых ключей, `onboarding_completed`,
   ASR-настройки; тесты defaults/валидации/env-fallback.
2. `SecretStore` + `keyring`, `settings/asr.rs`: URL/consent/mode, безопасный
   `SettingsView`; тесты keychain и сериализации.
3. `Runtime`: best-effort старт, замена ASR/диаризатора, worker на `Arc`,
   `start_meeting` с consent, `RuntimeStatus`; тесты.
4. Каталог моделей и `Diarizer::embedding_dim`; `identity/migration.rs`
   (preview/migrate/re-embed/archive), репозиторные методы; тесты.
5. Retention: preview/apply, scheduler в worker; тесты пересчёта и cleanup.
6. Команды/DTO/ошибки; регистрация в `lib.rs`.
7. Frontend: settings store/api/types, onboarding, экран настроек, третья
   вкладка, баннеры, футер, i18n; Vitest.
8. ADR 0011, PROJECT/identity/retention/README/CHANGELOG/AGENTS; ручные
   проверки; полный CI, git-проверки и коммит.

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md §3–§9/§12/§14, docs/speaker-identity.md
§4/§5.4/§6/§8/§11/§14, docs/adr/0001-speaker-stack.md,
docs/adr/0005-audio-retention-in-rust.md, docs/adr/0006-ui-commands-and-worker.md,
docs/adr/0008-people-directory-in-rust.md, docs/adr/0010-export-in-rust.md и
tasks/TASK-009…TASK-019. Выполни TASK-020: онбординг, настройки и выбор
моделей. Добавь слой settings (ASR endpoint/model/provider/language в SQLite,
API-ключ только в OS keychain, consent для remote, retention, пороги
идентичности), управляемый Runtime с best-effort стартом и применением
настроек без перезапуска, каталог установленных моделей, явную миграцию
active_model со stale-профилями и пересчётом из доступного аудио, retention
preview/apply и периодический cleanup в worker, экран «Настройки» и онбординг
с RU/EN, DTO без ключей и путей, тесты, ADR 0011 и документы. Не добавляй
скачивание/бандлинг моделей и ONNX Runtime, автообновление, релизные сборки,
повторную диаризацию старых встреч, LLM, облако по умолчанию, реальные данные,
PII, ключи и абсолютные пути в git. Работай этапами из файла задачи, после
каждого этапа обновляй «Текущее состояние» и запускай релевантные проверки.
```


---

## Результат

Реализовано в TASK-020:

- `src-tauri/src/settings/`: `AppSettings`, ASR-настройки и источники
  (`database`/`environment`/`none`), `SecretStore` на `keyring` и in-memory,
  валидированные входные типы, фиксированный каталог моделей и безопасные
  ошибки. API-ключ не сериализуется и не пишется в SQLite.
- `src-tauri/src/runtime.rs`: best-effort сборка ASR/диаризатора,
  `RwLock`-состояние, замена клиентов без перезапуска, pipeline read/write
  lock и флаг миграции.
- `src-tauri/src/identity/migration.rs`: preview, явная миграция
  `active_model`, stale-профили, пересчёт из сохранённого аудио, архив по
  флагу, история и идемпотентный отчёт.
- `src-tauri/src/retention/apply.rs`: preview/apply существующих встреч,
  пересчёт дедлайнов, `0` очищает дедлайн, cleanup после apply; worker
  запускает cleanup раз в 6 часов при простое.
- Новые DTO и команды: `SettingsView`, `RuntimeStatus` с mode/consent/models/
  migration, retention preview/apply, model migration preview/migrate;
  стабильные коды ошибок в `UiError`.
- Frontend: третья вкладка «Настройки», онбординг, секции ASR/retention/
  models/identity/diagnostics, баннеры и футер local/remote/not configured,
  RU/EN без хардкода.
- Документы: ADR 0011, `PROJECT.md`, `docs/speaker-identity.md`, ADR 0005,
  README EN/RU, `THIRD_PARTY_LICENSES.md`, CHANGELOG, AGENTS.md.

## Проверки

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo check --all-targets`, `cargo test --all-targets` — проходят
  (343 теста, 1 ignored).
- `npm run ci` (lint, typecheck, Vitest, i18n:check, build) — проходит
  (4 test files, 53 tests).
- Новые тесты покрывают defaults/env-fallback/DB-priority, валидацию URL,
  keychain и отсутствие ключа в DTO/SQLite, consent, runtime best-effort,
  каталог моделей и symlink/empty-файлы, миграцию (stale/reembed/archive/
  busy/idempotency/segments), retention preview/apply и scheduler, а также
  онбординг, remote-предупреждение, очистку ключа, retention apply и
  disabled-миграцию во frontend.
- `npm run tauri build -- --no-bundle` в локальном окружении не запускался:
  здесь нет системных GTK/WebKit dev-пакетов. CI job `tauri-build` собирает
  Linux `--no-bundle` с установленными зависимостями.
- В git нет реальных аудио, транскриптов, имён, PII, эмбеддингов, баз,
  ключей, моделей и абсолютных путей.

## Handoff

Следующая задача — TASK-021 (автообновление и подпись). TASK-022 отвечает за
скачивание моделей, SHA-256, показ лицензии, бандлинг ONNX Runtime/моделей,
`resources` в `tauri.conf.json` и релизные сборки. Настройки, keychain,
consent, runtime, каталог и миграция уже готовы и не требуют миграций схемы.
