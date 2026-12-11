# MeetingMemory — план создания OSS-продукта

Дата: 2026-12-03
Статус: черновик, пересмотрен после уточнения ядра продукта
Связанный проект: `meeting-worker` (не трогаем, остаётся рабочим инструментом)

---

## 1. Суть

**MeetingMemory** — кросс-платформенное десктоп-приложение, которое превращает
запись созвона в структурированный транскрипт с **устойчивыми личностями
спикеров**.

Ключевая идея: транскрипция — commodity, её умеют все. Ценность в том, что
**один и тот же человек получает один и тот же ID во всех записях**. Пользователь
один раз подписывает голос, и дальше приложение само узнаёт его в следующих
созвонах.

```
audio
  ├─ ASR (любой провайдер): текст + таймкоды слов
  └─ локальная диаризация: кто когда говорил
        └─ эмбеддинг на каждого спикера
              └─ реестр голосов → spk_0007 (стабильный глобальный ID)
                    └─ выравнивание текста по turn'ам
                          └─ экспорт JSON / Markdown
```

Почему диаризация и эмбеддинги — **свои, локальные**, а не провайдерские:

- у каждого ASR-провайдера свои метки (`SPEAKER_A`, `speaker_0`, `A`), они не
  переносятся между встречами и между провайдерами;
- сквозная идентичность требует собственного хранилища эмбеддингов и своей
  логики сопоставления;
- это позволяет менять ASR-провайдера без потери истории спикеров;
- работает офлайн и не зависит от чужих ключей.

### Что делает приложение

1. Импорт аудио/видео.
2. ASR через OpenAI-совместимый API (локальный или облачный — на выбор).
3. Локальная диаризация: разбиение на реплики и кластеры спикеров.
4. Эмбеддинг каждого кластера → поиск в реестре → старый ID или новый `spk_XXXX`.
5. Экран проверки спикеров: послушать вырезку, подписать имя, слить/разделить.
6. Экспорт транскрипта со спикерами в JSON и Markdown.

### Что приложение НЕ делает (v0.1)

- Не генерирует саммари, решения и задачи. Данные экспортируются, анализ делает
  агент пользователя. Анализ внутри — опционально в v0.2.
- Не хранит данные в облаке.
- Не требует аккаунта.
- Не пытается быть «лучшим ASR» — провайдер заменяем.

### Платная модель не рассматривается

В приложении не будет платных функций, подписок, тарифов, платных версий,
аккаунтов, биллинга и шлюзов оплаты — ни в v0.1, ни позже. Все функции
бесплатны.

«Подписка» в обсуждениях — только внешняя подписка пользователя на
Codex/Claude/другого агента. Приложение её не продаёт, не проверяет и не
проксирует. Пользователь может подключить свой API-ключ или локальную
модель — это его прямые отношения с провайдером, вне приложения.

---

## 2. Границы со старым проектом

### Что НЕ переносим

- Python-код, тесты, `runs/`, `data/speakers/`.
- Git-историю — новый репозиторий с чистого листа.
- Инфраструктурные документы (`HERMES_*`, `DEPLOY_UBUNTU.md`, `PHASE4_NETWORK.md`).
- Реальные записи и голосовые эмбеддинги.
- Привязку к Hermes, Obsidian, Yandex Disk.

### Что переносим как идеи

- Выравнивание слов ASR по turn'ам диаризации (merge по временному перекрытию).
- Идею реестра голосовых профилей и выбора «хороших» сегментов для профиля.
- Схемы `transcript.json` и `meeting.json` (адаптируем).
- Grounded-цитаты — для будущего анализа (v0.2).
- Глоссарий и hotwords — v0.2.

### Независимость

Новый проект полностью независим: отдельный каталог, репозиторий, история,
задачи и CI. В `meeting-worker` не появляется ни одной задачи или коммита по
новому продукту.

---

## 3. Аудитория и сценарий

**Кто:** тимлиды, продакты, разработчики, консультанты, все, кто регулярно
созванивается с одними и теми же людьми и хочет накапливать историю.

**Сценарий v0.1:**

1. Пользователь ставит приложение (`.msi` / `.dmg` / `.AppImage`).
2. Указывает локальный ASR-endpoint (или облачный ключ — опционально).
3. Перетаскивает запись.
4. Получает транскрипт с кластерами спикеров.
5. Приложение показывает: «Похоже на голос spk_0003 (Person A), уверенность 0.91».
6. Пользователь слушает вырезку, подтверждает имя или создаёт нового человека.
7. Экспортирует JSON/Markdown и отдаёт своему агенту для саммари и задач.

**Ключевой цикл продукта:** чем больше записей, тем точнее узнавание и тем
ценнее история. Это накопительный эффект, которого нет у обычных транскрибаторов.

---

## 4. Архитектура

### Стек

- **Tauri 2** — оболочка, файлы, keychain, автообновление.
- **React 19 + TypeScript + Vite** — UI.
- **Tailwind + shadcn/ui**, **zustand**, **react-i18next** (RU + EN).
- **SQLite** через `rusqlite` (feature `bundled`) в Rust; миграции —
  `rusqlite_migration`. Доступ к БД остаётся в Rust, WebView не получает SQL.
- **Rust** — тяжёлые локальные вычисления: ONNX-инференс, аудио, импорт
  через бандленную LGPL-пару `ffmpeg`/`ffprobe` (в dev — системную).
- **ONNX Runtime 1.23** — диаризация и эмбеддинги; динамическая загрузка,
  бандлится в релиз вместе с базовыми моделями.
- **OS keychain** через `keyring` — только API-ключ ASR (TASK-020); настройки и
  эмбеддинги остаются в SQLite.

### Слои

```
UI (React)
  └─ stores / hooks
       └─ core (TypeScript, чистые функции)
            └─ schemas/     zod-схемы артефактов
       └─ platform (Tauri commands)
            ├─ asr/         HTTP к OpenAI-совместимому endpoint
            ├─ diarize/     ONNX: сегментация + эмбеддинги + кластеризация
            ├─ ffmpeg/      нормализация аудио
            ├─ align/       слова ↔ turn'ы (Rust, ADR 0003)
            ├─ identity/    реестр, матчинг и ручные решения (Rust, ADR 0002, 0007)
            ├─ export/      transcript.json v2 → transcript.md (Rust, ADR 0010, 0016)
            ├─ queue/       jobs, прогресс, ретраи (Rust, ADR 0004)
            ├─ retention/   дедлайны аудио и cleanup (Rust, ADR 0005)
            ├─ voices/      примеры голоса: WAV + JSON в voices/ (ADR 0015)
            ├─ settings/    настройки, keychain, каталог моделей (ADR 0011)
            ├─ runtime.rs   управляемый ASR/диаризатор без перезапуска
            ├─ commands/    безопасные DTO и Tauri-команды (ADR 0006)
            └─ worker/      фоновый поток queue::run_next и retention (ADR 0006)
```

Правило: бизнес-логика — в `core`, без импортов Tauri. Тяжёлое — в Rust.
`identity`, `align`, `queue`, `export` и `settings` в v1 — исключения,
зафиксированные ADR 0002, 0003, 0004, 0010 и 0011: они пишут в SQLite,
читают `words_json`, работают с keychain/моделями или строят внешний контракт
и нужны фоновому пайплайну, поэтому живут в Rust.
`src/core/align` и `src/core/render` не создаются: Markdown для экспорта
рендерится из того же Rust-снимка, что и JSON.

Локальная БД открывается в Tauri `setup` в `app_data_dir`/`meetingmemory.sqlite3`.
Одно соединение `rusqlite::Connection` живёт в `std::sync::Mutex`; миграции
встроены в бинарник, номер схемы — `PRAGMA user_version`. Для v1 этого
достаточно: UI пока не обращается к БД, а тяжёлая очередь появится в TASK-013.
SQL, кодек эмбеддингов и ID-аллокатор не утекают во frontend.

Импорт записи (TASK-008) вынесен в Rust-модуль `audio`. Он запускает системные
`ffprobe`/`ffmpeg` без shell, проверяет наличие аудиодорожки и длительность,
нормализует звук в mono/16 kHz/16-bit PCM WAV и атомарно сохраняет его в
`app_data_dir/audio/<meeting_id>.wav`. Исходный файл не копируется и не
удаляется; Tauri-команд и UI для импорта пока нет.

ASR-адаптер (TASK-009) вынесен в Rust-модуль `asr` и работает только при
явной конфигурации через `MEETINGMEMORY_ASR_URL`; без неё приложение не
создаёт клиент и не отправляет аудио. Клиент делает multipart-запрос к
OpenAI-совместимому `/audio/transcriptions`, принимает `verbose_json` со
словами или сегментами и возвращает `Transcription`. Он не пишет в БД:
`segments.local_label` появляется только после диаризации. Ключ хранится
только в памяти, `http` разрешён лишь для loopback, редиректы отключены.
Tauri-команд и UI для ASR пока нет.

Диаризация (TASK-010) вынесена в Rust-модуль `diarize`. Он загружает
`pyannote/segmentation-3.0` и WeSpeaker ResNet34-LM в ONNX Runtime через
крейт `ort` с `load-dynamic`: библиотека ONNX Runtime берётся из
`ORT_DYLIB_PATH`, модели — из `MEETINGMEMORY_DIARIZATION_*`, ничего не
скачивается. Модуль считает kaldi-fbank на чистом Rust, кластеризует
эксклюзивные сегменты AHC (cosine, average linkage), возвращает turn'ы,
центроиды и `quality` кластеров. В БД, identity, UI и очередь он не пишет;
без env-конфигурации `Option<Diarizer>` в state остаётся `None`.

Сопоставление (TASK-011) вынесено в Rust-модуль `identity`
(`src-tauri/src/identity/`). `register_diarization` проверяет встречу и
`Diarization`, пишет кластеры в `meeting_speakers`, матчит центроиды против
`voice_profiles` по `docs/core-identity.md` §3.2 и создаёт/возвращает
`spk_XXXX`. Кластеры, люди, профили и история пишутся одной транзакцией;
`active_model` выставляется при первой регистрации. Профиль, созданный для
кластера, сразу участвует в матчинге следующих кластеров той же встречи.
Tauri-команд, state и UI модуль не добавляет; ошибка повторной регистрации —
`MeetingAlreadyRegistered`. Причины реализации в Rust, а не в
`src/core/identity`, — `docs/adr/0002-identity-in-rust.md`.

Выравнивание (TASK-012) вынесено в Rust-модуль `align`
(`src-tauri/src/align/`). `align_transcription` берёт слова ASR, а без
word timestamps — целые `AsrSegment` провайдера, назначает каждую единицу
одному turn'у по перекрытию с tie-break `docs/speaker-identity.md` §9 и
собирает реплики по смене говорящего/перекрытия и паузе > 700 мс,
атрибутируя слова коротким окнам (ADR 0016). `persist_alignment`
проверяет встречу и зарегистрированные `local_label`, затем заменяет
`segments` встречи одной транзакцией. Tauri-команд, state и UI модуль не
добавляет; причины — `docs/adr/0003-word-alignment-in-rust.md`.

Очередь (TASK-013) вынесена в Rust-модуль `queue`
(`src-tauri/src/queue/`). `jobs` в SQLite хранят тип `pipeline`, статус,
прогресс, попытки и время следующего ретрая; одна встреча имеет не больше
одного активного job. Стадии `preparing → transcribing → diarizing →
matching → aligning → done` обновляют прогресс, ошибки ретраятся с
экспоненциальной задержкой, отмена действует между стадиями, а job,
оставшийся `running` после падения, при старте возвращается в очередь или
завершается как `failed`. `PipelineExecutor` изолирует ASR и ONNX-диаризацию
от тестов; `LocalPipeline` связывает их с `identity` и `align`. Tauri-команд
и UI у очереди нет; причины — `docs/adr/0004-queue-in-rust.md`.

Retention аудио (TASK-014, UX-012) вынесен в Rust-модуль `retention`
(`src-tauri/src/retention/`). `deadline_for` считает канонический UTC-дедлайн
для новой встречи только в режиме `days`, `cleanup` удаляет просроченный WAV
из app data `audio/`, очищает `audio_path` и убирает осиротевшие `.wav` и
старые `.wav.part`. По умолчанию действует `keep`: аудио не удаляется
автоматически; доступны также `after_processing` (удаление после успешной
обработки) и `days` (`1..=3650`). Режим хранится в `settings` рядом с
`audio_retention_days` без миграции схемы; старые значения читаются
совместимо (`N > 0` → `days`, отсутствие/`0` → `keep`). Встречи с активным
job, `imported` и `processing` пропускаются. Путь строится из проверенного
`meeting_id`, а не из `audio_path`, поэтому внешние файлы и symlink не
затрагиваются. Cleanup вызывается в Tauri `setup` и раз в 6 часов в worker;
`after_processing` добавляет точечное удаление после коммита `ready`.
Причины — `docs/adr/0005-audio-retention-in-rust.md`.

Первый пользовательский мост (TASK-015) вынесен в Rust-модули `commands` и
`worker` (`src-tauri/src/commands/`, `src-tauri/src/worker/`, ADR 0006).
`commands` содержит безопасные DTO, коды ошибок и сервисы импорта, списка,
карточки, запуска, отмены, audio source и runtime status; Tauri-команды —
тонкий слой над сервисами. `worker` — один фоновый поток, который после
`app.manage` вызывает синхронный `queue::run_next`, ждёт `Condvar` при `Idle`
и просыпается по `Worker::notify` после `enqueue`/`cancel`. Импорт генерирует
`mtg_` + UUID v4, нормализует WAV существующим `AudioImporter`, пишет
`meetings` и проставляет дедлайн retention. Frontend получает только DTO без
`audio_path`, эмбеддингов, SQL, URL и ключей. Прогресс обновляется polling'ом
раз в секунду, пока есть активная работа; аудио играет через штатный asset
protocol со scope `$APPDATA/audio/**`, примеры голоса — `$APPDATA/voices/**`.
Причины — ADR 0006 и 0015.

Проверка спикеров (TASK-016) добавлена в `identity/manual` и расширила
`commands`: `assign_existing_person`, `create_person_for_cluster`,
`rename_linked_person` и `mark_unknown` читают настройки и активные профили,
считают косинус в Rust и пишут кластер, человека, профиль и историю одной
транзакцией. Tauri-команды `assign_speaker`, `create_speaker_person`,
`rename_speaker_person`, `mark_speaker_unknown` и `search_people` — тонкий
слой над сервисами и возвращают свежий `MeetingDetail` или список
`PersonMatchView`. Вырезка для прослушивания — диапазон времени до 8 секунд
внутри самого длинного turn'а, а не новый аудиофайл. Причины —
`docs/adr/0007-speaker-review-in-rust.md`.

Справочник людей (TASK-017) добавлен в `identity/people.rs` и расширил
`commands`: поиск по имени/алиасам, карточка, редактирование
имени/алиасов/заметок/цвета, merge людей, удаление по приватности и
`add_profile_for_cluster`. Все записи идут одной транзакцией: профили,
кластеры, `people` и история не расходятся. Tauri-команды `list_people`,
`get_person`, `update_person`, `merge_people`, `delete_person` и
`add_speaker_profile` — тонкий слой над сервисами. Новых миграций нет.
Причины и правила — `docs/adr/0008-people-directory-in-rust.md`.

Управление кластерами (TASK-018) добавлено в `identity/clusters.rs` и
расширило `diarize`/`align`/`db`: merge 2–16 кластеров одной встречи, split
по границам turn'ов с пересчётом эмбеддингов диапазонов из WAV
(`Diarizer::embed_ranges`) и unmatch существующего матча. Все операции пишут
кластеры, `segments` и историю одной транзакцией, проверяют активный job
(`meeting_busy`) и после merge/split заново матчат новые кластеры, но не
создают людей и профили автоматически. Tauri-команды `merge_speakers`,
`split_speaker` (async + `spawn_blocking`) и `unmatch_speaker` возвращают
`ClusterEditResult` или свежий `MeetingDetail`. Причины —
`docs/adr/0009-cluster-edits-in-rust.md`.

Автообновление (TASK-021) — инфраструктурный плагин, а не бизнес-логика:
`tauri-plugin-updater` и `tauri-plugin-process` подключены в Rust и JS,
capabilities ограничены `updater:allow-check`,
`updater:allow-download-and-install` и `process:allow-restart`. Вызовы
инкапсулированы в `src/features/updates/`: raw-объект `Update`, `rawJson`, URL
и подпись не покидают модуль, release notes очищаются и рендерятся как plain
text, ошибки маппятся в стабильные коды. Канал — GitHub Releases с
`latest.json`, endpoint из `tauri.conf.json`, подпись minisign обязательна;
приватный ключ и пароль — только в GitHub Actions secrets. Автопроверка
выполняется один раз за запуск только в production, ручная — в настройках;
установка при активном job требует подтверждения, очередь восстанавливается
через `recover_interrupted`. Новых Rust-команд, миграций и настроек нет.

### Пайплайн

1. **Импорт** — ffmpeg приводит к mono/16 kHz WAV.
2. **ASR** — OpenAI-совместимый `/v1/audio/transcriptions`, word timestamps если
   провайдер отдаёт.
3. **Диаризация** — локально: сегментация речи → эмбеддинги → кластеризация.
   Результат: turn'ы `[start, end, local_speaker]`.
4. **Сопоставление** — эмбеддинг кластера против реестра, косинусное сходство,
   порог. Выше порога — существующий `spk_XXXX`; ниже — новый.
5. **Выравнивание** — слова ASR раскладываются по turn'ам (перекрытие по
   времени), получается транскрипт с репликами.
6. **Проверка** — UI: прослушать вырезку, подписать, слить, разделить.
7. **Экспорт** — JSON + Markdown.

### Ключевые решения по идентичности

- `spk_XXXX` — глобальный ID, не зависит от встречи и провайдера.
- `people` — организационный слой (имя, алиасы, заметки), может быть не привязан
  к голосу.
- Один человек может иметь несколько голосовых профилей (разные микрофоны,
  периоды времени). Профиль — не человек.
- Матчинг хранится с уверенностью и историей; ошибочный матч можно отменить.
- Слияние/разделение кластеров не переписывает историю, а создаёт новую версию
  связей.

### Очередь

Таблица `jobs`: `type`, `meeting_id`, `status`, `progress`, `error`, `attempts`,
`next_retry_at`. Стадии: `preparing → transcribing → diarizing → matching →
aligning → done`. Очередь реализована в TASK-013 (`src-tauri/src/queue/`,
ADR 0004):

- один активный job на встречу; повторный `enqueue` возвращает
  `JobAlreadyActive`;
- `attempts` считает начатые прогоны, максимум 3; ошибка переводит job в
  `failed` с `next_retry_at` и экспоненциальной задержкой 30 с → 60 с → …,
  но не больше 30 мин;
- после исчерпания попыток job и встреча становятся `failed`; успех — job
  `done`, встреча `ready`;
- отмена (`cancelled`) возможна для `pending`, `running` и ждущего ретрая
  job; выполнение прерывается между стадиями, встреча возвращается в
  `imported`;
- при старте приложения `running` job'ы, оставшиеся после падения,
  возвращаются в очередь (`next_retry_at = now`) или завершаются `failed`,
  если попытки уже исчерпаны;
- повторный прогон идемпотентен: зарегистрированные кластеры не создаются
  заново, выравнивание заменяет `segments` встречи;
- Tauri-команд, UI и фонового цикла в TASK-013 нет: `run_next` вызывается
  программно/тестами, запуск воркера из UI — TASK-015.

---

## 5. Данные и схемы

### SQLite

```
meetings(id, title, started_at, duration_ms, status, language,
         asr_provider, asr_model, audio_path, audio_delete_after,
         diarization_model, diarization_version)
people(id, display_name, aliases_json, notes, color, created_at,
       merged_into, deleted_at)
voice_profiles(id, person_id, embedding, dim, model, model_version,
               source_meeting_id, speech_ms, samples, quality, status,
               created_at, rejected_at)
meeting_speakers(id, meeting_id, local_label, turns_json, speech_ms, samples,
                 embedding, dim, model, model_version, quality,
                 profile_id, person_id, confidence, runner_up, margin,
                 candidates_json, status, link_source, superseded_by_json,
                 created_at, updated_at)
speaker_link_history(id, at, action, actor, meeting_speaker_id,
                     person_id, payload_json)
segments(id, meeting_id, start_ms, end_ms, local_label, text, words_json)
analyses(id, meeting_id, ...)          -- v0.2
jobs(id, meeting_id, type, status, progress, error, attempts,
     next_retry_at, created_at, updated_at)
settings(key, value_json)
id_sequences(entity, next_value)
```

Схема создаётся миграцией `src-tauri/migrations/0001_init.sql`; TASK-016
добавил миграцию `0002_speaker_samples.sql` (`meeting_speakers.samples`), а
TASK-019 — `0003_meeting_provenance.sql` (`meetings.diarization_model` и
`meetings.diarization_version`, nullable; старые встречи остаются с `NULL`).
`settings`
хранит каждое значение как JSON-текст, `id_sequences` — монотонные счётчики
`person`/`voice_profile`/`meeting_speaker` (`spk_`, `vp_`, `ms_`). Время в
репозиториях не читается: `created_at`/`updated_at`/`at` передаёт вызывающий.
Точные поля, статусы и инварианты — `docs/speaker-identity.md` §2, §6.
Сегментные эмбеддинги в v1 не хранятся: только центроид кластера и профиля.
С TASK-011 `settings.active_model` инициализируется при первой регистрации
диаризации, а `voice_profiles.samples` получает число эксклюзивных сегментов
центроида, не число turn'ов. С TASK-016 `meeting_speakers.samples` хранит то
же число для кластера: регистрация пишет его из `Cluster.samples`, а ручное
создание профиля копирует в `voice_profiles.samples`. У старых строк v1
значение `0` — восстановить его невозможно.

С TASK-012 таблицу `segments` пишет `align::persist_alignment`: он проверяет
существование встречи и регистрацию всех `local_label` в `meeting_speakers`,
затем заменяет все реплики встречи через `SegmentsRepo::replace_for_meeting`
в одной транзакции. Пустое выравнивание очищает старые реплики; при ошибке
проверки или вставки прежние реплики не меняются. `align` не вызывает ASR и
диаризацию, не делает матчинг и не меняет `meetings.status` — это TASK-013.

С TASK-013 таблицу `jobs` ведёт `queue`: `claim_ready` атомарно переводит
`pending` или готовый к ретраю job в `running` и увеличивает `attempts`;
`updated_at`/`next_retry_at` — канонические UTC-строки, которые сравниваются
лексикографически. `meetings.status` меняется вместе с job в одной
транзакции: `processing` при claim, `ready` при `done`, `failed` после
исчерпания попыток, `imported` при отмене. ASR-провайдер, модель и язык
сохраняются в `meetings` после успешного `transcribing`.

С TASK-014 `retention` читает режим и `audio_retention_days` из `settings`
(по умолчанию `keep`, аудио не удаляется) и удаляет нормализованный WAV,
когда режим `days` и `audio_delete_after` истёк, встреча находится в `ready`
или терминальном `failed`, а активного job нет. После успешного unlink или подтверждённого
отсутствия файла `meetings.audio_path = NULL`; `audio_delete_after` остаётся
аудитом. Транскрипт, `segments`, эмбеддинги, `meeting_speakers`,
`voice_profiles`, `people`, `jobs` и история не меняются. Orphan-скан удаляет
`audio/<id>.wav` без ссылки в БД и `.wav.part` старше 24 часов; symlink,
каталоги, вложенные пути и незнакомые имена игнорируются.

С TASK-015 WebView не получает SQL, `audio_path`, эмбеддинги, URL endpoint'а и
ключи. Команды возвращают `MeetingListItem`, `MeetingDetail`, `SpeakerView`,
`SegmentView`, `JobView` и `RuntimeStatus` в `camelCase`. `audio_available`
означает `meetings.audio_path IS NOT NULL`, а команда `meeting_audio_source`
дополнительно проверяет регулярный файл `audio/<meeting_id>.wav` и строит путь
из проверенного ID. Ошибки моста — `UiError { code }`, без текста и путей;
`jobs.error` показывается только как диагностика и уже санитизирован очередью.
С TASK-016 `SpeakerView` дополнительно содержит `id`, `profile_id`,
`quality`, `margin`, `candidates` (с именами), `excerpt` и
`profile_eligibility`; `PersonMatchView` отдаёт только `person_id`, имя, цвет
и score. Ни эмбеддинги, ни профильные векторы, ни `audio_path`, ни SQL во
frontend не попадают. Спикеры сортируются по первому turn'у и `local_label`,
а не по порядку `ms_`-ID.

С TASK-017 `SpeakerView` содержит `profile_add` (`available`, `recorded`,
`not_linked`, `similarity_high`, `speech_too_short`, `quality_too_low`,
`model_mismatch`), а справочник отдаёт `PersonListItem`, `PersonDetail`,
`VoiceProfileView`, `PersonClusterView` и `PersonMeetingView`. Эмбеддинги,
профильные векторы, `audio_path`, SQL, URL ASR и ключи не сериализуются;
`source_meeting_id` — непрозрачный ID. Новые коды ошибок — `same_person`,
`invalid_alias`, `invalid_color`, `invalid_notes`, `profile_already_recorded`,
`profile_not_eligible`. `UiError` остаётся `{ code }`.

С TASK-018 `SpeakerView` дополнительно содержит `turns` (`startMs`/`endMs`) —
границы для диалога разделения, а результат merge/split — `ClusterEditResult
{ detail, localLabels }`. `merge_speakers` возвращает новый `local_label`,
`split_speaker` — список новых меток. Эмбеддинги диапазонов, SQL, `audio_path`
и пути к моделям не сериализуются. Новые коды ошибок — `meeting_busy`,
`speaker_not_mergeable`, `speaker_turns_overlap`, `invalid_split_ranges`,
`speaker_not_linked`, `speaker_changed`, `model_mismatch`,
`split_audio_unavailable`, `split_failed`.

С TASK-019 пайплайн после успешной диаризации пишет
`meetings.diarization_model` и `meetings.diarization_version`; повторный прогон
заполняет провенанс старой встречи, если кластеры уже зарегистрированы.
Экспорт возвращает DTO `ExportResult { jsonFile, markdownFile }` — только
имена файлов, без абсолютных путей. Новые коды ошибок — `meeting_not_ready`,
`export_directory_invalid`, `export_write_failed`, `export_inconsistent`;
`UiError` остаётся `{ code }`.

С TASK-020b добавлена metadata-only команда `probe_asr_models`: она делает
`GET {base}/models` и возвращает только отсортированный `Vec<String>`.
Probe не отправляет аудио, не создаёт job, не пишет в SQLite и не меняет
keychain; write-only ключ из `AsrProbeInput` не сохраняется. URL строится тем
же правилом, что и transcription endpoint: хвостовой
`/audio/transcriptions` отрезается, `/models` добавляется к базовому пути.
Поддержаны ответы `data[].id`, `models[].id`, массив строк и `data` из строк;
неизвестный формат — `asr_probe_unsupported`, а не пустой успех. Новые коды —
`asr_probe_failed`, `asr_probe_unauthorized`, `asr_probe_unsupported`; `UiError`
остаётся `{ code }`. Список моделей живёт только в состоянии формы, не
кэшируется и не переживает перезапуск.

С TASK-020 `settings` дополнительно хранит `onboarding_completed`,
`asr_provider`, `asr_base_url`, `asr_model`, `asr_language` и
`asr_cloud_consent`; API-ключ в SQLite не пишется и живёт только в OS keychain.
`SettingsView` отдаёт URL ASR (без credentials/query/fragment), `apiKeySet`,
источник (`database`/`environment`/`none`), режим (`local`/`remote`/
`not_configured`), retention, пороги идентичности, каталог моделей без путей и
диагностику. `RuntimeStatus` расширен `asrMode`, `asrConsentRequired`,
`activeEmbeddingModel`, `modelsReady`, `migrating`, `staleProfiles`,
`onboardingCompleted`, `asrError` и `diarizerError`. Ключ не попадает ни в
один DTO, `Debug`, лог или ошибку. Новые коды ошибок — `invalid_asr_config`,
`asr_consent_required`, `secret_store_unavailable`, `model_unavailable`,
`model_not_installed`, `model_incompatible`, `model_migration_busy`,
`model_migration_failed`, `invalid_retention_days`,
`invalid_identity_settings`, `model_already_active`.

### `transcript.json` (v1)

Схема: `docs/schemas/transcript.schema.json`, пример:
`docs/schemas/examples/transcript.example.json`.

```
{
  "version": 1,
  "generator": {
    "app", "app_version",
    "asr": { "provider", "model", "version" },
    "diarization": { "model", "version" },
    "embedding": { "model", "version", "dim" }
  },
  "meeting": {
    "id", "title", "date", "started_at", "duration_ms", "language"
  },
  "speakers": [{
    "local_label": "SPK_00",
    "id": "spk_0007",
    "name": "Person A",
    "status": "auto",
    "speech_ms": 920000,
    "confidence": 0.91,
    "suggested_id": null,
    "profile_id": "vp_0007"
  }],
  "segments": [{
    "start_ms", "end_ms", "text",
    "speakers": [{"person_id": "spk_0007", "name": "Person A", "similarity": 0.91}],
    "overlap": false,
    "status": "ok",
    "words": []
  }]
}
```

Требования к экспорту:

- `speakers[].id` стабилен между встречами; `segments[].speakers[].person_id`
  ссылается на него (или `null`, если имя не назначено).
- `name` — null, если не подписан или сходство ниже `score_review`; это
  нормальное состояние, не ошибка.
- `segments[].status` — `ok` / `unknown_speaker` / `unintelligible`;
  `overlap = speakers.length > 1`. Deprecated `person_id` у спикера удалён в
  v2.
- `segments[]` отсортированы по `start_ms`/`end_ms`; `words`
  сохраняются с `text`/`start_ms`/`end_ms`/`confidence`, без слов — `[]`;
  слово не выходит за границы реплики.
- В JSON есть `generator` (версия приложения, модель ASR, модель и версия
  диаризации, модель/версия/размерность эмбеддингов) и канонический UTC
  `exported_at` — чтобы агент понимал происхождение данных.
- Markdown — детерминированный рендер из JSON на RU/EN, не отдельная
  генерация; `exported_at` и `generator` в него не попадают.
- В файле нет путей, аудио, эмбеддингов и ASR-меток провайдера.

### Совместимость с агентами

Экспорт проектируется как контракт: один файл `transcript.json` + один
`transcript.md` на встречу. Агент пользователя (Claude, Codex, что угодно)
читает их и делает саммари, решения, ADR, поиск. Приложению для этого не нужен
LLM.

---

## 6. Ключевые алгоритмы

### Импорт и нормализация (TASK-008)

- `ffprobe` читает длительность, формат и аудиодорожку исходного файла;
  файлы без аудио и с невалидной длительностью отклоняются.
- `ffmpeg` приводит запись к mono/16 kHz/`pcm_s16le` WAV:
  `-vn -ac 1 -ar 16000 -c:a pcm_s16le -f wav`.
- Выход пишется в `<meeting_id>.wav.part`, проверяется повторным `ffprobe`
  и атомарно переименовывается в `audio/<meeting_id>.wav`.
  Существующий файл не перезаписывается.
- Ошибки инструментов не содержат абсолютных путей; source/target
  заменяются на `<path>`.
- Импорт не выбирает ASR, не диаризует и не пишет в БД: он возвращает
  `ImportedAudio` с путём, длительностью и исходным форматом/кодеком.
- Релиз использует бандленную статическую LGPL-пару ffmpeg/ffprobe
  (`externalBin`); dev — системные `ffmpeg`/`ffprobe` из PATH либо
  `MEETINGMEMORY_FFMPEG`/`MEETINGMEMORY_FFPROBE`. Подпись — в релизном
  workflow.

### ASR-адаптер (TASK-009)

- Endpoint задаётся переменными `MEETINGMEMORY_ASR_URL`,
  `MEETINGMEMORY_ASR_MODEL`, опционально `_LANGUAGE`, `_API_KEY`,
  `_PROVIDER`. Без URL клиент не создаётся; провайдер по умолчанию не
  выбирается.
- Запрос — multipart `POST <base>/audio/transcriptions` с
  `response_format=verbose_json`, `timestamp_granularities[]=word` и
  языком, если он известен. Файл отправляется потоково как `audio.wav`.
- Если провайдер явно отверг параметр word timestamps (400/422), делается
  одна повторная попытка без него. Внешние ретраи и очередь — TASK-013
  (`queue`).
- Ответ без слов принимается: сегменты сохраняются как fallback,
  `word_timestamps = false`; слова из сегментов не синтезируются.
- Секунды конвертируются в миллисекунды, `end_ms` не меньше `start_ms`;
  `probability` попадает в `Word.confidence`.
- Ошибки не содержат endpoint и ключ: тело провайдера обрезается,
  control-символы удаляются, чувствительные значения заменяются.
- URL: `https` везде, кроме loopback; credentials/query/fragment
  запрещены, редиректы отключены. Лимиты upload/response и таймауты
  настраиваются.
- Модуль не пишет в БД и не выравнивает слова по turn'ам; запись и
  выравнивание выполняют `queue` и `align` (TASK-012/TASK-013).

### Диаризация (локально)

Реализовано в TASK-010 (`src-tauri/src/diarize/`):

- Сегментация: `pyannote/segmentation-3.0` → ONNX, окно 10 с, шаг 1 с,
  7-классовый powerset (до 3 локальных спикеров в окне).
- Эмбеддинги: WeSpeaker ResNet34-LM VoxCeleb, ONNX, 256-мерный; front-end —
  kaldi-fbank на чистом Rust (80 mel, 25/10 мс, Hamming, `dither=0`,
  `snip_edges`, CMN), сверен с torchaudio эталоном.
- Кластеризация: намеренный **over-cluster**: AHC, cosine, average linkage,
  порог расстояния 0.5. Кластеры ≥ 30 с речи считаются основными; короткие
  не сливаются автоматически (см. §8 ADR).
- Сегменты с перекрытием > 20 % или короче 0.8 с не участвуют в центроиде;
  они приклеиваются к ближайшему центроиду при cos ≥ 0.5, иначе попадают в
  `SPK_UNKNOWN`.
- `quality` кластера — mean cos эксклюзивных сегментов к центроиду; при их
  отсутствии 0. Сегментные эмбеддинги не возвращаются и не хранятся.
- Метки детерминированы: основные кластеры сортируются по первому turn'у и
  получают `SPK_00`, `SPK_01`, …; `SPK_UNKNOWN` — последний.
- ONNX Runtime загружается динамически (`ort`, `load-dynamic`,
  `ORT_DYLIB_PATH`); модели задаются путями
  `MEETINGMEMORY_DIARIZATION_SEGMENTATION_MODEL` и
  `MEETINGMEMORY_DIARIZATION_EMBEDDING_MODEL`. TASK-022 бандлит ORT и две
  базовые модели; альтернативные модели скачиваются только по явному
  действию пользователя.
- Модуль не пишет в БД, не матчит профили и не выравнивает слова; это
  TASK-011/TASK-012.

Кандидаты из spike (для истории):

- **sherpa-onnx** — C++/ONNX, Apache-2.0, есть готовые модели.
- **pyannote.audio** через Python sidecar — качественно, но тяжёлая упаковка.
- **ONNX своими руками** — выбранный вариант: сегментация + WeSpeaker +
  собственная кластеризация.
- **Облачная диаризация + локальные эмбеддинги** — fallback, не для MVP.

### Сопоставление голосов

- Косинусное сходство между эмбеддингом кластера и профилями.
- v1: `score ≥ 0.80` и `margin ≥ 0.10` → авто-матч; `0.70–0.80` — предложение
  и `needs_review`; ниже — новый `spk_XXXX`.
- Авто-матч только для кластеров и профилей `≥ 120 с` чистой речи и
  `quality ≥ 0.60`; `< 30 с` профиль не создаётся.
- Кластер без кандидата (`score < 0.70`) получает новый `spk_XXXX` даже при
  30–120 с или низком качестве, но без профиля. `needs_review` остаётся только
  при кандидате, stale-профилях или чужой модели; иначе новый голос не
  появляется в «Людях».
- Минимальная длительность речи для надёжного профиля (короткие реплики не
  создают профиль).
- Нормализация эмбеддингов; хранение модели и версии, которой он посчитан.
- При смене модели эмбеддингов — явная миграция: старые профили `stale`, новые
  встречи считаются новой моделью; `spk_XXXX` сохраняются. Пока есть `stale`,
  авто-создание нового человека отключено.
- Сегментные эмбеддинги в v1 не хранятся; split требует исходное аудио.

Реализовано в TASK-011 (`src-tauri/src/identity/`):

- `math::cosine`/`l2_normalize`/`round6` валидируют конечность, длину и
  ненулевую норму; ошибки не содержат векторов.
- `matching::match_cluster` воспроизводит порядок проверок
  `docs/core-identity.md` §3.2, считает `person_score`/`runner_up`/`margin`,
  отдаёт до `top_candidates` разных людей и детерминированно сортирует их.
- `registry::register_diarization` пишет `meeting_speakers`, `people`,
  `voice_profiles` и `speaker_link_history` одной транзакцией. `active_model`
  выставляется при первой регистрации; при непустом реестре без
  `active_model` возвращается `ActiveModelMissing`.
- Новый профиль сразу попадает в живой реестр текущего прогона: следующий
  кластер той же встречи может сматчиться на него.
- `SPK_UNKNOWN` с нулевым центроидом не сравнивается и остаётся
  `unknown`/`needs_review` без профиля.
- Merge/split/unmatch/merge people, Tauri-команды, UI и очередь не входят;
  `src/core/identity` остаётся заглушкой (ADR 0002).

Полные правила — `docs/speaker-identity.md` §4–8.

### Выравнивание слов по turn'ам (TASK-012)

Реализовано в TASK-012 (`src-tauri/src/align/`, ADR 0003):

- Источник выбирается по данным: непустые `Transcription.words` важнее
  сегментов провайдера; без слов используется fallback на целые
  `AsrSegment`; текст без слов и сегментов — `NoTimedContent`; полностью
  пустой вход — пустое выравнивание.
- Для единицы и turn'а
  `overlap = max(0, min(word.end, turn.end) - max(word.start, turn.start))`.
  Выбирается максимальный overlap; при равенстве — ранний `start_ms`, затем
  меньший `local_label`, затем меньший индекс turn'а. Перекрывающиеся turn'ы
  допустимы.
- Слово без перекрытия прикрепляется к ближайшему turn'у при разрыве
  ≤ `WORD_SNAP_GAP_MS = 1000`; более далёкое слово отбрасывается и попадает
  в `stats.dropped_items`.
- Новая реплика начинается при смене `local_label` или паузе
  `next.start_ms - previous.end_ms > SEGMENT_PAUSE_MS = 1500`; смена turn'а
  при той же метке реплику не разрывает. `start_ms`/`end_ms` — по словам,
  текст — trimmed слова через пробел, `words` сохраняются с `confidence`.
  При `end_ms <= start_ms` ставится `start_ms + 1`.
- Fallback: каждый `AsrSegment` — одна реплика с `words = []`; он не
  дробится и не склеивается, назначение — по тем же перекрытию/snap.
- `persist_alignment` пишет реплики одной транзакцией, идемпотентен и
  проверяет регистрацию `local_label`; статус встречи, jobs и история не
  меняются.

Видимый результат: `Alignment` с `AlignedSegment` и статистикой
`input_items`/`assigned_items`/`dropped_items`/`segments`/`source`.
Tauri-команд и UI для выравнивания пока нет.

### Очередь и пайплайн (TASK-013)

Реализовано в TASK-013 (`src-tauri/src/queue/`, ADR 0004):

- `enqueue` создаёт `jobs.type = "pipeline"` для встречи в статусе `imported`
  или `failed`; вторая активная задача на ту же встречу отклоняется.
- `claim_next` атомарно берёт `pending` или готовый к ретраю job, переводит его
  в `running`, увеличивает `attempts`, сбрасывает прогресс и ставит встрече
  `processing`.
- `stage` пишет прогресс `preparing 0.00 → transcribing 0.05 → diarizing 0.45
  → matching 0.80 → aligning 0.90`; `complete` ставит `1.0` и `done`.
- `fail` при `attempts < max_attempts` пишет `failed` и `next_retry_at`
  (30 с, 60 с, … до 30 мин); после исчерпания попыток job и встреча —
  `failed`. Ошибка хранится очищенной от control-символов и обрезанной до
  500 символов.
- `cancel` переводит `pending`/`running`/ждущий ретрая job в `cancelled` и
  возвращает встречу в `imported`; стадии проверяют отмену в начале каждой
  стадии, текущий ASR-запрос или проход диаризации не прерывается.
- `recover_interrupted` при старте приложения возвращает `running` job'ы в
  `failed` с `next_retry_at = now` (или сразу в терминальный `failed`, если
  попытки исчерпаны) и согласует `meetings.status`.
- `PipelineExecutor` даёт тестам синтетические `Transcription` и
  `Diarization`; `LocalPipeline` вызывает настроенные `AsrClient` и
  `Diarizer`. Совпадение и выравнивание идут через `identity` и `align`.
- Повторный прогон идемпотентен: если у встречи уже есть кластеры,
  регистрация пропускается, а для выравнивания берутся сохранённые turn'ы;
  `persist_alignment` заменяет `segments` целиком.

Tauri-команд, UI и постоянного фонового цикла нет: `run_next` вызывается
программно, запуск воркера из интерфейса — TASK-015. При старте выполняется
только восстановление прерванных job'ов.

### Retention аудио (TASK-014, UX-012)

Реализовано в TASK-014 и расширено в UX-012 (`src-tauri/src/retention/`,
ADR 0005 и его addendum):

- Режим хранения — `settings.audio_retention_mode`:
  `keep | after_processing | days`; свежая установка и отсутствие ключа
  означают `keep`. Старые установки читаются совместимо: `audio_retention_days
  > 0` → `days`, отсутствие ключа дней или `0` → `keep`. `audio_retention_days`
  хранится как JSON-число и нужен только в `days` (`1..=3650`); отсутствие
  ключа в `days` даёт исторические 7 дней, битое значение — ошибку.
- Значение — только default для новых встреч; `audio_delete_after` конкретной
  встречи авторитетен. Смена режима на `keep`/`after_processing` очищает
  старые дедлайны, возврат в `days` без preview/apply ничего не удаляет.
- `deadline_for(now, mode, days)` возвращает канонический UTC-дедлайн
  `now + days * 24 ч` только в `days`; в `keep`/`after_processing` — `None`.
  Невалидное время и значение вне `1..=3650` — типизированная ошибка.
- `cleanup` удаляет WAV по дате только в `days` у встреч в `ready` или
  терминальном `failed`, где `audio_delete_after <= now`, а активного job нет.
  `imported`, `processing`, `pending`/`running` и job, ждущий ретрая,
  пропускаются. Встречи без дедлайна и с невалидным дедлайном не трогаются.
- `after_processing` удаляет полное аудио точечно после коммита `ready`,
  читая режим в момент завершения; ошибка удаления не роняет джобу.
  Переобработка снова удаляет после успеха.
- Порядок: unlink файла, затем очистка `audio_path` в короткой транзакции.
  Отсутствующий файл — успех (`missing`); ошибка unlink оставляет запись для
  следующего запуска. Повторный cleanup идемпотентен.
- Путь строится из проверенного `meeting_id` внутри `audio/`, а не из
  `audio_path`. Удаляются только регулярные файлы; symlink, каталоги и
  внешние пути пропускаются.
- Orphan-скан удаляет `<id>.wav` без ссылки в БД; `<id>.wav.part` — только
  старше 24 часов. `.part` свежее суток, незнакомые имена, подкаталоги и
  symlink остаются.
- Cleanup вызывается в Tauri `setup` после `recover_interrupted`
  best-effort и раз в 6 часов из worker, не прерывая запуск. Каталог
  `voices/` с **Примерами голоса** не затрагивается. После удаления аудио
  split кластера недоступен до повторного импорта.

### Импорт и пользовательский сценарий (TASK-015)

- Импорт из системного диалога или drag-and-drop: один файл, фильтры
  mp3/m4a/wav/ogg/flac/mp4/mov/webm. `AudioImporter` пишет
  `audio/<mtg_uuid>.wav`, затем создаётся строка `meetings` со статусом
  `imported`, заголовком из `file_stem` (control-символы удалены, длина
  ≤ 200) и дедлайном retention. Исходный файл не копируется и не удаляется.
- После импорта frontend вызывает `start_meeting`; без ASR или диаризатора
  job не создаётся, встреча остаётся `imported` и видна с кнопкой запуска.
  Ошибка вставки в БД удаляет только что созданный WAV best-effort.
- `start_meeting` разрешён для `imported`/`failed`, повторный запуск при
  активном job — `job_already_active`; `ready`/`processing` —
  `meeting_not_startable`. `cancel_meeting` отменяет активный job и
  возвращает встречу в `imported`; отмена cooperative.
- Список сортируется по `started_at DESC`, показывает заголовок, дату,
  длительность, статус, прогресс, стадию и попытки. Карточка показывает
  метаданные, спикеров с именами или `local_label`, ASR-провайдера/модель,
  дедлайн аудио и транскрипт. Клик по реплике перематывает `<audio>` и
  подсвечивает её; `timeupdate` обновляет активную реплику.
- Аудио отдаётся через asset protocol (`$APPDATA/audio/**`); примеры голоса —
  через `$APPDATA/voices/**`. Если файл удалён retention, плеер скрыт,
  показывается сообщение, транскрипт остаётся.
- Polling `list_meetings`/`get_meeting` раз в секунду работает только при
  активном job или `processing`; повторные запросы не накладываются.

### Проверка спикеров (TASK-016)

- Блок проверки встроен в карточку встречи между метаданными и транскриптом.
  Для каждого кластера показаны статус, локальная метка или имя, длительность
  речи, качество, кандидаты и вырезка.
- Вырезка — диапазон до 8 секунд внутри самого длинного turn'а кластера.
  Rust возвращает `start_ms`/`end_ms`, frontend перематывает существующий
  `<audio>` и ставит паузу на `end_ms`; новые файлы не создаются, asset
  protocol не расширяется. После удаления WAV кнопка недоступна, транскрипт и
  проверка работают.
- `auto` подтверждается существующим человеком (`confirmed`, `link_source =
  user`, история `match`). `needs_review` можно перевести в `confirmed` через
  кандидата/поиск, в `new` через создание человека или в `unknown`; «Пропустить»
  не пишет историю.
- Подтверждение пересчитывает score на сервере по активному совместимому
  профилю той же тройки `model`/`model_version`/`dim`. Score от клиента не
  принимается; человек без такого профиля недоступен.
- Новый человек создаётся с `status = new` и `link_source = user`. Профиль
  пишется только при `speech_ms >= min_speech_profile_ms`,
  `quality >= quality_profile_min` и совпадении модели с `active_model`;
  иначе человек создаётся без профиля, и UI объясняет причину.
- Имя связанного человека меняется отдельной командой: статус `confirmed`
  или `new` сохраняется, в историю пишется `rename`.
- Merge/split кластеров и отмена матча реализованы в TASK-018 (ADR 0009);
  алиасы и справочник людей — в TASK-017 (ADR 0008).

### Справочник людей (TASK-017)

Реализовано в `src-tauri/src/identity/people.rs` (ADR 0008):

- Поиск по имени и алиасам — в Rust через `to_lowercase().contains`, потому
  что SQLite `LIKE` не складывает регистр кириллицы. Список сортируется по
  отображаемому имени (CI), затем по `id`, лимит — 200.
- Карточка показывает имя, алиасы, заметки, цвет, профили (модель, версия,
  `speech_ms`, `samples`, качество, статус, источник) и встречи с кластерами.
  Эмбеддинги и `audio_path` не покидают Rust.
- Редактирование очищает имя/алиасы/заметки/цвет; имя ≤ 200, алиас ≤ 200 и
  32 штуки без дублей (CI), заметки ≤ 4000, цвет `#RRGGBB` в верхнем регистре.
  Смена имени пишет `rename` с `meeting_speaker_id = NULL`; остальные поля
  историю не пишут.
- Merge переносит профили всех статусов и не-`superseded` кластеры, наследует
  имя пустому целевому, добавляет имя и алиасы источника (CI, ≤ 32), очищает
  источник и ставит `merged_into`. Лимит активных профилей применяется по
  `quality × speech_ms`; лишние становятся `rejected` с `profile_limit`.
- Удаление физически удаляет профили, обезличивает не-`superseded` кластеры,
  очищает PII, мягко удаляет `people` и пишет `person_delete` со счётчиками.
  Текст `segments` и история не меняются.
- Дополнительный профиль создаётся только из связанного кластера при
  совпадении `active_model`, гейтах речи/качества и score `< 0.80`; повторная
  команда возвращает `ProfileAlreadyRecorded`. `meeting_speakers.profile_id`
  не меняется.
- Экран «Справочник голосов» — вторая вкладка без react-router; после
  мутаций вызывается `refreshSelected` открытой встречи, чтобы имя спикера
  обновилось сразу.
- Карточка показывает до трёх **Примеров голоса** с плеером; хранение,
  нарезка и жизненный цикл — UX-021 ниже, показ — UX-019.

### Примеры голоса (UX-021 / UX-019)

Реализовано в `src-tauri/src/voices/` (ADR 0015):

- Владелец — **Человек**. Файлы лежат в `voices/<spk_XXXX>/`: версионированный
  `manifest.json` и до трёх `<example_id>.wav`; SQLite и миграции не меняются.
- Категория считается по `quality` **Кластера**: «отлично» `>= 0.75`,
  «хорошо» `0.55–0.75`, «плохо» `< 0.55`. Из turn'ов кластера вычитаются
  пересечения с другими живыми кластерами; берётся самый длинный непрерывный
  участок не короче 3 с, длинный обрезается центральными 8 с. Реплики не
  склеиваются.
- Замена внутри категории: сначала приоритет у `source_profile_id`, которого
  ещё нет среди примеров (разные микрофоны), затем выше `quality`, затем
  длиннее фрагмент.
- Пайплайн создаёт примеры после выравнивания и до `ready`; ошибка нарезки не
  валит job. `ensure_voice_examples` идемпотентно досоздаёт недостающие
  категории из встреч, где аудио ещё есть. Переобработка заменяет примеры
  своей встречи; merge/split/unmatch кластеров удаляют примеры затронутых
  `source_cluster_id`; merge людей переносит примеры и применяет лимит;
  удаление человека удаляет каталог. Retention сканирует только `audio/`.
- Плеер использует asset protocol `$APPDATA/voices/**`; путь строит
  `voice_example_source` из проверенных `person_id`/`example_id`. В DTO нет
  путей и эмбеддингов; показываются категория, длительность, источник,
  `quality`, имя/`spk_XXXX` и play/pause.

### Управление кластерами (TASK-018)

Реализовано в `src-tauri/src/identity/clusters.rs` (ADR 0009):

- Merge принимает 2–16 активных кластеров одной встречи с одинаковой тройкой
  `model`/`model_version`/`dim` и непересекающимися turn'ами. Новый кластер
  получает объединённые turn'ы, сумму `speech_ms`/`samples`, минимум
  `quality` и L2-нормализованный центроид, взвешенный по `speech_ms`.
  Источники становятся `superseded`, `segments` переподписываются на новую
  метку.
- Split принимает 2–16 непрерывных диапазонов по границам turn'ов, каждый
  ≥ 1 с речи. Эмбеддинг и quality каждого диапазона считаются из аудио
  (`Diarizer::embed_ranges`), реплики распределяются по новым кластерам, а
  fallback-реплика без слов целиком уходит в диапазон с максимальным
  перекрытием. Без аудио/диаризатора/совместимой модели split недоступен.
- После merge/split матчинг запускается заново: `auto` пишет `match` и
  связывает существующий профиль, `needs_review` показывает кандидатов,
  `unknown` остаётся без ссылок. `New` намеренно не создаёт `spk_`/`vp_`.
- Unmatch переводит `auto`/`confirmed`/`new` в `rejected`, очищает ссылки и
  скоринги, не удаляет человека, профиль и транскрипт и пишет `unmatch` с
  предыдущими значениями. Повторный unmatch — ошибка.
- Все операции запрещены при активном job (`meeting_busy`); split
  перепроверяет кластер после инференса (`speaker_changed`). Метки
  `SPK_{n:02}` выделяются по максимальному суффиксу, `superseded` не
  переиспользуются.

### Экспорт `transcript.json` + `transcript.md` (TASK-019)

Реализовано в `src-tauri/src/export/` (ADR 0010):

- `build_export` читает встречу, последний job, активные кластеры, людей,
  реплики и `active_model` одним `db.with_conn`-снимком. Экспорт разрешён
  только при `meetings.status = ready` и отсутствии активного job:
  иначе `meeting_not_ready` или `meeting_busy`. Экспорт ничего не пишет в БД.
- JSON — ровно схема v1: `version`, `exported_at`, `generator`, `meeting`,
  `speakers`, `segments`. `generator.asr` берётся из `meetings`, диаризация —
  из нового провенанса (`diarization = null` для старых встреч), эмбеддинги —
  из активных кластеров или `settings.active_model`. Все кластеры обязаны
  иметь одинаковую тройку `model`/`model_version`/`dim`.
- `superseded`-кластеры исключаются. `auto`/`confirmed`/`new` получают
  `id = person_id`, `needs_review` — `suggested_id`, `unknown`/`rejected` —
  `null`-ссылки. Висячая метка реплики, слово вне границ реплики, удалённый
  человек и прочие нарушения дают `export_inconsistent`, а не повреждённый
  файл.
- Markdown — чистая детерминированная функция от JSON и локали (`ru`/`en`):
  заголовок, метаданные, легенда спикеров, реплики
  `[ЧЧ:ММ:СС] Имя: текст`. Переводы строк и Markdown-спецсимволы
  схлопываются/экранируются; `exported_at` и `generator` в Markdown не
  попадают.
- `write_export` пишет `<meeting_id>.transcript.json` и
  `<meeting_id>.transcript.md` в выбранный каталог: сначала оба `.part`, затем
  переименование; symlink, каталог или нерегулярный файл на месте цели
  отклоняются (`export_directory_invalid`). Абсолютные пути не покидают Rust.
- UI: кнопка «Экспорт» у готовой встречи, выбор каталога через уже
  разрешённый `dialog:allow-open`, локализованные успех и ошибки, сброс
  сообщения при смене встречи. Новых зависимостей и прав нет.

### Настройки, runtime и миграция моделей (TASK-020)

`settings` в Rust — единственный источник истины. Сохранение ASR сначала
валидирует endpoint/provider/model/language, обновляет keychain, строит новый
`AsrClient` и только затем пишет БД и меняет `Runtime`; при ошибке старое
состояние остаётся. Worker берёт `Arc<AsrClient>`/`Arc<Diarizer>` из runtime на
каждую итерацию, поэтому новые настройки применяются к следующему job без
перезапуска. `setup` собирает runtime best-effort и не падает на невалидной
конфигурации.

Удалённый ASR (не-loopback host) допускается только по `https` и требует
`asr_cloud_consent`. `start_meeting` возвращает `asr_consent_required`, пока
согласие не дано; отзыв согласия отменяет pending/running/retry-waiting job'ы.
UI различает `local`, `remote` и `not_configured`; футер и баннер не утверждают
«всё локально» при удалённом endpoint.

Каталог моделей фиксирован: pyannote segmentation-3.0 и три совместимых
эмбеддинга (WeSpeaker ResNet34-LM 256, CAM++ 512, ERes2NetV2 192). Пути ищутся
в env → app data `models/` → resources; symlink, каталог и пустой файл
отбрасываются; во frontend уходят только id, подпись, версия, dim, лицензия,
`installed`, `compatible`, `bundled`, `downloadable`, `licenseUrl` и размер.
Базовые модели бандлятся; CAM++/ERes2NetV2 скачиваются только по явному
действию с проверкой SHA-256.

Смена `active_model` — явная миграция после preview. Она проверяет отсутствие
активных job'ов, берёт эксклюзивную блокировку пайплайна, пишет `active_model`
и `model_migration`, переводит активные профили другой тройки в `stale`,
пересчитывает доступные профили через `Diarizer::embed_ranges` и пишет
историю. Профили с подтверждённо отсутствующим аудио архивируются только по
флагу `archiveMissingAudio`; кластеры, `segments` и старые связи не
переписываются. Повторный запуск идемпотентен.

Retention: сохранение режима и дней не удаляет файлы. Preview/apply доступны
только для `days` и пересчитывают дедлайны (`old_deadline − old_days +
new_days`, база — `now` при отсутствии дедлайна); busy-встречи пропускаются,
после apply выполняется один cleanup. В `keep`/`after_processing` дедлайны
очищаются при сохранении. Worker раз в 6 часов при простое вызывает cleanup;
таймер монотонный, `now` — канонический RFC 3339.

### Подключение ASR и выбор модели (TASK-020b)

Реализовано в `src-tauri/src/asr/probe.rs` и `commands`:

- `AsrProbe::new(base_url, api_key)` переиспользует правила `AsrConfig`:
  `https` везде, `http` только для loopback, credentials/query/fragment
  запрещены; redirects отключены, timeout 10 с, ответ ограничен 1 МиБ,
  User-Agent `MeetingMemory/<version>`.
- `models_endpoint` отрезает хвостовой `/audio/transcriptions` (с учётом
  trailing slash) и добавляет `/models`; host-only URL даёт `/models`.
- `GET /models` передаёт `Authorization: Bearer <key>` только при наличии
  ключа; ключ берётся из write-only поля, затем из keychain, затем из env.
  Probe не вызывает `POST /audio/transcriptions` и не пишет в БД/keychain.
- `parse_models` принимает `{"data":[{"id":…}]}`, `{"models":[{"id":…}]}`,
  `["…"]` и `{"data":["…"]}`. ID очищаются от control-символов, обрезаются до
  128 символов, дедуплицируются, сортируются и ограничиваются 200 моделями;
  неизвестный формат — `asr_probe_unsupported`.
- Статусы маппятся в коды: 401/403 — `asr_probe_unauthorized`, 404/405 и
  неизвестный JSON — `asr_probe_unsupported`, сеть/timeout/5xx —
  `asr_probe_failed`; URL, ключ и тело провайдера не попадают в `Debug`,
  логи и ошибки.
- UI и онбординг используют один `AsrForm`: кнопка «Проверить подключение»
  заполняет `<select>` реально доступных моделей; сохранённая модель
  остаётся выбранной с пометкой, если её нет в списке; `/models` или пустой
  список переключают на ручной ввод с объяснением; ошибки показывают
  локализованный код, «Повторить» и раскрываемую инструкцию. Язык — селект
  (`auto`, 12 кодов и «Другой…»); provider фиксирован как
  `openai-compatible`.
- Проверка разрешена и для удалённого endpoint: это не отправка аудио. UI
  явно пишет об этом, а `start_meeting` по-прежнему требует
  `asr_cloud_consent`. Сохранение настроек не требует успешного probe, а
  список моделей не сохраняется. Базовые модели и ONNX Runtime входят в
  релиз; альтернативные модели скачиваются по явному действию. Выбора
  ONNX-файлов в UI нет.

### Подсказка имени по обращениям (v0.2)

- Детерминированный поиск обращений в репликах: «Person A, …», «спасибо,
  Person B», «коллеги».
- Кандидат привязывается к спикеру, к которому обращаются, а не к говорящему.
- Запуск по кнопке, результат — предложение, не автозамена.

---

## 7. Безопасность и приватность

- По умолчанию всё локально: аудио, эмбеддинги, транскрипты.
- Эмбеддинги — биометрические данные; только локальная SQLite, без облака и
  телеметрии.
- Ключи (если облако) — в OS keychain, не в SQLite и не в логах.
- Экран согласия перед первой отправкой аудио в облако.
- Индикатор «локальный режим» в UI.
- Телеметрии нет.
- Экспорт не содержит путей, эмбеддингов и системной информации.
- Аудио удаляется по retention (по умолчанию `keep` — не удалять; также
  `after_processing` и `days`); удаляется только нормализованный WAV в app
  data `audio/`, `audio_path` становится `NULL`, а транскрипт, эмбеддинги,
  профили и примеры голоса остаются. После удаления аудио split и
  переобработка недоступны. Политика и безопасное удаление —
  `docs/adr/0005-audio-retention-in-rust.md`.
- WebView не получает `audio_path`, SQL, эмбеддинги, URL ASR и ключи. Путь
  для проигрывания возвращают только `meeting_audio_source` и
  `voice_example_source`, собранные из проверенных `meeting_id`,
  `person_id` и `example_id`; asset protocol ограничен `$APPDATA/audio/**` и
  `$APPDATA/voices/**`, а symlink, каталоги и файлы вне этих каталогов не
  отдаются. Ошибки команд содержат только стабильный код (ADR 0006).
- Проверка спикеров не отдаёт эмбеддинги и профильные векторы: score, качество,
  кандидаты и диапазон вырезки считаются в Rust. Вырезка не сохраняется
  отдельным файлом и после retention аудио становится недоступной
  (ADR 0007).
- Удаление человека удаляет его голосовые профили, обезличивает
  не-`superseded` кластеры (`person_id = null`, `profile_id = null`,
  `status = unknown`, `candidates = []`), очищает PII в `people` и мягко
  помечает строку удалённой. Текст транскрипта остаётся, история хранит только
  ID и счётчики (ADR 0008). Справочник людей отдаёт только безопасные DTO без
  эмбеддингов и путей.
- Merge/split/unmatch не отдают во WebView эмбеддинги, SQL, `audio_path` и
  пути к моделям. Split пересчитывает эмбеддинги диапазонов внутри Rust;
  `SpeakerView.turns` содержит только миллисекунды, а история хранит ID, числа
  и диапазоны. После merge/split люди и профили не создаются автоматически
  (ADR 0009).
- Экспорт отдаёт только `transcript.json` v1 и `transcript.md` в выбранный
  пользователем каталог. В файлах нет `audio_path`, эмбеддингов, `turns`,
  SQL, URL ASR, ключей и абсолютных путей; `Debug` агрегатов не печатает
  текст транскрипта и имена, ошибки — только `{ code }`, а `ExportResult`
  содержит имена файлов. Висячие ссылки и удалённый человек останавливают
  экспорт (`export_inconsistent`) вместо утечки или повреждения контракта
  (ADR 0010).
- TASK-020b уточняет приватность: проверка списка моделей — metadata-only.
  Она не отправляет аудио, не создаёт job, не пишет в SQLite/keychain и не
  требует `asr_cloud_consent`, даже для удалённого endpoint. В логах,
  `Debug` и ошибках нет URL, ключа и тела провайдера; UI получает только
  стабильный код и локализованную инструкцию. Список моделей не сохраняется
  и не кэшируется; согласие на отправку аудио по-прежнему проверяется в
  `start_meeting`.

- TASK-021 уточняет приватность обновлений: автопроверка идёт только за
  публичным `latest.json` в GitHub Releases и не отправляет аудио, ID встреч,
  имена, эмбеддинги, настройки или телеметрию. Подпись бандла проверяется
  встроенным публичным ключом; неподписанный или подменённый артефакт
  отклоняется. Приватный ключ, пароль и сертификаты не попадают в git, логи и
  артефакты; WebView не получает raw-объект `Update`, URL, подпись или
  `rawJson`. Заметки о релизе — недоверенный plain text с лимитом длины и без
  HTML/Markdown-исполнения. Установка поверх активной очереди требует
  подтверждения, а очередь восстанавливается при следующем запуске. Откат —
  только новой версией, без автоматического downgrade.
- TASK-020 уточняет приватность: URL ASR виден только на экране настроек
  (`SettingsView.asr.baseUrl`, без credentials/query/fragment), API-ключ
  никогда не сериализуется и хранится только в OS keychain. Удалённый
  endpoint требует явного согласия; пока его нет, запуск возвращает
  `asr_consent_required`, а отзыв согласия отменяет активные job'ы. Футер и
  баннер показывают local/remote/not configured. Каталог моделей не отдаёт
  абсолютные пути и имена файлов, а миграция не раскрывает эмбеддинги
  (ADR 0011).

---

## 8. Open-source упаковка

### Репозиторий

```
meetingmemory/
  package.json           # один корневой npm-пакет, без монорепо
  index.html
  vite.config.ts
  tsconfig.json
  src/                   # React 19 + TypeScript
    core/                # схемы, align, identity, render (чистый TS)
    components/ui/       # shadcn/ui
    i18n/                # RU + EN
    stores/              # zustand
  src-tauri/             # Rust: ONNX, ffmpeg, SQLite, keychain
  docs/
    adr/
    speaker-identity.md
    core-identity.md
    schemas/              # JSON Schema + примеры
    privacy.md
  tasks/
  scripts/                # служебные проверки (i18n)
  spike/                  # spike-код, в продукт не переносится
  .github/
```

Tauri-приложение лежит в корне репозитория: это упрощает Vite и shadcn/ui
и соответствует решению «один пакет, без монорепо».

### Обязательные файлы

- `LICENSE` — AGPL-3.0.
- `NOTICE`, `THIRD_PARTY_LICENSES.md`.
- `README.md` (EN) + `README.ru.md`, скриншоты/GIF.
- `CONTRIBUTING.md` — сборка, стиль, тесты, DCO.
- `CODE_OF_CONDUCT.md`, `SECURITY.md`.
- `.github/ISSUE_TEMPLATE/`, `PULL_REQUEST_TEMPLATE.md`, `CHANGELOG.md`.
- `docs/adr/0001-speaker-stack.md` и далее.

TASK-006 (2026-12-04) добавил обязательную OSS-упаковку: `LICENSE`
(AGPL-3.0-only), `NOTICE`, `THIRD_PARTY_LICENSES.md`, README EN/RU,
CONTRIBUTING с DCO, SECURITY, CODE_OF_CONDUCT, CHANGELOG, issue/PR-шаблоны и
метаданные `repository`/`homepage`/`bugs`. Инвентаризация третьих сторон
ручная: модели и ffmpeg помечены как ещё не встроенные. Автоматический
лицензионный аудит (`cargo deny`, npm-лицензии) и проверка DCO — отдельные
задачи после TASK-006.

TASK-007 (2026-12-04) добавил локальный слой хранения: `rusqlite` (bundled) и
`rusqlite_migration`, схему v1, типизированные репозитории, кодек
эмбеддингов, аллокатор `spk_`/`vp_`/`ms_` и инициализацию БД в Tauri `setup`.
ASR, диаризация, матчинг, UI, Tauri-команды, импорт/экспорт и retention в
задачу не входили. SQLite распространяется как public domain; лицензии Rust-
зависимостей отражены в `THIRD_PARTY_LICENSES.md`.

TASK-008 (2026-12-04) добавил локальный импорт: `ffprobe`-метаданные,
нормализацию `ffmpeg` в mono/16 kHz/`pcm_s16le` WAV, атомарную запись в
app data `audio/`, проверку выхода и тесты на синтетическом WAV. TASK-022
добавил бандленную статическую LGPL-пару ffmpeg/ffprobe (`externalBin`) и
переопределения `MEETINGMEMORY_FFMPEG`/`MEETINGMEMORY_FFPROBE`; в dev
сохраняется поиск рядом с исполняемым файлом и в `PATH`.
UI, Tauri-команды, ASR, диаризация, очередь и retention не входили.

TASK-009 (2026-12-04) добавил ASR-адаптер: `reqwest` с `rustls`/ring,
multipart-запрос к OpenAI-совместимому `/audio/transcriptions`, парсинг
`verbose_json` (words/segments), типизированные ошибки, лимиты и
санитайзер ключа/URL. `Option<AsrClient>` создаётся в Tauri `setup` только
при заданном `MEETINGMEMORY_ASR_URL`; команды, UI, диаризация, запись в БД,
очередь и keychain не входили. `aws-lc-rs` не используется: выбран ring,
чтобы не тянуть тяжёлую C-сборку на все платформы.

TASK-010 (2026-12-04) добавил локальную диаризацию: `ort` 2.0 rc с
`load-dynamic`, pyannote segmentation-3.0, WeSpeaker ResNet34-LM,
kaldi-fbank на чистом Rust, over-cluster AHC и детерминированные
`SPK_00…`/`SPK_UNKNOWN`. Модуль возвращает turn'ы, центроиды, `dim`,
`speech_ms` и `quality`, но не пишет в БД и не матчит профили.
`Option<Diarizer>` создаётся в `setup` только при заданных путях моделей.
TASK-022 бандлит ONNX Runtime 1.22 (в TASK-022g обновлён до 1.23.2) и две
базовые модели, выставляет
`ORT_DYLIB_PATH` до инициализации ORT и не падает при отсутствии библиотеки;
альтернативные модели скачиваются только по действию пользователя с
проверкой SHA-256. identity, UI, команды и очередь не входили.

### Лицензионные нюансы

- AGPL-3.0.
- **Модели** (проверено в TASK-001): pyannote/segmentation-3.0 — MIT;
  WeSpeaker ResNet34-LM (VoxCeleb) — CC-BY-4.0 с атрибуцией; CAM++ и
  ERes2NetV2 (ModelScope) — Apache-2.0. Все совместимы с AGPL-3.0 при
  атрибуции; `NOTICE` и `THIRD_PARTY_LICENSES.md` обязательны.
- **ffmpeg** — только LGPL-сборка из закреплённых исходников, без GPL/nonfree;
  вместе с релизом публикуются исходники, configure-строка и материалы для
  relink. Модели и ORT версионируются и хешируются в
  `packaging/runtime-assets.json`.
- `cargo deny` + аудит npm-лицензий в CI.
- Contribution: **DCO**. CLA не планируется: платных версий не будет.

### CI/CD

- TASK-005: GitHub Actions (`.github/workflows/ci.yml`) на push в `main`,
  pull request и вручную, с `permissions: contents: read` и без секретов.
- frontend: lint + typecheck + unit-тесты + `i18n:check` +
  `assets:verify` + production-сборка; Node-тесты покрывают манифест,
  безопасную распаковку, генерацию winget/cask и проверку `latest.json`.
- Rust: `cargo fmt --check` + `cargo clippy -D warnings` + `cargo check` +
  `cargo test` (с TASK-007 — тесты SQLite-слоя, с TASK-008 — импорт на
  синтетическом WAV, с TASK-022 — ORT/ffmpeg/модели и загрузка). Linux CI
  устанавливает `ffmpeg` только для dev-тестов.
- Linux: `tauri build --no-bundle` (проверка линковки, без установочных
  пакетов); `platform-check` покрывает Windows x64, Linux arm64, macOS arm64
  и macOS x64. Обычный CI не требует runtime-ресурсов и не собирает бандлы.
- Локально тот же frontend-набор — `npm run ci`.
- Релизные матрицы (актуальные поддерживаемые Windows/macOS/Ubuntu-раннеры;
  `macos-14`/`macos-13` сняты GitHub), установочные пакеты, подпись и
  `tauri-apps/tauri-action` — TASK-021/TASK-022, не TASK-005.
- dependabot + CodeQL — после TASK-006.
- Автоматическая проверка DCO, `cargo deny` и аудит npm-лицензий — после
  TASK-006; сейчас DCO проверяется вручную по `Signed-off-by`.
- Подпись updater обязательна; Apple notarization / Windows signing —
  опционально.
- TASK-021/TASK-022: `.github/workflows/release.yml` запускается только на
  тег `v*` и вручную. `verify` прогоняет `npm run ci` и Rust-проверки.
  `publish` собирает пять платформ (Windows x64, Linux x64/arm64, macOS
  arm64/x64), предварительно скачивая runtime-ресурсы и собирая ffmpeg;
  создаёт **draft** с updater `.sig` и `latest.json` для пяти платформ.
  `verify-release` проверяет `latest.json` и наличие активов, `packaging`
  генерирует winget/cask из реальных артефактов, опциональные jobs публикуют
  их при наличии `WINGET_TOKEN`/`HOMEBREW_TAP_TOKEN`. `contents: write` есть
  только у publish-job, секреты не доступны fork-PR.

### Распространение

- GitHub Releases: Windows NSIS (основной) и MSI, macOS `.dmg`/`.app.tar.gz`,
  Linux AppImage/`.deb`/`.rpm` для x64 и arm64.
- Автообновление: Windows NSIS, macOS, Linux AppImage (x64/arm64).
- `.deb`/`.rpm` обновляются пакетным менеджером, не updater.
- winget (`Spock5618.MeetingMemory`) и собственный Homebrew tap
  (`Spock5618/homebrew-tap`) в v0.1; Flatpak/Snap/AUR — v0.2.
- Docker — не в этом продукте.

### Управление

- Соло до v0.1, затем issues и `good first issue`.
- Публичный roadmap в `PROJECT.md` нового репо.

---

## 9. Roadmap

Оценки — соло с AI-агентами, part-time.

### Фаза 0 — Фундамент и де-риск (2–3 недели)

| ID | Задача | Выход |
|---|---|---|
| TASK-001 | **SPIKE: локальная диаризация + эмбеддинги + кросс-встречные ID** | `docs/adr/0001-speaker-stack.md`, PoC, замеры |
| TASK-001b | SPIKE-FOLLOWUP: короткие фикстуры, быстрые прогоны, spot-check клипов | `spike/make_fixtures.py`, `spike/evaluate_fixtures.py` |
| TASK-002 | DESIGN: модель личности спикера, пороги, merge/split, схема экспорта | `docs/speaker-identity.md`, `docs/core-identity.md`, `docs/schemas/` |
| TASK-003 | Проверка имени и доступности (GitHub, npm, домены) | `tasks/TASK-003-name-availability.md`, решение по имени |
| TASK-003b | RENAME: заменить `DecisionDeck` на `MeetingMemory` в документах и схемах | `tasks/TASK-003b-name-change-meetingmemory.md` |
| TASK-004 | IMPL: скаффолд Tauri + React + TS + Tailwind + i18n | `tasks/TASK-004-scaffold-tauri-react.md`, приложение запускается |
| TASK-005 | IMPL: CI-каркас | зелёный CI |
| TASK-006 | DOCS: README EN/RU, CONTRIBUTING, COC, SECURITY, LICENSE | репо готов к публикации |

### Фаза 1 — Локальный пайплайн (4–5 недель)

| ID | Задача | Выход |
|---|---|---|
| TASK-007 | IMPL: SQLite-схема, миграции, репозитории | база |
| TASK-008 | IMPL: импорт + ffmpeg + нормализация | `audio.wav` |
| TASK-009 | IMPL: ASR-адаптер (OpenAI-compatible) | транскрипт |
| TASK-010 | IMPL: локальная диаризация (по итогам TASK-001) | turn'ы |
| TASK-011 | IMPL: эмбеддинги + реестр + матчинг | `spk_XXXX` |
| TASK-012 | IMPL: выравнивание слов по turn'ам | реплики |
| TASK-013 | IMPL: очередь задач, прогресс, ретраи | устойчивость |
| TASK-014 | IMPL: retention аудио + cleanup | настройка |

TASK-007–TASK-019 выполнены: SQLite-слой, Rust-импорт с нормализацией,
ASR-адаптер, локальная диаризация, Rust-матчинг с регистрацией `spk_XXXX`,
выравнивание слов по turn'ам, очередь с прогрессом/ретраями, retention аудио
с cleanup, первый UI и Tauri-мост с фоновым воркером, проверка спикеров с
вырезкой, подтверждением, созданием человека и переименованием, справочник
людей с алиасами, merge, удалением и дополнительным голосовым профилем,
ручное управление кластерами (merge, split с пересчётом эмбеддингов из аудио
и отмена матча), а также экспорт `transcript.json` v1 и детерминированного
`transcript.md` на RU/EN, а также онбординг, экран настроек, keychain для
ключа ASR, consent для удалённого endpoint, каталог локальных моделей, явную
миграцию `active_model` с пересчётом профилей, retention preview/apply и
периодический cleanup в worker, а также metadata-only проверка ASR-endpoint,
селект реально доступных моделей, ручной fallback и селект языка из
TASK-020b. TASK-021 добавил подписанные автообновления, GitHub Releases,
draft-релизный workflow, `latest.json`, `version:check` и
`docs/releasing.md`. TASK-022 добавил пять релизных артефактов, arm64 Linux,
бандлинг ONNX Runtime/базовых моделей/LGPL ffmpeg, загрузку альтернативных
моделей и генерацию winget/Homebrew. TASK-022b уже проверила Linux x64:
артефакты содержат prefixed ffmpeg/ffprobe, модели и ORT; исправлена утечка
локального build-пути в ffmpeg и добавлены LGPL relink-архивы.

Перед кросс-платформенным smoke решено закрыть ASR и агентский доступ:
TASK-022c (локальный Whisper + менеджер моделей), TASK-022d (ASR по API),
TASK-022e (MCP read-only), TASK-022f (MCP write + внешний транскрипт).
TASK-022b приостановлена, затем TASK-023 (smoke на Windows/macOS/Linux) и
TASK-024 (v0.1.0). Платных функций в проекте нет.

TASK-022c и TASK-022g выполнены: локальный Whisper через `externalBin`
whisper-cli 1.9.6 распознаёт созвон офлайн, модели качаются по действию
пользователя, ONNX Runtime обновлён до 1.23.2 под крейт `ort` `api-23`.
Пользователь прошёл сквозной сценарий в живом приложении и открыл режим
UX-итераций: замечания ведутся в `tasks/UX-000-feedback-log.md`. UX-001
(пере-разбиение спикеров), UX-002 (именование через «Люди»), UX-007
(Стадии), UX-009 (переобработка и удаление встречи), UX-010 (приклейка
коротких кластеров как pyannote community-1), UX-011 (темы), UX-013
(анимация карточки), UX-016 (удаление записи), UX-017 (сводка спикеров) и
UX-019/UX-021 (примеры голоса и плеер) и UX-003 (атрибуция слов) закрыты.
UX-004/UX-005/UX-006/UX-008 закрыты как устаревшие: экран проверки спикеров
убран в UX-017, остаток — TASK-028, шаг 4. Дальше — TASK-028 (P0,
автоматическая идентичность; поглощает UX-020), затем UX-012, UX-014,
UX-015, UX-018.
TASK-022d…TASK-022f идут после UX-правок.

Задания TASK-020, TASK-020b, TASK-021, TASK-022, TASK-022b, TASK-022c,
TASK-022d, TASK-022e, TASK-022f, TASK-022g, TASK-023 и TASK-024 —
`tasks/TASK-020-onboarding-settings-models.md`,
`tasks/TASK-020b-asr-model-discovery.md`,
`tasks/TASK-021-auto-update-signing.md`,
`tasks/TASK-022-platform-builds-bundling.md`,
`tasks/TASK-022b-release-smoke.md`,
`tasks/TASK-022c-local-whisper.md`,
`tasks/TASK-022d-asr-api.md`,
`tasks/TASK-022e-mcp-read-only.md`,
`tasks/TASK-022f-mcp-write-external-asr.md`,
`tasks/TASK-022g-ort-1.23.md`,
`tasks/TASK-023-final-smoke.md` и
`tasks/TASK-024-release-v0.1.0.md`.
UX-замечания — `tasks/UX-000-feedback-log.md` и файлы `tasks/UX-0NN-*.md`.

### Фаза 2 — UI и идентичность (3–4 недели)

| ID | Задача | Выход |
|---|---|---|
| TASK-015 | IMPL: список встреч, карточка, транскрипт, перемотка | `tasks/TASK-015-meetings-list-worker.md`, просмотр |
| TASK-016 | IMPL: экран проверки спикеров (вырезка + имя) — DONE | `tasks/TASK-016-speaker-review.md`, подпись голосов |
| TASK-017 | IMPL: раздел «Люди», алиасы, объединение — DONE | `tasks/TASK-017-people.md`, справочник |
| TASK-018 | IMPL: слияние/разделение кластеров, отмена матча — DONE | `tasks/TASK-018-merge-split-unmatch.md`, управление |
| TASK-019 | IMPL: экспорт JSON + Markdown — DONE | `tasks/TASK-019-export-json-markdown.md`, контракт для агентов |

### Фаза 2.5 — ASR и агентский доступ (перед релизным smoke)

Цель: офлайн-работа «из коробки» с локальным Whisper, OpenAI-совместимый API
для продвинутых и MCP-доступ для агента пользователя (Codex/Claude Code).
Платных функций нет.

| ID | Задача | Выход |
|---|---|---|
| TASK-022c | IMPL: локальный Whisper и менеджер моделей | движок в приложении, каталог, скачивание и выбор моделей |
| TASK-022d | IMPL: ASR по API | OpenAI-совместимый endpoint, пресеты, keychain, consent |
| TASK-022e | IMPL: MCP read-only | агент читает встречи, транскрипты и людей |
| TASK-022f | IMPL: MCP write и внешний ASR | импорт аудио, запуск, `submit_transcript`, статус, экспорт |

Границы фазы:

- по умолчанию — локальный Whisper с рекомендованной моделью `small`;
  модели скачиваются по действию пользователя, не автоматически;
- API — только свой ключ пользователя или локальный endpoint; шлюзов,
  биллинга и подписок нет;
- MCP — локальный, сначала read-only, затем write с явным включением;
  диаризация остаётся локальной;
- вне фазы: GPU, не-Whisper локальные движки, GigaAM/T-one, адаптеры
  Deepgram/AssemblyAI, удалённый MCP, операции со спикерами через MCP.

### Фаза 3 — Релиз (2 недели)

| ID | Задача | Выход |
|---|---|---|
| TASK-020 | IMPL: онбординг, настройки, выбор моделей — DONE | `tasks/TASK-020-onboarding-settings-models.md`, первый запуск |
| TASK-020b | IMPL: подключение ASR и выбор модели из доступных — DONE | `tasks/TASK-020b-asr-model-discovery.md`, `/models` probe и селект |
| TASK-021 | IMPL: автообновление + подпись — DONE | `tasks/TASK-021-auto-update-signing.md`, подписанные обновления |
| TASK-022 | IMPL: сборки трёх платформ, arm64 Linux, бандлинг runtime, winget/brew — DONE | `tasks/TASK-022-platform-builds-bundling.md`, установка |
| TASK-022b | IMPL/QA: release smoke и завершение TASK-022 — PAUSED (Linux x64 проверен; остальное после 022c–022f) | `tasks/TASK-022b-release-smoke.md`, проверенные артефакты |
| TASK-022c–022f | Prerequisites: локальный Whisper, ASR по API, MCP read-only и write | `tasks/TASK-022c…022f`, ASR и агентский доступ |
| TASK-023 | QA: smoke на Win/macOS/Linux | чеклист |
| TASK-024 | RELEASE: v0.1.0 | публичный релиз |

**Итого: ~11–14 недель part-time.** Основной риск — TASK-001: если локальная
диаризация не даст приемлемого качества, план меняется (Python sidecar или
облачная диаризация + локальные эмбеддинги).

### v0.2

- Опциональный LLM-анализ (саммари, решения, задачи) через OpenAI-compatible API.
- Grounded-цитаты.
- Подсказка имён по обращениям.
- Глоссарий и hotwords.
- ADR и риски.
- Notion/Confluence.
- Поиск — только если попросит сообщество.

---

## 10. Definition of Done для v0.1

- [ ] Установка и запуск на Windows, macOS, Linux.
- [ ] Импорт mp3/m4a/wav/mp4/mov/webm.
- [ ] ASR через локальный OpenAI-совместимый endpoint без облака.
- [ ] Локальная диаризация работает офлайн.
- [ ] Один и тот же человек в двух записях получает один `spk_XXXX`.
- [ ] Новый человек не сливается с существующим (ложные матчи измерены).
- [ ] Экран прослушивания вырезки и подписи имени.
- [ ] Слияние/разделение спикеров и отмена ошибочного матча.
- [ ] Справочник людей с алиасами.
- [ ] Экспорт JSON + Markdown, пригодный для агента.
- [ ] Retention аудио работает.
- [ ] RU/EN без хардкода строк.
- [ ] CI зелёный, core покрыт тестами, автообновление проверено.
- [ ] README, CONTRIBUTING, SECURITY, COC, LICENSE, THIRD_PARTY_LICENSES.
- [ ] Ни одного реального аудио или имени в репозитории.

---

## 11. Риски

| Риск | Вероятность | Влияние | Митигация |
|---|---|---|---|
| Локальная диаризация недостаточно точна | высокая | критическое | TASK-001 до всего остального; fallback: Python sidecar или облачная диаризация |
| ONNX-модели тяжёлые / медленные на CPU | средняя | высокое | замер RTF в TASK-001; GPU-опция |
| Лицензии моделей несовместимы с AGPL | низкая | высокое | проверено в TASK-001: MIT / Apache-2.0 / CC-BY-4.0, совместимы; оформить NOTICE |
| Упаковка ONNX под 3 платформы | средняя | среднее | CI-сборки с первого дня |
| Ложные матчи голосов | средняя | высокое | порог + ручное подтверждение + отмена |
| Расползание скоупа в анализ | высокая | среднее | анализ — только v0.2 |
| Размер бандла (модели + ffmpeg) | средняя | низкое | базовые модели бандлятся (~32.5 МБ), альтернативные — по запросу; ffmpeg статический без GPL; размер измеряется на релизе |
| Долгая обработка 2-часовых записей | средняя | среднее | очередь, прогресс, chunking в v0.2 |

---

## 12. Вопросы и решения

1. **Python sidecar допустим?** Решено: нет, ONNX in-process (ADR 0001).
   Pyannote sidecar остаётся только fallback, если качество не устроит.
2. **Модели бандлить или скачивать при первом запуске?** Решено для v1:
   базовые модели (pyannote-segmentation-3.0 + WeSpeaker ResNet34-LM, ~32.5 МБ)
   бандлятся в инсталлятор — офлайн-первый-запуск важнее размера. Альтернативные
   модели (CAM++, ERes2NetV2) скачиваются по запросу с проверкой SHA-256 и
   показом лицензии. Оба варианта легальны (ADR 0001 §9). TASK-020 добавил
   каталог трёх совместимых эмбеддингов, поиск файлов в env/app data/resources
   и явную миграцию модели. TASK-022 бандлит базовые модели и ONNX Runtime,
   а CAM++/ERes2NetV2 скачиваются только по явному действию с показом
   лицензии и проверкой SHA-256; автозагрузки нет.
3. **Минимальное железо.** Нужен ли режим «CPU only» как первый класс или GPU
   желателен?
4. **Порог уверенности:** закрыт для v1: `score ≥ 0.80`, `margin ≥ 0.10`,
   авто-матч только для кластеров и профилей `≥ 120 с` чистой речи и
   `quality ≥ 0.60`; кластер без кандидата (`score < 0.70`) — новый `spk_XXXX`
   без профиля при 30–120 с или низком качестве, `needs_review` — только при
   кандидате, stale-профилях или чужой модели. Калибровка на 3–5 новых
   встречах — после появления UI (TASK-016), без блокировки реализации.
5. **Импорт старых `transcript.json`** из `meeting-worker` — v0.2. Схема v1
   совместима по полям (`version`, `meeting`, `speakers[].id/name/confidence`,
   `segments[].speaker_id`), добавлены `status`, `speaker_local_label`,
   `generator`; импорт старых эмбеддингов не создаёт.
6. **Домен и сайт документации.**
7. **Windows/macOS code signing** — сразу или позже.

---

## 13. Что нужно от тебя

- GitHub-аккаунт: `Spock5618` создан.
- Имя `MeetingMemory` выбрано (TASK-003b): GitHub-репозиторий
  `Spock5618/meetingmemory` свободен, npm `meetingmemory` свободен,
  `.dev`/`.app` свободны по RDAP; `.com` занят парковкой. Детали —
  `tasks/TASK-003b-name-change-meetingmemory.md`.
- Домен в v0.1 не покупаем: публикация — GitHub + GitHub Releases.
  `meetingmemory.dev` / `.app` свободны, если понадобятся позже; npm можно
  зарезервировать отдельно, но для GitHub-публикации это не требуется.
- Записи и ручная разметка спикеров — уже есть в `meeting-worker`; новые
  встречи для калибровки понадобятся только после появления UI.
- Тестовый локальный ASR-endpoint (Speaches / whisper.cpp / faster-whisper-server).
  Адаптер готов; endpoint включается через `MEETINGMEMORY_ASR_URL` и
  `MEETINGMEMORY_ASR_MODEL`.
- Apple Developer Program — $99/год, если нужна нотаризация macOS.
- Сертификат подписи Windows — опционально.

---

## 14. Журнал решений

| Дата | Решение |
|---|---|
| 2026-12-03 | Новый отдельный проект, старый `meeting-worker` не трогаем |
| 2026-12-03 | GUI-десктоп, Tauri 2 + React + TypeScript |
| 2026-12-03 | Данные и ключи — локально, ключи в OS keychain |
| 2026-12-03 | Лицензия AGPL-3.0 |
| 2026-12-03 | Платформы v0.1: Windows, macOS, Linux |
| 2026-12-06 | TASK-020: настройки в SQLite, ключ ASR только в OS keychain, env — fallback |
| 2026-12-06 | TASK-020: удалённый ASR требует явного consent; режим local/remote виден в UI |
| 2026-12-06 | TASK-020: управляемый Runtime применяет настройки без перезапуска |
| 2026-12-06 | TASK-020: фиксированный каталог моделей, смена `active_model` — явная миграция со stale-профилями и пересчётом из аудио |
| 2026-12-06 | TASK-020: retention preview/apply и cleanup раз в 6 часов в worker; скачивание и бандлинг моделей — TASK-022 |
| 2026-12-03 | Экспорт v0.1: Markdown + JSON |
| 2026-12-03 | Интерфейс и документация: RU + EN |
| 2026-12-03 | Распространение: GitHub Releases + автообновление, затем winget/brew |
| 2026-12-03 | Contribution: **DCO**; CLA не планируется — платных версий не будет |
| 2026-12-03 | **Ядро продукта — сквозная идентификация спикеров, а не выбор ASR-провайдера** |
| 2026-12-03 | Диаризация и эмбеддинги — локальные и свои; ASR — заменяемый |
| 2026-12-03 | Анализ (саммари, решения, задачи) — не в MVP; данные отдаются агентам |
| 2026-12-03 | Первая задача — spike локальной диаризации и кросс-встречных ID |
| 2026-12-04 | Спецификация идентичности v1, JSON Schema (`transcript`, `registry`), контракт `core/identity` — TASK-002 |
| 2026-12-04 | Порог v1: 0.80 / margin 0.10; авто только при ≥ 120 с и quality ≥ 0.60; 30–120 с — `needs_review` |
| 2026-12-04 | Сегментные эмбеддинги не хранятся; split требует аудио; stale-профили блокируют авто-новых |
| 2026-12-04 | Перекрытия: каждое слово — одному говорящему по максимальному overlap; multi-speaker — v0.2 |
| 2026-12-04 | Базовые модели бандлятся (~32.5 МБ); альтернативные — по запросу с SHA-256 |
| 2026-12-04 | Имя `DecisionDeck` подтверждено: repo `Spock5618/decisiondeck`, npm `decisiondeck`, домены `.dev`/`.app`; `.com` и GitHub-handle `DecisionDeck` заняты (TASK-003; пересмотрено в TASK-003b) |
| 2026-12-04 | Имя изменено на `MeetingMemory`: repo `Spock5618/meetingmemory`, npm `meetingmemory`, `.dev`/`.app` свободны; `.com` занят парковкой. Домен в v0.1 не покупаем — публикация в GitHub (TASK-003b) |
| 2026-12-04 | TASK-004: скаффолд Tauri 2 + React 19 + TS 5.9 + Vite 8 + Tailwind 4 + shadcn/ui + zustand + i18next; окно `MeetingMemory` запускается на Linux x64 |
| 2026-12-04 | TASK-006: OSS-упаковка — AGPL-3.0-only LICENSE, NOTICE/THIRD_PARTY_LICENSES, README EN/RU, CONTRIBUTING/DCO, SECURITY, COC 2.1, CHANGELOG, шаблоны; лицензионный аудит и DCO-проверка — позже |
| 2026-12-04 | TASK-007: SQLite v1 через `rusqlite` (bundled) + `rusqlite_migration`; доступ к БД только из Rust, `tauri-plugin-sql` отклонён; append-only история, BLOB-эмбеддинги, ID-аллокатор, `cargo test` в CI |
| 2026-12-04 | TASK-008: импорт через системные `ffmpeg`/`ffprobe`, mono 16 kHz `pcm_s16le` WAV в app data `audio/`, атомарная запись и проверка ffprobe; UI/команды/ASR не входили |
| 2026-12-04 | TASK-009: ASR-адаптер на `reqwest` + `rustls`/ring к OpenAI-совместимому endpoint; env-конфигурация, `https`/loopback-политика, fallback на сегменты, без записи в БД/UI/команд; БД и импорт не менялись |
| 2026-12-04 | TASK-010: локальная диаризация на `ort` (`load-dynamic`, `ORT_DYLIB_PATH`) + pyannote segmentation-3.0 + WeSpeaker + `kaldi-fbank` + AHC; env-пути моделей, `SPK_00…`/`SPK_UNKNOWN`, без записи в БД/матчинга/UI/команд; модели и ORT не бандлятся |
| 2026-12-04 | TASK-011: матчинг и регистрация `spk_XXXX` — Rust-модуль `identity` (ADR 0002), порядок проверок `core-identity` §3.2, живой реестр в рамках встречи, `active_model` при первой регистрации, `samples` из сегментов центроида, одна транзакция на встречу, `*_in`-репозитории, redacted `Debug`; Tauri-команды/UI/очередь не входили |
| 2026-12-05 | TASK-012: выравнивание слов по turn'ам — Rust-модуль `align` (ADR 0003), overlap с tie-break §9, snap ≤ 1000 мс, сборка реплик по метке/паузе > 1500 мс, fallback на целые `AsrSegment`, `persist_alignment` одной транзакцией с проверкой `meeting_speakers`, статистика и redacted `Debug`; Tauri-команды/UI/очередь не входили |
| 2026-12-05 | TASK-013: очередь и пайплайн — Rust-модуль `queue` (ADR 0004), один активный `pipeline` job на встречу, стадии/progress, ретраи 3× с backoff 30 с…30 мин, cooperative cancel, восстановление `running` после рестарта, идемпотентный повтор (skip регистрации по кластерам, replace `segments`), `PipelineExecutor` для тестов и `LocalPipeline` поверх ASR/ONNX; Tauri-команды/UI/фоновый цикл не входили |
| 2026-12-05 | TASK-014: retention аудио — Rust-модуль `retention` (ADR 0005), `audio_retention_days` 7 дней/`0` выключает, канонический UTC-дедлайн, удаление только `ready`/терминального `failed` без активного job, очистка `audio_path` без транскрипта/эмбеддингов, orphan/partial cleanup, путь из проверенного `meeting_id`, cleanup в Tauri setup best-effort; UI/команды/таймер не входили |
| 2026-12-05 | TASK-015: первый UI и Tauri-мост (ADR 0006) — `commands/` с безопасными DTO/кодами ошибок/сервисами и `worker/` с одним фоновым потоком `queue::run_next`; импорт `mtg_`+UUID v4 через `AudioImporter`, список/карточка/транскрипт/плеер, polling только при активной работе, asset protocol `$APPDATA/audio/**`, `tauri-plugin-dialog` и `uuid`; экран проверки спикеров, люди, merge/split и экспорт не входили |
| 2026-12-05 | TASK-016: проверка спикеров (ADR 0007) — миграция v2 `meeting_speakers.samples`, Rust-модуль `identity/manual` (поиск, подтверждение существующего, создание нового человека с профилем по гейтам, переименование, `unknown`), команды `assign_speaker`/`create_speaker_person`/`rename_speaker_person`/`mark_speaker_unknown`/`search_people`, DTO с кандидатами и вырезкой ≤ 8 с через существующий плеер, RU/EN и тесты; unmatch/merge/split, люди/алиасы и экспорт не входили |
| 2026-12-05 | TASK-017: справочник людей (ADR 0008) — Rust `identity/people` (поиск по имени/алиасам без SQL `LIKE`, редактирование, merge по §7.4 с переносом алиасов, удаление по §7.5, `add_profile_for_cluster` с идемпотентностью по истории), репозиторные методы профилей/кластеров/истории, команды `list_people`/`get_person`/`update_person`/`merge_people`/`delete_person`/`add_speaker_profile`, вкладка «Люди» без роутера, `SpeakerView.profile_add`, RU/EN, тесты; merge/split кластеров, unmatch, экспорт и настройки не входили |
| 2026-12-05 | TASK-018: управление кластерами (ADR 0009) — Rust `identity/clusters` (merge 2–16 кластеров, `prepare_split`/`apply_split`, unmatch по §7.3), `Diarizer::embed_ranges` с окнами и честным quality, `align::reassign_segments`, репозиторные методы supersede/relabel/insert/delete, команды `merge_speakers`/`split_speaker`/`unmatch_speaker`, `SpeakerView.turns` и `ClusterEditResult`, UI выбора/диалогов merge/split/unmatch, `refreshIfLoaded`, фильтрация `superseded` в повторе очереди, RU/EN и тесты; экспорт, настройки, undo и хранение сегментных эмбеддингов не входили |
| 2026-12-06 | TASK-019: экспорт (ADR 0010) — Rust-модуль `export` собирает `transcript.json` v1 и детерминированный `transcript.md` из одного снимка БД, миграция v3 с `meetings.diarization_model`/`diarization_version` и запись провенанса в пайплайне, гейты `ready`/`meeting_busy`, исключение `superseded`, проверки ссылок/слов/моделей, атомарная запись пары файлов только под фиксированными именами, команда `export_meeting` с выбором каталога через `dialog:allow-open`, DTO `ExportResult`, кнопка «Экспорт» и RU/EN; импорт старых транскриптов, настройки, `tauri-plugin-fs`, `dialog:allow-save`, LLM и облако не входили |
| 2026-12-06 | TASK-020b: подключение ASR и выбор модели — metadata-only `GET {base}/models` (без аудио, job, SQLite и keychain), безопасные коды `asr_probe_failed`/`asr_probe_unauthorized`/`asr_probe_unsupported`, селект реально доступных моделей с сохранением отсутствующей модели и ручным fallback, селект языка и обновлённый онбординг; remote probe разрешён без аудио-согласия, список моделей не сохраняется, бандлинг моделей — TASK-022 |
| 2026-12-06 | TASK-022: манифест runtime-ресурсов с HTTPS/SHA-256, безопасная распаковка, бандлинг ORT 1.22 (macOS frameworks) и базовых моделей, static LGPL ffmpeg/ffprobe, явная загрузка CAM++/ERes2NetV2 с Channel-прогрессом и отменой, пять платформ и `linux-aarch64` в `latest.json`, winget/Homebrew из реальных артефактов; без Windows arm64/universal, статического ORT и автозагрузки |
| 2026-12-06 | TASK-022b (Linux x64): prefixed `externalBin` подтверждён в AppImage/`.deb` (нет `/usr/bin/ffmpeg`), модели/ORT/build-info внутри, импорт wav/mp3/m4a/mp4/mov/webm бандленным ffmpeg; исправлена утечка локального build-пути в `configuration`/datadir/`config.mak` (`--prefix=/usr` + `DESTDIR`, проверка в build и `--check`), добавлены LGPL relink-архивы и `check-release --relink`; Windows/macOS/arm64, `latest.json`, подпись и winget/brew остаются |
| 2026-12-06 | Решение: в приложении не будет платных функций, подписок, тарифов, аккаунтов, биллинга и шлюзов оплаты — ни в v0.1, ни позже. «Подписка» — только внешняя подписка пользователя на Codex/Claude, которая подключается через агента/MCP; приложение её не продаёт и не проксирует |
| 2026-12-06 | Roadmap: до TASK-023 — TASK-022c (локальный Whisper и модели), TASK-022d (ASR по API), TASK-022e (MCP read-only), TASK-022f (MCP write и внешний ASR); затем TASK-023 (smoke) и TASK-024 (v0.1.0). TASK-022b приостановлена |
| 2026-12-06 | TASK-021: автообновление и подпись — официальные `tauri-plugin-updater`/`tauri-plugin-process` (Rust + JS), capabilities `updater:allow-check`/`updater:allow-download-and-install`/`process:allow-restart`, `bundle.createUpdaterArtifacts`, публичный minisign-ключ и GitHub `latest.json`, feature `updates` с баннером/прогрессом/настройками, автопроверка только в production, stable-коды без raw-текста и plain-text release notes, `scripts/check-version.mjs` и `npm run version:check`, tag-only release workflow с draft-релизом, `.sig` и четырьмя платформами, опциональные macOS/Windows signing-хуки, `docs/releasing.md`; приватный ключ только в GitHub secrets, бандлинг/arm64/winget/brew — TASK-022 |
| 2026-12-08 | UX-017: кластер без кандидата (`score < 0.70`) при 30–120 с или низком качестве создаёт новый `spk_XXXX` без профиля, чтобы голос сразу появился в «Людях»; `needs_review` остаётся только при кандидате, stale-профилях или чужой модели. Сводка спикеров в карточке заменяет список кластеров |
| 2026-12-11 | UX-012: retention по умолчанию `keep` (аудио не удаляется), режимы `keep/after_processing/days` в `settings.audio_retention_mode` без миграции; старые `N>0` читаются как `days`, отсутствие/`0` — как `keep`; смена режима на не-`days` очищает дедлайны; `after_processing` удаляет аудио точечно после `ready`, читая режим на завершении; UI select режима, предупреждение, preview/apply только для `days`, переобработка недоступна без аудио; транскрипт, профили и `voices/` не трогаются |
