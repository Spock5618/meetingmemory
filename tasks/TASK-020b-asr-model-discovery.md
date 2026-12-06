# TASK-020b — IMPL: подключение ASR и выбор модели из доступных

Status: DONE (2026-12-06)
Type: IMPL (проверка ASR-endpoint, `GET /models`, селект реально доступных
моделей, ручной fallback и инструкции; без отправки аудио при проверке)
Оценка: 2–3 дня
Зависимости: TASK-020 (settings, keychain, runtime, `AsrForm`, DTO и ошибки),
TASK-009 (`AsrConfig`/`AsrClient`, URL и redirects), TASK-006 (RU/EN и
документы). TASK-022 отвечает за бандлинг моделей диаризации и не входит в
эту задачу.
Приоритет: следующий после TASK-020; до TASK-021

## Цель

Убрать ручной ввод имени ASR-модели как основной сценарий. Пользователь
указывает endpoint, нажимает «Проверить подключение», получает список
моделей, которые реально отдаёт OpenAI-совместимый сервер, и выбирает модель
из селекта. Если сервер не поддерживает `GET /models`, остаётся понятный
ручной ввод с объяснением. Если подключение не удалось — UI показывает
безопасный код и пошаговую инструкцию, а не технический текст сервера.

Проверка подключения — metadata-only: приложение запрашивает только список
моделей и не отправляет аудио. Согласие на отправку аудио по-прежнему
требуется для удалённого ASR при запуске обработки.

## Текущее состояние

- `src/features/settings/AsrForm.tsx` используется и в онбординге, и в
  «Настройках». Поля `provider`, `baseUrl`, `model`, `language`, `apiKey`
  сейчас текстовые; `model` можно ввести только вручную.
- Backend `AsrConfig` проверяет URL: `https` везде, `http` только для
  loopback, credentials/query/fragment запрещены, redirects отключены,
  `asr_api_key` не логируется. `AsrClient` умеет только
  `POST /audio/transcriptions`; запроса `GET /models` нет.
- `AsrConfig::endpoint()` собирает `.../audio/transcriptions` из base URL, но
  публичного построения `.../models` нет.
- `AsrError` уже содержит `Http`, `Timeout`, `Status { status, message }`,
  `InvalidResponse`; сообщения провайдера санитизируются.
- TASK-020 явно вынес «тест-запрос к endpoint» за рамки. Эта задача
  пересматривает только metadata-only probe: аудио и транскрипция по-прежнему
  вне объёма.
- В `UiErrorCode` уже есть `invalid_asr_config`; кодов для probe нет.
- Диаризация и эмбеддинги — локальные ONNX-модели. В TASK-020 каталог только
  показывает `installed`/`compatible`; скачивание, SHA-256, лицензии и
  бандлинг — TASK-022. В релизе модели должны поставляться с приложением,
  поэтому пользователь не должен выбирать ONNX-файлы.
- Во frontend нет `probe`-команды, состояния проверки, списка моделей и
  инструкций. i18n-ключи для новых состояний отсутствуют.
- В git нет реальных endpoint'ов, ключей, аудио, моделей и PII.

Перед началом прочитать:

- `AGENTS.md` — правила, команды, безопасность;
- `PROJECT.md` §4–§9 — слои, данные, ASR, приватность;
- `docs/adr/0011-settings-and-models.md`, `docs/adr/0006-ui-commands-and-worker.md`,
  `docs/adr/0005-audio-retention-in-rust.md`;
- `tasks/TASK-009-asr-adapter.md`, `tasks/TASK-020-onboarding-settings-models.md`;
- `src-tauri/src/asr/config.rs`, `client.rs`, `error.rs`, `wire.rs`,
  `commands/dto.rs`, `commands/error.rs`, `commands/mod.rs`,
  `commands/service.rs`, `settings/asr.rs`, `settings/error.rs`;
- `src/features/settings/AsrForm.tsx`, `api.ts`, `types.ts`,
  `useSettingsStore.ts`, `Onboarding.tsx`, `SettingsScreen.tsx`,
  `src/i18n/locales/`.

## Зафиксированные решения

1. **Проверка — только список моделей.** `probe_asr_models` делает
   `GET {base}/models`, не отправляет аудио, не создаёт job, не пишет в
   SQLite и не меняет keychain. Это принципиально: probe не должен выглядеть
   как тестовая транскрипция.
2. **Endpoint для моделей.** Если base URL указывает на
   `.../audio/transcriptions`, перед добавлением `/models` этот суффикс
   отрезается. Для `http://127.0.0.1:8000/v1` запрос идёт на
   `http://127.0.0.1:8000/v1/models`, для host-only — на `/models`.
   Используются те же правила схемы, loopback и отсутствия
   credentials/query/fragment, что и у `AsrConfig`.
3. **Запрос безопасный.** Redirects отключены, timeout короткий (10 с),
   размер ответа ограничен, User-Agent `MeetingMemory/<version>`,
   `Authorization: Bearer <key>` только при наличии ключа. URL, ключ и сырой
   ответ не попадают в `Debug`, `Display`, логи и ошибки.
4. **Поддерживаемые форматы ответа:**
   - `{"data":[{"id":"whisper-1"}]}`;
   - `{"models":[{"id":"whisper-1"}]}`;
   - `["whisper-1"]` или `{"data":["whisper-1"]}`.
   Неизвестный формат — `asr_probe_unsupported`, а не паника и не пустой
   успешный список.
5. **Стабильные коды ошибок:**
   - `invalid_asr_config` — URL не прошёл общие правила;
   - `asr_probe_failed` — сеть, timeout, 5xx;
   - `asr_probe_unauthorized` — 401/403;
   - `asr_probe_unsupported` — 404/405 или неизвестный JSON.
   Текст провайдера не сериализуется. Для диагностики достаточно кода и
   инструкции.
6. **Remote probe без аудио-согласия.** Проверка списка моделей не является
   отправкой аудио, поэтому разрешена и для удалённого endpoint. UI явно
   пишет, что аудио при проверке не отправляется. `start_meeting` по-прежнему
   требует `asr_cloud_consent`, если endpoint не loopback.
7. **Селект моделей, но с fallback.** Успешный probe заполняет `<select>`.
   Если `/models` не поддерживается или вернул пустой список, UI переключается
   на ручной ввод с объяснением. Если сохранённая модель отсутствует в списке,
   она остаётся выбранной и помечается предупреждением, а не теряется.
8. **Provider пока не селект.** Поддерживается только
   `openai-compatible`. В онбординге это фиксированная подпись, в настройках —
   тот же фиксированный тип; фиктивный селект из одного пункта не добавляем.
9. **Язык — селект.** `auto` (пустое значение), `ru`, `en`, `de`, `fr`, `es`,
   `it`, `pt`, `uk`, `pl`, `tr`, `zh`, `ja` и «Другой…» с текстовым полем.
   Если сохранён неизвестный код, сразу открывается режим «Другой…».
   Названия языков локализуются через i18n/`Intl.DisplayNames`, без хардкода.
10. **Probe не сохраняет результат.** Список моделей живёт в состоянии
    формы; после перезапуска его снова получают кнопкой проверки. Сохранение
    настроек остаётся отдельным действием и не требует успешного probe.
11. **Диаризация — TASK-022.** Онбординг объясняет, что модели диаризации
    входят в релизную сборку. В dev-сборке при отсутствии файлов показывается
    статус и инструкция для разработчика; выбор ONNX-файлов через UI не
    добавляется.
12. **Новых миграций и прав нет.** Используются существующие команды,
    capability и `AsrConfig`-правила. Новых зависимостей нет: probe
    использует уже подключённый `reqwest`.

## Объём работ

### 1. Backend: probe

Создать `src-tauri/src/asr/probe.rs`:

```rust
pub struct AsrProbe {
    http: reqwest::Client,
    base_url: Url,
    api_key: Option<String>,
}

pub struct ProbeModels {
    pub models: Vec<String>,
}

impl AsrProbe {
    pub fn new(base_url: &str, api_key: Option<&str>) -> AsrResult<Self>;
    pub fn models_endpoint(&self) -> Url;
    pub async fn list_models(&self) -> AsrResult<Vec<String>>;
}
```

- Переиспользовать/сделать `pub(crate)` общие хелперы `AsrConfig`:
  `parse_base_url`, `validate_endpoint_url`, `is_loopback`.
- `models_endpoint`: убрать хвостовой `/audio/transcriptions` (с учётом
  trailing slash), затем добавить `/models`.
- Ограничить ответ, например 1 МиБ.
- Парсер вынести в чистую функцию `parse_models(body: &[u8]) ->
  AsrResult<Vec<String>>`, чтобы тестировать без сети.
- Санитизировать ID: убрать control-символы, обрезать до 128 символов,
  отбросить пустые, дедуплицировать, ограничить 200 моделями, отсортировать
  по `id` для стабильного UI.
- `Debug` для `AsrProbe` не печатает URL и ключ (или не реализуется вообще).

Ошибки:

- `AsrError::ProbeUnsupported` или маппинг в команде по статусу/формату;
- `AsrError::Status` уже есть; 401/403 и 404/405 различаются по коду;
- новые сообщения не содержат endpoint и ключ.

### 2. Команда и DTO

`commands/dto.rs`:

```rust
#[serde(rename_all = "camelCase")]
pub struct AsrProbeInput {
    pub base_url: String,
    pub api_key: Option<String>, // write-only, не сохраняется
}
```

Команда в `commands/mod.rs`:

```text
probe_asr_models(input: AsrProbeInput) -> Vec<String>
```

- `async`, без `spawn_blocking`: запрос сетевой.
- Ключ: `input.api_key`, иначе сохранённый keychain, иначе env (как в
  `settings::load_asr`).
- URL валидируется до запроса.
- Ничего не пишет в БД/keychain.
- Возвращает только `Vec<String>`; ошибки — `UiError`.

`commands/error.rs`:

```text
asr_probe_failed
asr_probe_unauthorized
asr_probe_unsupported
```

`invalid_asr_config` уже существует. `UiError` остаётся `{ code }`.

### 3. Frontend

`src/features/settings/api.ts`:

```ts
probeAsrModels(input: AsrProbeInput): Promise<string[]>
```

`src/features/settings/types.ts`:

```ts
interface AsrProbeInput { baseUrl: string; apiKey: string | null }
type AsrProbeState = "idle" | "checking" | "ok" | "failed" | "unsupported";
```

`AsrForm.tsx`:

- кнопка «Проверить подключение» рядом с endpoint;
- состояния проверки и `role="status"`/`role="alert"`;
- успех: `<select>` с моделями, авто-выбор сохранённой модели или первой;
- сохранённая модель отсутствует в списке — отдельный пункт с пометкой
  «нет в списке сервера»;
- `unsupported`/пустой список: ручной ввод модели + объяснение;
- ошибка: код, кнопка «Повторить», раскрываемая инструкция;
- язык: `<select>` + «Другой…»;
- provider — фиксированная подпись;
- API key и consent не меняются;
- при удалённом endpoint — предупреждение, но probe разрешён без
  аудио-согласия; текст это объясняет;
- сохранение настроек не требует успешного probe.

`Onboarding.tsx`:

- шаг ASR использует обновлённый `AsrForm`;
- инструкция объясняет, что нужно запустить локальный OpenAI-совместимый
  сервер и нажать проверку;
- шаг «Модели» объясняет, что диаризация и ONNX Runtime будут включены в
  релизную сборку; в dev-сборке — статус и инструкция для разработчика.

`SettingsScreen.tsx`:

- тот же ASR-блок;
- в диагностике можно показать, что список моделей не сохраняется.

i18n (`ru.json`, `en.json`):

- `settings.asr.checkConnection`, `checking`, `connected`, `probeFailed`,
  `probeUnsupported`, `probeUnauthorized`, `retry`, `manualModel`,
  `manualModelHint`, `savedModelMissing`, `instructions.*`,
  `remoteProbeNotice`;
- `errors.asr_probe_*`;
- `onboarding.asr.*` и `onboarding.models.*` обновляются;
- одинаковый набор ключей, `npm run i18n:check`.

### 4. Тесты

Rust (без реальной сети):

- `models_endpoint` для `/v1`, host-only, `/v1/`, полного
  `/audio/transcriptions` и `/audio/transcriptions/`;
- парсер OpenAI `data[].id`, `models[].id`, массив строк, пустой список,
  неизвестный формат;
- санитизация/дедупликация/сортировка/лимиты ID;
- 401/403 → unauthorized, 404/405 → unsupported, 500/timeout → failed
  (через чистый маппинг статуса/ошибки, без сетевого сервера);
- URL с credentials/query/fragment и `http` non-loopback отклоняются;
- `Debug`/сериализация ошибок не содержат URL и ключ;
- probe не вызывает `POST /audio/transcriptions` и не пишет в БД/keychain.

Frontend (Vitest + Testing Library, mock `invoke`):

- успешный probe показывает селект с моделями;
- сохранённая модель выбирается автоматически;
- модель не из списка остаётся выбранной с предупреждением;
- `unsupported` переключает на ручной ввод;
- `failed`/`unauthorized` показывают локализованную ошибку и инструкцию;
- кнопка «Повторить» вызывает probe снова;
- язык `auto`, `ru` и «Другой…» сохраняются корректно;
- remote endpoint показывает предупреждение, но probe не требует
  аудио-согласия;
- сохранение ASR без probe работает и не теряет введённую модель;
- RU/EN без хардкода.

### 5. Документы

- `PROJECT.md` §6/§7 — probe списка моделей, metadata-only, remote notice,
  fallback;
- `docs/adr/0011-settings-and-models.md` — дополнение о discovery, отсутствии
  аудио и границах TASK-022;
- `README.md` и `README.ru.md` — как подключить ASR, что список моделей
  запрашивается кнопкой, `/models` опционален;
- `CHANGELOG.md` — запись в `Unreleased`;
- `AGENTS.md` — TASK-020b DONE после выполнения, следующая TASK-021;
- этот файл — статус, результат, проверки, handoff.

## Вне объёма

- Отправка тестового аудио, тестовая транскрипция и любые сетевые вызовы
  `/audio/transcriptions` из probe.
- Скачивание, SHA-256, лицензии, бандлинг ONNX Runtime/моделей — TASK-022.
- Выбор локальных ONNX-файлов через UI.
- Новые ASR-провайдеры, provider-specific auth, OAuth, Azure/OpenAI/Groq
  presets.
- Автоматическое сохранение списка моделей или его кэширование между
  запусками.
- Автоподстановка endpoint/порта и выбор конкретного ASR-сервера по умолчанию.
- LLM-анализ, облако по умолчанию, реальные данные и ключи в git.

## Definition of Done

- [x] Пользователь вводит endpoint, нажимает «Проверить подключение» и видит
      модели, которые вернул сервер.
- [x] Модель выбирается селектом; сохранённая модель не теряется, даже если
      её нет в списке.
- [x] Если `/models` не поддерживается, доступен ручной ввод с объяснением.
- [x] Ошибки показываются стабильными кодами и понятной инструкцией.
- [x] Probe не отправляет аудио, не создаёт job, не пишет в SQLite/keychain.
- [x] Remote probe не требует аудио-согласия, но `start_meeting` по-прежнему
      требует его для удалённого ASR.
- [x] Язык выбирается из списка или вводится вручную.
- [x] Шаг диаризации объясняет, что модели будут включены в релиз; выбора
      ONNX-файлов нет.
- [x] RU/EN покрывают все новые строки; `npm run i18n:check` проходит.
- [x] Rust- и frontend-тесты покрывают endpoint/парсер/коды/состояния UI.
- [x] `npm run ci`, `cargo fmt --check`, `cargo clippy -D warnings`,
      `cargo check`, `cargo test`, `npm run tauri build -- --no-bundle`
      проходят.
- [x] `PROJECT.md`, ADR 0011, README EN/RU, CHANGELOG, AGENTS и этот файл
      обновлены.
- [x] В git нет реальных endpoint'ов, ключей, аудио, моделей, PII и
      абсолютных путей.
- [x] Сделан осмысленный коммит.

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

Дополнительно вручную:

- запустить локальный OpenAI-совместимый ASR-сервер с известными моделями;
- проверить успешный probe и выбор модели;
- проверить сервер без `/models` — должен быть ручной fallback;
- проверить неверный порт/ключ — безопасный код и инструкция;
- убедиться, что probe не создаёт job и в логах нет URL/ключа;
- проверить remote endpoint: probe работает, но запуск обработки без
  согласия возвращает `asr_consent_required`;
- проверить, что список моделей не сохраняется после перезапуска;
- проверить, что онбординг и настройки используют один и тот же блок.

## Риски

| Риск | Митигация |
|---|---|
| `/models` есть не у всех серверов | `asr_probe_unsupported` и ручной fallback |
| Сервер вернул нестандартный JSON | поддержать три формата; иначе безопасный код |
| Ключ утекает в лог/ошибку | не логировать запрос, санитизировать, тесты сериализации |
| Probe воспринимается как отправка аудио | metadata-only, текст в UI, отсутствие вызова transcriptions, тест |
| Remote probe обходит согласие | согласие проверяется в `start_meeting`, не в probe |
| Долгий/зависший сервер | timeout 10 с, кнопка «Повторить» |
| Огромный список моделей ломает UI | лимит 200 и 128 символов на ID |
| Сохранённая модель исчезает из списка | оставлять выбранной с предупреждением |
| Скачивание моделей случайно попадает в задачу | TASK-022, явный out-of-scope |
| Новые строки хардкодятся | i18n:check и ESLint |

## Этапы выполнения

1. `asr/probe.rs`: endpoint `/models`, парсер, лимиты, ошибки, тесты.
2. Команда `probe_asr_models`, DTO, коды ошибок, регистрация в `lib.rs`.
3. Frontend API/types, состояние probe, селект модели, ручной fallback,
   селект языка, инструкции; i18n.
4. Обновление онбординга и текста про диаризацию.
5. Тесты backend/frontend; ручные проверки.
6. PROJECT/ADR/README/CHANGELOG/AGENTS; полный CI и коммит.

## Результат

Реализовано:

- `src-tauri/src/asr/probe.rs` — `AsrProbe` и `ProbeModels`, безопасный
  `GET {base}/models` (redirects off, timeout 10 с, ответ ≤ 1 МиБ,
  User-Agent, Bearer только при ключе), построение endpoint из base/full URL,
  чистый `parse_models` с четырьмя форматами, санитизация/дедупликация/
  сортировка/лимиты 200×128, маппинг 401/403 и 404/405, redacted `Debug`.
- `AsrError::ProbeUnauthorized`/`ProbeUnsupported`; `UiErrorCode`
  `asr_probe_failed`, `asr_probe_unauthorized`, `asr_probe_unsupported` и
  `UiError::from_asr_probe` без URL/ключа/тела провайдера.
- DTO `AsrProbeInput { baseUrl, apiKey }` (write-only), команда
  `probe_asr_models` и сервис: ключ из input → keychain → env, без БД,
  job'ов и записи в keychain. Команда зарегистрирована в `lib.rs`.
- `AsrForm` переработан: фиксированный provider, кнопка проверки, состояния
  `idle/checking/ok/failed/unsupported`, селект моделей, сохранение
  отсутствующей модели с предупреждением, ручной fallback, локализованные
  ошибки, «Повторить», раскрываемая инструкция, селект языка с «Другой…»,
  `remoteProbeNotice`. Онбординг и настройки используют один компонент;
  шаг моделей объясняет релизную поставку диаризации/ONNX Runtime.
- RU/EN ключи, диагностика о несохранении списка, тесты backend/frontend.

## Проверки

Выполнено локально:

```text
npm run ci                         ok: lint, typecheck, 66 tests, i18n 385 keys, build
cargo fmt --check                  ok
cargo clippy --all-targets -- -D warnings  ok
cargo check --all-targets          ok
cargo test --all-targets           ok: 354 passed, 1 ignored
npm run tauri build -- --no-bundle ok: release binary built
```

`cargo test probe` дополнительно подтверждает endpoint, парсер, лимиты,
redacted `Debug`, маппинг кодов и HTTP `GET /models` без тела/аудио. В
окружении проверки не было системных `-dev` пакетов GTK/WebKit, поэтому
использован локальный `PKG_CONFIG_PATH`-стаб с runtime-библиотеками; код
проекта и CI-команды не менялись.

Ручные проверки с реальным локальным ASR-сервером (успешный probe, сервер без
`/models`, неверный порт/ключ, remote без consent) не выполнялись: в
репозитории нет endpoint'а, ключа и аудио, а реальные данные в git запрещены.
Поведение покрыто HTTP-моком и тестами UI.

## Handoff

Следующая задача — TASK-021 (автообновление и подпись), затем TASK-022
(сборки трёх платформ, бандлинг ONNX Runtime/моделей и ffmpeg). TASK-020b
не меняет схему БД, каталог моделей, `start_meeting`-consent и формат
экспорта; список моделей намеренно не кэшируется.

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md §4–§9, docs/adr/0011-settings-and-models.md,
docs/adr/0006-ui-commands-and-worker.md, tasks/TASK-009-asr-adapter.md,
tasks/TASK-020-onboarding-settings-models.md и
tasks/TASK-020b-asr-model-discovery.md. Выполни TASK-020b: подключение ASR и
выбор модели из доступных. Добавь metadata-only `GET /models` probe без
аудио и без записи в БД/keychain, селект реально доступных моделей, ручной
fallback, понятные коды ошибок и инструкции, селект языка, обновлённый
онбординг и настройки, RU/EN и тесты. Не отправляй аудио при проверке, не
добавляй скачивание/бандлинг моделей, выбор ONNX-файлов, новых провайдеров,
OAuth и реальные данные. Работай этапами, после каждого этапа обновляй
«Текущее состояние» и запускай релевантные проверки.
```
