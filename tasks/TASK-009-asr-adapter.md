# TASK-009 — IMPL: ASR-адаптер (OpenAI-compatible)

Status: DONE
Type: IMPL (HTTP-адаптер ASR, без диаризации, identity, UI и очереди)
Оценка: 2–3 дня
Зависимости: TASK-007 (типы и БД), TASK-008 (нормализованный WAV)
Приоритет: следующий после TASK-008

## Цель

Добавить Rust-модуль, который отправляет нормализованный WAV на любой
OpenAI-совместимый endpoint `POST /v1/audio/transcriptions` и возвращает
типизированный результат:

- текст транскрипта;
- язык и длительность, если провайдер их вернул;
- слова с таймкодами (для будущего выравнивания по turn'ам);
- сегменты ASR как fallback, если word timestamps недоступны;
- provider/model для `generator` и `meetings.asr_provider/asr_model`.

Задача — только адаптер. Диаризация, эмбеддинги, матчинг, выравнивание,
запись в БД, UI, Tauri-команды, очередь и retention остаются следующим
задачам.

## Текущее состояние

- TASK-008 выполнен: `AudioImporter` приводит запись к mono/16 kHz
  `pcm_s16le` WAV в app data `audio/` и возвращает `ImportedAudio`.
- TASK-007 выполнен: есть SQLite-схема, `Word`/`Segment` и репозитории.
- В Rust нет HTTP-клиента и модуля ASR; внешние endpoint'ы не вызываются.
- `src-tauri/src/lib.rs` кладёт в state `Database` и `AudioImporter`,
  Tauri-команд нет.
- Реальных аудио, транскриптов, ключей, PII и абсолютных путей в git нет.

Перед началом прочитать:

- `AGENTS.md` — правила, команды, безопасность;
- `PROJECT.md` §4, §6, §7, §9 — пайплайн, приватность, roadmap;
- `docs/adr/0001-speaker-stack.md` — ASR как заменяемый чёрный ящик;
- `docs/speaker-identity.md` §1–§2, §13 — `Word`, `Segment`, `generator`;
- `tasks/TASK-008-audio-import-ffmpeg.md` — контракт импорта;
- `src-tauri/src/audio/`, `src-tauri/src/db/models.rs`,
  `src-tauri/src/lib.rs`, `.github/workflows/ci.yml`.

## Зафиксированные решения

- HTTP-клиент: **`reqwest` 0.13**, async, `rustls-no-provider` + **ring**.
  `aws-lc-rs` не используется: он тянет тяжёлую C-сборку во все три
  desktop-таргета. Провайдер ring устанавливается один раз в
  `AsrClient::new`; уже установленный провайдер не перезаписывается.
- Endpoint задаётся явно: `MEETINGMEMORY_ASR_URL` (база вида
  `http://127.0.0.1:8000/v1` или полный `.../audio/transcriptions`),
  `MEETINGMEMORY_ASR_MODEL`, опционально `MEETINGMEMORY_ASR_LANGUAGE`,
  `MEETINGMEMORY_ASR_API_KEY`, `MEETINGMEMORY_ASR_PROVIDER`.
- Без `MEETINGMEMORY_ASR_URL` клиент не создаётся: приложение стартует без
  ASR и никогда не отправляет аудио неявно. ASR-провайдер по умолчанию не
  выбирается.
- Запрос: multipart, `response_format=verbose_json`,
  `timestamp_granularities[]=word`, `language` при наличии. Файл
  отправляется потоково с именем `audio.wav`; исходное имя и путь не
  утекают.
- Если провайдер явно отверг `timestamp_granularities` (400/422 и текст про
  timestamp/unknown field), выполняется одна повторная попытка без этого
  параметра. Остальные ошибки не ретраятся: ретраи — TASK-013.
- Ответ без words принимается: сегменты сохраняются,
  `word_timestamps=false`. Слова из сегментов не синтезируются.
- Таймкоды: секунды → миллисекунды (`round`), отрицательные/нефинитные
  значения отбрасываются, `end_ms` не меньше `start_ms`. `probability`
  провайдера попадает в `Word.confidence`, если конечна и лежит в 0..1.
- Секреты и URL не попадают в `Debug`, логи и ошибки. Тело ошибки
  провайдера обрезается, control-символы удаляются, endpoint и ключ
  заменяются на `<redacted>`.
- URL: только `https`, кроме loopback (`127.0.0.1`, `::1`, `localhost`);
  credentials, query и fragment запрещены; редиректы отключены.
- Лимиты: upload 512 МиБ по умолчанию (2 ч WAV ≈ 230 МиБ), ответ 32 МиБ,
  connect timeout 10 с, общий timeout 30 мин; параметры конфигурируемы.
- Модуль не пишет в SQLite: `segments.local_label` появляется только после
  диаризации. `Transcription` возвращается вызывающему слою
  (TASK-012/TASK-013/TASK-015).
- Tauri: `Option<AsrClient>` кладётся в state в `setup`; команд,
  capabilities и frontend-вызовов нет.
- Тесты: локальный TCP-мок на loopback, без внешней сети, реальных записей
  и ключей.

## Объём работ

### 1. Зависимости

`src-tauri/Cargo.toml`:

- `reqwest` с `json`, `multipart`, `rustls-no-provider`, `stream`;
- `rustls` с `ring`, `std`, `tls12` (без default features);
- `tokio` только в `dev-dependencies` для `#[tokio::test]`.

`Cargo.lock` обновлён; `aws-lc-rs`/`aws-lc-sys` в графе отсутствуют.

### 2. Rust-модуль `asr`

```
src-tauri/src/asr/
  mod.rs       AsrClient, Transcription, AsrSegment, ParsedTranscription
  config.rs    AsrConfig, from_env, валидация URL, redacted Debug
  client.rs    multipart-запрос, лимиты, fallback, санитайзер ошибок
  wire.rs      DTO verbose_json → доменные типы
  error.rs     AsrError
  tests.rs     локальный HTTP-мок и интеграционные тесты
```

Публичный API:

```rust
pub struct AsrConfig { /* base_url, model, provider, language, api_key, лимиты */ }

impl AsrConfig {
    pub fn new(base_url: &str, model: &str) -> AsrResult<Self>;
    pub fn from_env() -> AsrResult<Option<Self>>;
    pub fn validate(&self) -> AsrResult<()>;
}

pub struct AsrClient { /* reqwest::Client + AsrConfig */ }

impl AsrClient {
    pub fn new(config: AsrConfig) -> AsrResult<Self>;
    pub fn config(&self) -> &AsrConfig;
    pub async fn transcribe(
        &self,
        wav: &Path,
        language: Option<&str>,
    ) -> AsrResult<Transcription>;
}

pub struct Transcription {
    pub text: String,
    pub language: Option<String>,
    pub duration_ms: Option<i64>,
    pub words: Vec<Word>,
    pub segments: Vec<AsrSegment>,
    pub provider: String,
    pub model: String,
    pub word_timestamps: bool,
}
```

`AsrError`: `InvalidConfig`, `InsecureScheme`, `Io`, `Json`, `FileNotFound`,
`FileNotFile`, `FileEmpty`, `FileTooLarge`, `Http`, `Timeout`, `Status`,
`InvalidResponse`, `ResponseTooLarge`.

### 3. Интеграция с Tauri

В `src-tauri/src/lib.rs`:

- `AsrConfig::from_env()?.map(AsrClient::new).transpose()?`;
- положить `Option<AsrClient>` в `app.manage(...)` рядом с `Database` и
  `AudioImporter`;
- не добавлять Tauri-команды, capabilities и frontend-вызовы;
- без env-конфигурации окно запускается как раньше.

### 4. Тесты

- конфигурация: https/loopback-http, запрет insecure/malformed URL,
  credentials/query, пустая модель, редактирование ключа в `Debug`,
  `auto`-язык;
- построение endpoint из базы, базы со слэшем, host-only и полного URL;
- запрос: метод, путь, multipart, `model`, `response_format`,
  `timestamp_granularities[]`, `language`, `Authorization`, имя файла;
- парсинг words/segments/plain text, конвертация секунд, клампинг,
  `probability`, битые значения;
- fallback без words и повтор без `timestamp_granularities` при 400;
- 401/500: `Status`, тело обрезано, ключ и endpoint не утекают;
- битый JSON, превышение размера ответа;
- отсутствующий/пустой/не-файл/слишком большой WAV.

### 5. Документы

- `AGENTS.md`: TASK-009 DONE, следующая — TASK-010.
- `PROJECT.md` §4/§6/§8/§9 и журнал решений: ASR-адаптер, env-конфигурация,
  loopback/http-политика, отсутствие записи в БД.
- README EN/RU: адаптер на уровне Rust, UI ещё нет, переменные окружения,
  отсутствие выбранного провайдера.
- `CHANGELOG.md`: запись в `Unreleased`.
- `THIRD_PARTY_LICENSES.md`/`NOTICE`: reqwest, rustls, ring, hyper и
  сопутствующие crates.
- `tasks/TASK-009-asr-adapter.md`: это задание и результат.

## Вне объёма

- Диаризация, эмбеддинги, матчинг, identity.
- Выравнивание слов по turn'ам, запись `segments`/`meetings` в БД.
- UI, file dialog, drag-and-drop, Tauri-команды, frontend-хранилище.
- Очередь, прогресс, ретраи, отмена — TASK-013.
- Retention, удаление аудио, cleanup — TASK-014.
- Keychain, экран согласия на облако, настройки endpoint в UI — TASK-020.
- Выбор ASR-провайдера, бандлинг моделей/endpoint'а.
- Стриминг, chunking длинных записей, диаризация на стороне провайдера.
- Реальные аудио, транскрипты, имена, PII, ключи и облачные зависимости.

## Definition of Done

- [x] `AsrClient` реализует OpenAI-совместимый multipart-запрос и
      возвращает типизированный `Transcription`.
- [x] Слова и сегменты парсятся; при отсутствии words используется fallback
      `word_timestamps=false`.
- [x] URL валидируется, `http` разрешён только для loopback, редиректы
      отключены.
- [x] Ключ не попадает в `Debug`, логи и ошибки; тело ошибки провайдера
      санитизируется и ограничивается.
- [x] Лимиты размера загрузки/ответа и таймауты применяются; ошибки
      типизированы.
- [x] `Option<AsrClient>` создаётся в Tauri `setup` только при заданном
      `MEETINGMEMORY_ASR_URL`; окно по-прежнему запускается.
- [x] Тесты с локальным TCP-моком проходят без внешней сети; CI не требует
      новых системных зависимостей.
- [x] `npm run ci`, `cargo fmt --check`, `cargo clippy -D warnings`,
      `cargo check`, `cargo test` и `npm run tauri build -- --no-bundle`
      проходят.
- [x] `PROJECT.md`, README EN/RU, CHANGELOG, `THIRD_PARTY_LICENSES.md`,
      `NOTICE`, `AGENTS.md` и результат задачи обновлены.
- [x] В git нет реальных аудио, транскриптов, PII, ключей, эмбеддингов,
      баз и абсолютных путей.
- [x] Сделан осмысленный коммит и push в `origin/main`; CI зелёный.

## Результат

ASR-адаптер реализован:

- `src-tauri/Cargo.toml`: `reqwest` 0.13.5 (`json`, `multipart`,
  `rustls-no-provider`, `stream`), `rustls` 0.23.48 с ring (без
  `aws-lc-rs`), `tokio` только для тестов.
- `src-tauri/src/asr/`:
  - `AsrConfig` с env-загрузкой, валидацией URL (https или loopback-http),
    redacted `Debug`, лимитами и таймаутами;
  - `AsrClient::transcribe` проверяет файл, отправляет multipart с
    `response_format=verbose_json` и word timestamps, ставит Bearer-токен,
    читает ответ с лимитом;
  - повторная попытка без `timestamp_granularities` при явной ошибке
    провайдера;
  - `wire` парсит `verbose_json`, plain text, words/segments, конвертирует
    секунды в миллисекунды, отбрасывает битые таймкоды;
  - `AsrError` покрывает конфигурацию, файлы, HTTP/timeout, статусы,
    неверный JSON и превышение размера;
  - санитайзер ошибок заменяет endpoint/ключ, убирает control-символы и
    ограничивает длину.
- `src-tauri/src/lib.rs`: `Option<AsrClient>` в Tauri state; без
  `MEETINGMEMORY_ASR_URL` клиент не создаётся.
- Тесты: 58 Rust-тестов, из них 21 новый — конфигурация, endpoint,
  redaction, парсер, запрос, fallback, ошибки, лимиты и файловые ошибки.
  HTTP-мок работает на loopback, внешняя сеть не нужна.
- Документы: `PROJECT.md` §4/§6/§8/§9 и журнал, README EN/RU, CHANGELOG,
  `THIRD_PARTY_LICENSES.md`, `NOTICE`, `AGENTS.md`, это задание.

Проверено локально на Linux x64:

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo check --all-targets`, `cargo test --all-targets` — проходят
  (58 тестов);
- `npm run ci` и `npm run tauri build -- --no-bundle` — проходят;
- проверки `git grep`/`git ls-files` не находят секретов, ключей, аудио,
  моделей, баз и абсолютных путей.

Диаризация, эмбеддинги, матчинг, выравнивание, запись в БД, UI,
Tauri-команды, очередь, retention, keychain, выбор провайдера и chunking в
задачу не входили.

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

- запустить собранное приложение без `MEETINGMEMORY_ASR_URL` и убедиться,
  что окно открывается и ASR-клиент не создаётся;
- запустить с мок-endpoint'ом (или локальным Speaches/whisper.cpp) и
  проверить, что аудио уходит только при явной настройке;
- после push проверить, что CI остался зелёным.

## Риски

| Риск | Митигация |
|---|---|
| Провайдер не отдаёт words или называет поля иначе | толерантный парсер, fallback на сегменты, `word_timestamps=false`, фикстуры |
| Провайдер отвергает `timestamp_granularities` | одна повторная попытка без параметра |
| Долгий запрос на 2-часовой записи | настраиваемый timeout, потоковый upload; очередь/прогресс — TASK-013 |
| Ключ или URL утекают в лог/ошибку | redacted `Debug`, санитайзер, тесты на отсутствие секрета |
| Отправка аудио в облако или по HTTP | `https` обязателен вне loopback, редиректы запрещены, клиент только при явной env-конфигурации |
| Огромный ответ или HTML вместо JSON | лимит тела, короткое сообщение об ошибке |
| Флейки сетевых тестов | только локальный TCP-мок, внешняя сеть не используется |
| Тяжёлая TLS-зависимость | ring вместо aws-lc-rs, без OpenSSL |

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md §4–§9, docs/adr/0001-speaker-stack.md,
docs/speaker-identity.md §1–§2 и §13, tasks/TASK-008-audio-import-ffmpeg.md и
tasks/TASK-009-asr-adapter.md. Выполни TASK-009: добавь Rust-модуль asr с
конфигурацией из env, OpenAI-совместимым multipart-запросом к
/v1/audio/transcriptions, парсингом verbose_json (words/segments), типизированными
ошибками, санитайзером ключа/URL, лимитами и тестами на локальном TCP-моке.
Подключи Option<AsrClient> в Tauri setup только при заданном
MEETINGMEMORY_ASR_URL; не добавляй команды и UI. Не реализуй диаризацию,
матчинг, выравнивание, запись в БД, очередь, retention, keychain и выбор
провайдера; не добавляй реальные данные, PII, секреты, абсолютные пути и
облачные зависимости. Обнови PROJECT.md, README EN/RU, CHANGELOG,
THIRD_PARTY_LICENSES.md, NOTICE, AGENTS.md (после TASK-009 — TASK-010) и
результат задачи. Прогони npm run ci, cargo fmt/clippy/check/test и
npm run tauri build -- --no-bundle. Проверь DoD, сделай коммит и push в
origin/main.
```
