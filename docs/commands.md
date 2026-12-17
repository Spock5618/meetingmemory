# Tauri-команды и DTO MeetingMemory

Карта IPC-контракта для агентов: что можно вызвать из WebView, что вернётся,
какие коды ошибок существуют и где они переводятся. Источники истины —
`src-tauri/src/lib.rs`, `src-tauri/src/commands/` (`mod.rs`, `dto.rs`,
`error.rs`, `service.rs`, `tests.rs`) и обёртки `src/features/*/api.ts`.
В `invoke_handler` зарегистрирована **51 команда**, у каждой есть обёртка во
фронтенде. Диалоги файла/папки и обновления — плагины (`tauri_plugin_dialog`,
`tauri_plugin_updater`, `tauri_plugin_process`), а не команды.

## 1. Как устроен слой команд

- `lib.rs` — `invoke_handler(tauri::generate_handler![...])` и managed state:
  `Database`, `AudioImporter`, `AppPaths`, `Arc<dyn SecretStore>`, `Runtime`,
  `Arc<DownloadRegistry>`, `Worker`. Список в `lib.rs` — единственный источник
  правды о том, что доступно WebView.
- `commands/mod.rs` — тонкий слой: `#[tauri::command]`, извлечение
  `tauri::State`, проверка id, один вызов в `service`; SQL и бизнес-правил
  здесь нет. Tauri 2 сопоставляет `camelCase`-ключи JS со `snake_case`
  параметрами: `invoke("get_meeting", { meetingId })` → `meeting_id: String`.
- `commands/service.rs` — функции, не зависящие от Tauri runtime: принимают
  `&Database`, `&AudioImporter`, обычные значения и время строкой. Их вызывают
  и команды, и `commands/tests.rs` с in-memory SQLite.
- `commands/dto.rs` — только `Serialize`/`Deserialize`-структуры для IPC. Поля
  — `camelCase` (`#[serde(rename_all = "camelCase")]`), значения строковых
  enum — `snake_case` (`auto`, `needs_review`, `done`).
- `commands/error.rs` — `UiError { code }`; внутренние ошибки (`AudioError`,
  `QueueError`, `DbError`, `SettingsError`, `IdentityError`, `ExportError`,
  `ModelDownloadError`, `MigrationError`) конвертируются в стабильный
  `UiErrorCode`, текст исключения наружу не уходит. UI извлекает код через
  `errorCodeFrom` (`src/features/meetings/types.ts`) и переводит ключом
  `errors.<code>`.
- Тяжёлые операции (`import_meeting`, `reprocess_meeting`, `delete_meeting`,
  `split_speaker`, `migrate_embedding_model`) объявлены `async` и уходят в
  `tauri::async_runtime::spawn_blocking`; при сбое пула возвращается
  `internal_error`.
- Секреты и пути остаются в Rust. Единственное исключение —
  `meeting_audio_source` и `voice_example_source`: они отдают абсолютные пути
  к нормализованному WAV и к примеру голоса для `convertFileSrc`, asset scope
  ограничен `$APPDATA/audio/**` и `$APPDATA/voices/**`
  (`src-tauri/tauri.conf.json`). В DTO путей нет; исключения —
  `SettingsView.export.dir` (папка авто-экспорта) и
  `SettingsView.importFolder.dir` (папка входящих записей), выбранные
  пользователем в диалоге: это его настройка, а не внутреннее хранилище; в
  ошибках, событиях и логах пути не встречаются.

## 2. Команды

`database_error` возможен у любой команды с SQLite, `internal_error` — при сбое
`spawn_blocking`; ниже только специфичные коды. `()` в JS приходит как `null`.

### 2.1. Встречи и очередь — `src/features/meetings/api.ts`

| Команда | Аргументы (типы) | Возвращает | Коды ошибок | Frontend-обёртка | Что делает |
|---|---|---|---|---|---|
| `list_meetings` | — | `Vec<MeetingListItem>` | — | `listMeetings()` | Список встреч, новые первыми, с последней задачей. |
| `get_meeting` | `meeting_id: String` | `MeetingDetail` | `invalid_meeting_id`, `meeting_not_found` | `getMeeting()` | Карточка: метаданные, спикеры, транскрипт, задача. |
| `import_meeting` | `path: String` | `MeetingListItem` | `source_not_found`, `source_not_file`, `source_empty`, `audio_tool_missing`, `invalid_audio`, `audio_import_failed` | `importMeeting()` | ffmpeg-нормализация в `audio/<id>.wav` и запись встречи; путь выбирает пользователь. |
| `scan_import_folder` | — | `WatchScanResult` | — | `scanImportFolder()` | Сканирует выбранную папку входящих записей без рекурсии, обновляет `watched_files` по отпечатку и возвращает новые файлы; повторный запуск не наслаивается. |
| `import_from_watch` | `fingerprint: String`, `start: bool` | `MeetingDetail` | `import_dir_missing`, `source_not_found`, `source_not_file`, `watch_file_changed`, `watch_file_outside_folder`, `watch_file_not_new`, `audio_tool_missing`, `invalid_audio`, `audio_import_failed`, плюс коды запуска при `start = true` | `importFromWatch()` | Импортирует запись из папки входящих, помечает отпечаток `imported`; при `start` проверяет runtime и ставит pipeline job. Путь в ошибки не попадает. |
| `ignore_watched_file` | `fingerprint: String` | `()` | `source_not_found`, `watch_file_not_new` | `ignoreWatchedFile()` | Помечает запись `ignored`; повторно она не предлагается. |
| `start_meeting` | `meeting_id: String` | `MeetingDetail` | `invalid_meeting_id`, `meeting_not_found`, `meeting_not_startable`, `job_already_active`, `asr_not_configured`, `asr_model_missing`, `asr_model_corrupt`, `asr_engine_missing`, `diarizer_not_configured`, `asr_consent_required`, `meeting_busy` | `startMeeting()` | Проверяет runtime, ставит pending-задачу и будит worker. |
| `cancel_meeting` | `meeting_id: String` | `MeetingDetail` | `invalid_meeting_id`, `meeting_not_found`, `job_not_cancellable` | `cancelMeeting()` | Отменяет активную задачу и локальный ASR. |
| `reprocess_meeting` | `meeting_id: String` | `ReprocessResult` | `invalid_meeting_id`, `meeting_not_found`, `meeting_audio_missing`, `job_in_progress`, `meeting_busy`, `asr_not_configured`, `asr_model_missing`, `asr_model_corrupt`, `asr_engine_missing`, `diarizer_not_configured`, `asr_consent_required` | `reprocessMeeting()` | Сбрасывает транскрипт, кластеры и задачи, ставит заново; люди и профили остаются. |
| `delete_meeting` | `meeting_id: String`, `delete_speakers: bool` | `DeleteMeetingResult` | `invalid_meeting_id`, `meeting_not_found`, `meeting_busy`, `job_in_progress` | `deleteMeeting()` | Удаляет встречу, транскрипт, кластеры и аудио; при `delete_speakers` — ещё профили и карточки людей, которые говорили только в этой встрече. |
| `get_meeting_deletion_info` | `meeting_id: String` | `MeetingDeletionInfo` | `invalid_meeting_id`, `meeting_not_found` | `getMeetingDeletionInfo()` | Какие профили и люди можно удалить вместе с записью. |
| `meeting_audio_source` | `meeting_id: String` | `Option<String>` | `invalid_meeting_id` | `meetingAudioSource()` | Путь к WAV для `convertFileSrc` или `null`. |
| `export_meeting` | `meeting_id: String`, `directory: String`, `locale: String` | `ExportResult` | `invalid_meeting_id`, `meeting_not_found`, `meeting_busy`, `meeting_not_ready`, `export_inconsistent`, `export_directory_invalid`, `export_write_failed` | `exportMeeting()` | Пишет `transcript.json` v2 (`speakers[]`, `overlap`, `status`) и Markdown из одного снимка; возвращает только имена файлов. |
| `retry_auto_export` | `meeting_id: String` | `ExportResult` | `invalid_meeting_id`, `export_dir_missing`, `export_dir_unwritable`, `export_failed` | `retryAutoExport()` | Повторный экспорт встречи в сохранённую папку авто-экспорта; путь в ошибки не попадает. |

### 2.2. Спикеры и идентичность — `src/features/meetings/api.ts`

| Команда | Аргументы (типы) | Возвращает | Коды ошибок | Frontend-обёртка | Что делает |
|---|---|---|---|---|---|
| `assign_speaker` | `meeting_id: String`, `local_label: String`, `person_id: String` | `MeetingDetail` | `invalid_meeting_id`, `speaker_not_found`, `speaker_not_assignable`, `person_not_found`, `person_unavailable`, `voice_profile_missing` | `assignSpeaker()` | Привязывает кластер к существующему человеку по лучшему профилю. |
| `create_speaker_person` | `meeting_id: String`, `local_label: String`, `name: Option<String>` | `MeetingDetail` | `invalid_meeting_id`, `speaker_not_found`, `speaker_not_assignable`, `identity_not_ready` | `createSpeakerPerson()` | Создаёт человека для кластера и, если проходят пороги, профиль. |
| `rename_speaker_person` | `meeting_id: String`, `local_label: String`, `name: String` | `MeetingDetail` | `invalid_meeting_id`, `speaker_not_found`, `speaker_not_assignable`, `person_not_found`, `person_unavailable`, `invalid_name` | `renameSpeakerPerson()` | Переименовывает связанного человека, статус кластера не меняет. |
| `mark_speaker_unknown` | `meeting_id: String`, `local_label: String` | `MeetingDetail` | `invalid_meeting_id`, `speaker_not_found`, `speaker_not_assignable` | `markSpeakerUnknown()` | Помечает `needs_review`-кластер как `unknown`. |
| `merge_speakers` | `meeting_id: String`, `local_labels: Vec<String>` | `ClusterEditResult` | `invalid_meeting_id`, `speaker_not_found`, `speaker_not_mergeable`, `speaker_turns_overlap`, `model_mismatch`, `meeting_busy` | `mergeSpeakers()` | Сливает кластеры одной встречи и возвращает обновлённую карточку. |
| `split_speaker` | `meeting_id: String`, `local_label: String`, `ranges: Vec<TimeRangeInput>` | `ClusterEditResult` | `invalid_meeting_id`, `meeting_not_found`, `speaker_not_found`, `invalid_split_ranges`, `speaker_changed`, `model_mismatch`, `diarizer_not_configured`, `split_audio_unavailable`, `split_failed` | `splitSpeaker()` | Делит кластер по диапазонам, пересчитывая эмбеддинги из WAV. |
| `unmatch_speaker` | `meeting_id: String`, `local_label: String` | `MeetingDetail` | `invalid_meeting_id`, `speaker_not_found`, `speaker_not_linked`, `meeting_busy` | `unmatchSpeaker()` | Отвязывает кластер от человека и профиля, не удаляя их. |
| `search_people` | `meeting_id: String`, `local_label: String`, `query: String` | `Vec<PersonMatchView>` | `invalid_meeting_id`, `speaker_not_found` | `searchPeople()` | Ищет совместимых людей по имени/алиасу, до 20 результатов. |
| `add_speaker_profile` | `meeting_id: String`, `local_label: String` | `AddSpeakerProfileResult` | `invalid_meeting_id`, `speaker_not_found`, `person_unavailable`, `profile_not_eligible`, `profile_already_recorded` | `addSpeakerProfile()` | Пишет дополнительный голосовой профиль со связанного кластера. |

### 2.3. Справочник голосов — `src/features/people/api.ts`

| Команда | Аргументы (типы) | Возвращает | Коды ошибок | Frontend-обёртка | Что делает |
|---|---|---|---|---|---|
| `list_people` | `query: Option<String>` | `Vec<PersonListItem>` | — | `listPeople()` | Каталог людей с поиском по имени/алиасу; пустой запрос — все. |
| `get_person` | `person_id: String` | `PersonDetail` | `person_not_found`, `person_unavailable` | `getPerson()` | Карточка человека: профили и встречи с клипами. |
| `update_person` | `person_id: String`, `input: PersonUpdateInput` | `PersonDetail` | `person_not_found`, `person_unavailable`, `invalid_name`, `invalid_alias`, `invalid_color`, `invalid_notes` | `updatePerson()` | Меняет имя, алиасы, заметки, цвет; `nameScope` — `all`/`future`. |
| `merge_people` | `source_person_id: String`, `target_person_id: String` | `MergePeopleResult` | `person_not_found`, `same_person`, `person_unavailable` | `mergePeople()` | Вливает source в target, переносит профили и кластеры. |
| `delete_person` | `person_id: String` | `()` | `person_not_found`, `person_unavailable` | `deletePerson()` | Soft-delete человека, удаление профилей, деперсонализация кластеров и удаление `voices/<person_id>/`. |
| `list_voice_examples` | `person_id: String` | `VoiceExamplesView` | `person_not_found` | `listVoiceExamples()` | Сохранённые **Примеры голоса**: категория, качество, длительность, источник; без путей и эмбеддингов. |
| `ensure_voice_examples` | `person_id: String` | `VoiceExamplesView` | `person_not_found`, `internal_error` | `ensureVoiceExamples()` | Ленивое досоздание недостающих категорий из встреч, где ещё есть аудио; идемпотентно (`async`, `spawn_blocking`). |
| `voice_example_source` | `person_id: String`, `example_id: String` | `Option<String>` | `person_not_found` | `voiceExampleSource()` | Безопасный путь к WAV примера для `convertFileSrc` или `null`. |

### 2.4. Настройки, модели, диагностика — `src/features/settings/api.ts`

| Команда | Аргументы (типы) | Возвращает | Коды ошибок | Frontend-обёртка | Что делает |
|---|---|---|---|---|---|
| `runtime_status` | — | `RuntimeStatus` | — | `runtimeStatus()` (в `meetings/api.ts`) | Снимок готовности ASR/диаризации, версия, retention, ошибки. |
| `get_settings` | — | `SettingsView` | — | `getSettings()` | Полный экран настроек без ключа и секретов; путь папки экспорта — настройка пользователя (`SettingsView.export.dir`). |
| `probe_asr_models` | `input: AsrProbeInput` | `Vec<String>` | `invalid_asr_config`, `asr_probe_unauthorized`, `asr_probe_unsupported`, `asr_probe_failed` | `probeAsrModels()` | `GET {base}/models`; ключ write-only, ничего не сохраняет. |
| `save_asr_settings` | `input: AsrSettingsInput` | `SettingsView` | `invalid_asr_config`, `asr_engine_missing`, `asr_model_missing`, `asr_model_corrupt`, `secret_store_unavailable` | `saveAsrSettings()` | Сохраняет ASR, меняет клиент в runtime; отзыв согласия отменяет задачи. |
| `clear_asr_api_key` | — | `SettingsView` | `invalid_asr_config`, `asr_engine_missing`, `asr_model_missing`, `asr_model_corrupt`, `secret_store_unavailable` | `clearAsrApiKey()` | Удаляет ключ из keychain и пересобирает клиент. |
| `save_audio_retention` | `mode: RetentionMode`, `days: u32` | `SettingsView` | `invalid_retention_days` | `saveAudioRetention()` | Сохраняет режим (`keep`/`after_processing`/`days`) и дни; в не-`days` режимах очищает старые дедлайны. |
| `preview_retention_change` | `days: u32` | `RetentionPreview` | `invalid_retention_days` | `previewRetentionChange()` | Сколько встреч затронет новый срок. |
| `apply_retention_to_existing` | `days: u32` | `RetentionApplyReport` | `invalid_retention_days` | `applyRetentionToExisting()` | Применяет срок к существующим и чистит файлы. |
| `save_identity_settings` | `input: IdentitySettingsInput` | `SettingsView` | `invalid_identity_settings` | `saveIdentitySettings()` | Сохраняет пороги матчинга. |
| `save_export_settings` | `input: ExportSettingsInput` | `SettingsView` | `invalid_export_settings`, `export_dir_missing`, `export_dir_unwritable` | `saveExportSettings()` | Сохраняет папку авто-экспорта (`dir`: абсолютный путь или `null`), флаг `auto` и локаль `locale` (`ru`/`en`, по умолчанию `en`); папку выбирает диалог. |
| `save_import_folder` | `dir: Option<String>` | `SettingsView` | `import_dir_missing`, `import_dir_unreadable` | `saveImportFolder()` | Сохраняет папку входящих записей (`dir`: абсолютный путь или `null`); канонизирует путь, проверяет доступность; папку выбирает диалог. |
| `export_all_ready` | `directory: String`, `locale: String` | `ExportAllResult` (`exported`, `failed`, `error`) | `invalid_export_settings` | `exportAllReady()` | Разовая выгрузка всех готовых встреч в указанную папку; настройку не меняет; ошибки папки и отдельных встреч возвращаются в `error` как безопасный код. |
| `set_onboarding_completed` | `completed: bool` | `SettingsView` | — | `setOnboardingCompleted()` | Флаг завершённого онбординга. |
| `get_model_migration_preview` | `model_id: String` | `ModelMigrationPreview` | `model_unavailable`, `model_not_installed` | `getModelMigrationPreview()` | Что потребует миграция на другую embedding-модель. |
| `migrate_embedding_model` | `model_id: String`, `archive_missing_audio: bool` | `ModelMigrationReport` | `model_unavailable`, `model_not_installed`, `model_incompatible`, `model_migration_busy`, `model_migration_failed`, `model_already_active` | `migrateEmbeddingModel()` | Пересчитывает профили и переключает активную модель. |
| `download_model` | `id: String`, `on_event: Channel<DownloadEvent>` | `()` | `model_already_installed`, `model_not_downloadable`, `model_download_in_progress`, `model_download_cancelled`, `model_download_failed`, `model_checksum_mismatch` | `downloadModel()` | Качает опциональную модель; URL, размер и SHA-256 остаются в Rust. |
| `cancel_model_download` | `id: String` | `bool` | — | `cancelModelDownload()` | Просит остановить скачивание; `false`, если ничего не идёт. |
| `download_asr_model` | `id: String`, `on_event: Channel<DownloadEvent>` | `()` | `asr_model_not_downloadable`, `asr_model_already_installed`, `asr_model_in_progress`, `asr_model_download_cancelled`, `asr_model_download_failed`, `asr_model_corrupt` | `downloadAsrModel()` | Качает Whisper-модель по id из каталога. |
| `cancel_asr_model_download` | `id: String` | `bool` | — | `cancelAsrModelDownload()` | Останавливает скачивание Whisper-модели. |
| `delete_asr_model` | `id: String` | `()` | `asr_model_not_downloadable`, `asr_model_download_failed` | `deleteAsrModel()` | Удаляет скачанную модель; активная настройка очищается. |

### 2.5. Tauri-события (не команды)

| Событие | Payload | Когда |
|---|---|---|
| `auto-export-failed` | `{ meetingId, code }` (`AutoExportFailure`, camelCase; `code` — безопасный код без путей) | Сбой авто-экспорта после перехода встречи в `ready` и после переэкспорта (переименование, merge, split, unmatch, смена видимости имени). Фронт показывает тост с названием встречи и кнопкой «Повторить экспорт» (`retryAutoExport()`). |

## 3. DTO

Все типы — в `commands/dto.rs`, кроме входов настроек (`settings/input.rs`).
Типов `MeetingSummary`, `SpeakerDto`, `PersonDto`, `JobProgress` в коде нет:
используйте `MeetingListItem`, `SpeakerView`, `PersonView` и `JobView`
(`progress`, `createdAt`, `updatedAt`).

- Встречи: `MeetingListItem`, `JobView`, `MeetingView`, `SpeakerView`,
  `CandidateView`, `ExcerptView`, `TurnView`, `SegmentView` + `SegmentSpeakerView` (`similarity`, `suggested`,
  `belowThreshold`; `SegmentStatusView`: `ok`/`unknown_speaker`/`unintelligible`), `MeetingDetail`,
  `ClusterEditResult`, `ReprocessResult`, `MeetingDeletionInfo`,
  `DeletionPersonView`, `DeleteMeetingResult`, `ExportResult`; люди:
  `PersonListItem`, `PersonView`, `VoiceProfileView` (без эмбеддинга),
  `PersonDetail`, `PersonMeetingView`, `PersonClusterView`, `ClipView`,
  `MergePeopleResult`, `AddSpeakerProfileResult`, `VoiceExampleView`,
  `VoiceExamplesView`.
- Настройки: `SettingsView` → `AsrSettingsView`, `RetentionSettingsView`
  (`mode: keep|after_processing|days`, `days`, `maxDays`),
  `ExportSettingsView` (`dir`, `auto`, `locale`, `readyCount`, `dirAvailable`,
  `dirError`; `dirError` — безопасный код `export_dir_missing`/
  `export_dir_unwritable` или `null`), `ImportFolderSettingsView` (`dir`,
  `dirAvailable`, `dirError`, `newCount`, `extensions`), `ImportCandidateView`
  (`fingerprint`, `fileName`, `sizeBytes`, `modifiedAt`), `WatchScanResult`
  (`candidates`, `newCount`, `dirAvailable`, `dirError`), `IdentitySettingsView`, `ModelsView` +
  `ModelOptionView`, `AsrModelsView` + `AsrModelOptionView`, `DiagnosticsView`;
  отдельно `RuntimeStatus`, `ModelMigrationPreview`/`ModelMigrationReport`,
  `RetentionPreview`, `RetentionApplyReport`, `CleanupView`,
  `ExportAllResult`.
- Входы: `TimeRangeInput`, `PersonUpdateInput` (`nameScope`), `AsrProbeInput`
  (`apiKey` write-only), `AsrSettingsInput` (`apiKey`, `clearApiKey`),
  `ExportSettingsInput` (`dir`, `auto`, `locale`), `IdentitySettingsInput`.

Намеренно отсутствуют: `audio_path` и пути app-data/resource/моделей,
эмбеддинги и векторы, SQL и имена таблиц, ASR API key (только
`apiKeySet: bool`), endpoint и сообщения провайдера в `RuntimeStatus`, сырые
тексты ошибок, абсолютные пути экспорта (только имена). Исключения:
`meeting_audio_source` и `voice_example_source` (путь к WAV),
`SettingsView.asr.baseUrl` (своя настройка, не секрет),
`SettingsView.export.dir` и `SettingsView.importFolder.dir` (папки,
выбранные пользователем в диалоге).

Реэкспорт в `commands/mod.rs` неполный: `AsrSettingsView`, `AsrModelsView`,
`ModelOptionView`, `AsrModelOptionView`, `DiagnosticsView`, `ClipView`,
`NameScopeInput` и др. доступны только как `commands::dto::...`.

## 4. Коды ошибок

`UiErrorCode` (`commands/error.rs`) — 84 варианта в `snake_case`, лежат в
`{ code }`. Переводы — `errors.<code>` в `src/i18n/locales/ru.json` и
`src/i18n/locales/en.json` (наборы совпадают, проверяет `npm run i18n:check`).
На фронтенде есть ещё `unknown` (fallback `errorCodeFrom`) и `multiple_files`
(`ClientErrorCode`), которых в Rust нет.

| Код | Смысл |
|---|---|
| `invalid_meeting_id` / `meeting_not_found` | id не проходит формат `mtg_<uuid>`; встречи нет в базе. |
| `meeting_not_startable` / `meeting_audio_missing` | Статус не допускает очередь; нормализованный WAV удалён. |
| `job_already_active` / `job_in_progress` / `job_not_cancellable` | Активная задача уже есть; конвейер занят; отменять нечего. |
| `meeting_busy` / `meeting_not_ready` | Идёт обработка или миграция; экспорт только для `done`. |
| `database_error` / `internal_error` | Ошибка SQLite; непредвиденный сбой (детали скрыты). |
| `export_directory_invalid` / `export_write_failed` / `export_inconsistent` | Плохая папка; не удалось записать; данные транскрипта несогласованы. Коды ручного экспорта из карточки; не изменились в UX-014. |
| `export_dir_missing` / `export_dir_unwritable` / `export_failed` / `invalid_export_settings` | Сохранённая папка авто-экспорта исчезла; папка недоступна для записи; сбой записи авто-экспорта; некорректные настройки экспорта. |
| `import_dir_missing` / `import_dir_unreadable` | Папка входящих записей не задана, не найдена или не каталог; нет прав на чтение папки. |
| `watch_file_changed` / `watch_file_outside_folder` / `watch_file_not_new` | Файл изменился между сканированием и импортом; путь вне выбранной папки (или symlink); запись уже импортирована или пропущена. |
| `source_not_found` / `source_not_file` / `source_empty` | Файла нет; это не файл; файл пуст. |
| `audio_tool_missing` / `invalid_audio` / `audio_import_failed` | Нет ffmpeg/ffprobe; поток не распознан; ошибка I/O или нормализации. |
| `speaker_not_found` / `speaker_not_assignable` | Кластер не найден; его статус не допускает действие. |
| `speaker_not_mergeable` / `speaker_turns_overlap` / `invalid_split_ranges` | Нельзя слить; turn'ы пересекаются; диапазоны split некорректны. |
| `speaker_not_linked` / `speaker_changed` | Кластер не связан с человеком; кластер изменился между чтением и записью. |
| `model_mismatch` / `split_audio_unavailable` / `split_failed` | Модель эмбеддинга не та; нет WAV или диаризатора; ошибка инференса при split. |
| `person_not_found` / `person_unavailable` | Человека нет; он soft-deleted или объединён. |
| `voice_profile_missing` / `identity_not_ready` | Нет подходящего профиля; нет активной модели при наличии профилей. |
| `invalid_name` / `invalid_alias` / `invalid_color` / `invalid_notes` | Не проходят лимиты и формат `#RRGGBB`. |
| `same_person` / `profile_already_recorded` / `profile_not_eligible` | Слияние с собой; профиль с кластера уже записан; пороги или дубль запрещают профиль. |
| `asr_not_configured` / `diarizer_not_configured` | Не задан ASR; не заданы ONNX-модели диаризации. |
| `asr_engine_missing` / `asr_engine_failed` / `asr_timeout` | Нет `whisper-cli`; он упал; не уложился в лимит. |
| `asr_cancelled` / `asr_audio_invalid` | Распознавание отменено; WAV не читается. |
| `asr_model_missing` / `asr_model_corrupt` / `asr_model_already_installed` | Модель Whisper не скачана; повреждена; уже скачана. |
| `asr_model_not_downloadable` / `asr_model_in_progress` / `asr_model_download_cancelled` / `asr_model_download_failed` | Нельзя скачать; скачивание идёт; отменено; не удалось. |
| `invalid_asr_config` / `asr_consent_required` | Плохие URL/модель/язык/сборка клиента; для remote ASR нужно согласие. |
| `asr_probe_failed` / `asr_probe_unauthorized` / `asr_probe_unsupported` | Probe не прошёл; ключ отклонён; сервер не отдал список моделей. |
| `secret_store_unavailable` | Системный keychain недоступен. |
| `model_unavailable` / `model_not_installed` / `model_incompatible` | Id вне каталога; не установлена; размерность не совпала. |
| `model_migration_busy` / `model_migration_failed` / `model_already_active` | Идёт обработка/миграция; миграция упала; модель уже активна. |
| `model_already_installed` / `model_not_downloadable` / `model_download_in_progress` | Уже установлена; нельзя скачать; скачивание идёт. |
| `model_download_cancelled` / `model_download_failed` / `model_checksum_mismatch` | Отменено; не скачалось; SHA-256 не совпал. |
| `invalid_retention_days` / `invalid_identity_settings` | Некорректный срок хранения; некорректные пороги идентичности. |

Отдельно: `RuntimeStatus.asr_error`, `diarizer_error` и `SettingsView.asr.error`
— не `UiErrorCode`, а коды `RuntimeIssue` (`asr_build_failed`,
`asr_engine_missing`, `asr_model_missing`, `asr_model_corrupt`,
`model_not_installed`, `model_unavailable`, `model_incompatible`); переводятся
теми же ключами `errors.*`.

## 5. Как добавить команду

1. DTO в `commands/dto.rs` (`camelCase`, только безопасные поля) и входной тип
   с `Deserialize`.
2. Новый код в `UiErrorCode` (`commands/error.rs`), только если существующие не
   описывают ситуацию; добавь маппинг из ошибки модуля.
3. Функция в `commands/service.rs`: `&Database`/`&AudioImporter`/значения, без
   Tauri; бизнес-логика — в модуле (`audio`, `identity`, `queue`, `settings`,
   `export`, `retention`).
4. Команда в `commands/mod.rs` (`#[tauri::command]`, `tauri::State`,
   `ensure_valid_id`; тяжёлое — `async` + `spawn_blocking`) и регистрация в
   `lib.rs` → `invoke_handler`.
5. Обёртка в `src/features/<area>/api.ts`, тип в соседнем `types.ts`; `invoke`
   вызывается только из `api.ts`.
6. Ключ `errors.<code>` сразу в `ru.json` и `en.json`.
7. Тест: сервисный — в `commands/tests.rs` с in-memory SQLite; фронтовый — с
   моком `invoke`. Проверки: `npm run ci`, `cargo fmt/clippy/test`.

## 6. Чего нельзя делать

- Возвращать абсолютные пути, `audio_path`, пути к моделям и ресурсам.
  Исключения только два — существующие `meeting_audio_source` и
  `voice_example_source` для `convertFileSrc`.
- Отдавать сырые тексты ошибок, SQL, имена таблиц, сообщения провайдера;
  возвращать эмбеддинги и профили как массивы чисел.
- Возвращать API-ключи, даже маскированные; только `apiKeySet: bool`.
- Добавлять URL ASR в новые DTO. `SettingsView.asr.baseUrl` — существующее
  осознанное исключение, расширять его нельзя. Расширять fs scope и Tauri
  capabilities тоже нельзя: asset protocol — только `$APPDATA/audio/**` и
  `$APPDATA/voices/**` (примеры голоса).
- Делать в команде бизнес-логику, SQL или чтение произвольного файла по пути
  из UI (пути принимают только импорт и экспорт после диалога).
- Переименовывать или удалять команды и коды ошибок без одновременной правки
  `api.ts`/`types.ts`/i18n: имена — часть IPC-контракта.
