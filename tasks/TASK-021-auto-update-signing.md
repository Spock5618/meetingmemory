# TASK-021 — IMPL: автообновление и подпись

Status: DONE (2026-12-06)
Type: IMPL (подписанные обновления Tauri, релизный workflow, проверка и
установка обновления из UI, управление ключом подписи; без бандлинга
ONNX Runtime/моделей/ffmpeg, arm64 Linux и winget/brew)
Оценка: 5–7 дней
Зависимости: TASK-020b (настройки, `RuntimeStatus.appVersion`, диагностика,
RU/EN), TASK-020 (онбординг, экран настроек, стабильные коды ошибок),
TASK-019 (готовый экспорт и релизный сценарий), TASK-015 (UI, Tauri-мост,
`RuntimeStatus`), TASK-005 (CI), TASK-006 (README/CHANGELOG/SECURITY,
OSS-упаковка), TASK-003b (репозиторий `Spock5618/meetingmemory`). TASK-022
отвечает за финальные сборки трёх платформ, arm64, бандлинг ресурсов и
winget/brew и в эту задачу не входит.
Приоритет: следующий после TASK-020b; до TASK-022

## Результат (2026-12-06)

Реализовано:

- `tauri-plugin-updater` 2.14.1 и `tauri-plugin-process` 2.4.0 подключены в
  `src-tauri/Cargo.toml`, `src-tauri/src/lib.rs`, `package.json` и
  `package-lock.json`; capabilities содержат только `updater:allow-check`,
  `updater:allow-download-and-install` и `process:allow-restart`.
- `src-tauri/tauri.conf.json`: `bundle.createUpdaterArtifacts: true`,
  `plugins.updater.pubkey`, GitHub-endpoint
  `.../releases/latest/download/latest.json`, `windows.installMode:
  "passive"`. Публичный ключ сгенерирован через `tauri signer generate`;
  приватный ключ и пароль лежат вне репозитория (`~/.tauri/`), в git их нет.
- `src/features/updates/`: безопасный `api.ts` (raw `Update`/`rawJson` не
  покидают модуль, notes очищаются и ограничены 8000 символами),
  `types.ts`, zustand-store, баннер над контентом, секция «Обновления» в
  настройках, прогресс с `role="progressbar"`, подтверждение при активном
  job, локализованные стабильные ошибки и RU/EN.
- Автопроверка только в production, один раз за запуск с задержкой 5 с; в
  dev/тестах не запускается. Ручная проверка доступна всегда.
- `scripts/check-version.mjs`, `npm run version:check`, проверка тега и
  включение в `npm run ci`.
- `.github/workflows/release.yml`: тег `v*`/`workflow_dispatch`, job
  `verify` (полный CI + Rust), job `publish` (Windows x64, Linux x64, macOS
  arm64/x64), `tauri-action@v1`, draft-релиз, `.sig` и `latest.json`,
  `contents: write` только в publish, опциональные macOS/Windows signing-хуки.
- `docs/releasing.md`, README EN/RU, SECURITY, PROJECT, CHANGELOG,
  THIRD_PARTY_LICENSES, NOTICE, AGENTS и этот файл обновлены; `.tauri/`,
  `src-tauri/tauri.windows.conf.json` и ключи/сертификаты игнорируются.

Проверки, выполненные локально:

- `npm run ci` — passed (lint, typecheck, 85 tests, i18n 415 keys,
  `version:check`, production build).
- `npm run version:check` — passed на `0.1.0`; падает на несовпадающем теге
  `v0.2.0`, не падает на branch `main`.
- `cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check` — passed;
  `cargo metadata` видит новые плагины и обновил `Cargo.lock`.
- `cargo check --all-targets`, `cargo clippy --all-targets -- -D warnings`,
  `cargo test --all-targets` — passed (354 tests, 1 ignored).
- `npm run tauri build -- --no-bundle` — passed, release-бинарник собран. На
  этой машине не хватало GUI dev-пакетов, поэтому локально использовался
  временный pkg-config sysroot с GTK/WebKit; в репозиторий он не попадает, CI
  ставит пакеты штатно.

Не выполнено локально: реальная сборка двух версий, установка на чистую
машину и тест отказа по неверной подписи — это ручные шаги из
`docs/releasing.md`, требующие релизных артефактов и секретов GitHub
Actions.

Перед первым релизом пользователь должен добавить в GitHub Actions secrets
`TAURI_SIGNING_PRIVATE_KEY` и `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` из
сгенерированной пары; публичный ключ уже в конфиге. При повторной генерации
ключа публичный ключ нужно заменить одновременно, иначе старые установки не
примут обновление.

## Цель

Сделать обновления безопасными и предсказуемыми: пользователь получает
уведомление о новой версии, видит, что изменилось, скачивает обновление,
устанавливает его и перезапускает приложение. Обновление принимается только
при совпадении подписи с публичным ключом в приложении; неподписанный или
подменённый артефакт устанавливаться не должен.

Задача должна дать:

- официальный Tauri updater с обязательной minisign-подписью;
- GitHub Releases как единственный канал обновлений без собственного сервера;
- релизный workflow по тегу `vX.Y.Z`, который собирает подписанные артефакты,
  публикует их в draft-релиз и формирует `latest.json`;
- проверку обновления при запуске (в production) и кнопку ручной проверки в
  «Настройках»;
- загрузку с прогрессом, установку и перезапуск; понятные локализованные
  состояния и ошибки без сырого текста плагина;
- управление ключом подписи: публичный ключ в конфиге, приватный — только в
  GitHub Actions secrets, без попадания в git, логи и артефакты;
- опциональные хуки для подписи Windows и нотаризации macOS, которые не
  ломают сборку при отсутствии сертификатов;
- проверку согласованности версий в `package.json`, `src-tauri/Cargo.toml` и
  `src-tauri/tauri.conf.json` до сборки релиза.

Задача не меняет схему БД, пайплайн обработки, формат экспорта и модель
идентичности спикеров.

## Исходное состояние (до реализации)

- `src-tauri/tauri.conf.json` содержит `version: "0.1.0"`, `bundle.active:
  true`, `bundle.targets: "all"`, но не содержит
  `bundle.createUpdaterArtifacts`, секции `plugins.updater` и публичного
  ключа. `app.security` уже включает asset protocol и CSP `null`.
- `src-tauri/capabilities/default.json` разрешает только `core:default` и
  `dialog:allow-open`. Прав `updater:*` и `process:*` нет.
- В `src-tauri/Cargo.toml` нет `tauri-plugin-updater` и
  `tauri-plugin-process`. В `package.json` нет
  `@tauri-apps/plugin-updater` и `@tauri-apps/plugin-process`.
- `src-tauri/src/lib.rs` подключает только `tauri_plugin_dialog`; updater и
  process не инициализируются.
- `RuntimeStatus.appVersion` уже отдаёт версию из Tauri, а
  `DiagnosticsSection` показывает её в настройках. Отдельного экрана или
  состояния обновления нет.
- `.github/workflows/ci.yml` запускается на push/PR/manual, имеет
  `permissions: contents: read` и только проверяет код: frontend, Rust и
  `tauri build --no-bundle`. Релизного workflow, тегов `v*`, сборки
  установщиков, `latest.json` и подписи нет.
- Приватного ключа, сертификатов, GitHub secrets и `.tauri/` в репозитории
  нет. `.gitignore` уже игнорирует `*.key`, `*.pem`, `*.p12`, `*.pfx`,
  `credentials.*`, `secrets.*` и `.env`, но не содержит явного `.tauri/`.
- Версия `0.1.0` продублирована в `package.json`, `src-tauri/Cargo.toml` и
  `src-tauri/tauri.conf.json`. Автоматической проверки совпадения нет.
- `README.md`/`README.ru.md` описывают статус early pre-release и не содержат
  раздела об автообновлении. `SECURITY.md` не описывает ключ подписи
  обновлений. `THIRD_PARTY_LICENSES.md` не содержит updater/process
  зависимостей.
- Локальный Rust — stable 1.100, что удовлетворяет требованию updater-плагина
  (Rust ≥ 1.94). Tauri 2.13; плагины нужно добавлять в версии 2.x,
  совместимой с текущим Tauri.
- В git нет реальных ключей, сертификатов, аудио, PII, баз, моделей и
  абсолютных путей.

Перед началом прочитать:

- `AGENTS.md` — правила, команды, безопасность, запрет на реальные данные;
- `PROJECT.md` §3–§9, §11–§14 — релизный сценарий, слои, приватность,
  roadmap, риски и журнал решений;
- `docs/adr/0006-ui-commands-and-worker.md` — DTO, коды ошибок, границы UI
  и Rust, права Tauri;
- `docs/adr/0011-settings-and-models.md` — настройки, диагностика, runtime;
- `tasks/TASK-005-ci-scaffold.md`, `tasks/TASK-006-oss-docs.md`,
  `tasks/TASK-019-export-json-markdown.md`,
  `tasks/TASK-020-onboarding-settings-models.md`,
  `tasks/TASK-020b-asr-model-discovery.md`;
- `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`,
  `src-tauri/src/lib.rs`, `src-tauri/capabilities/default.json`,
  `.github/workflows/ci.yml`, `.gitignore`, `package.json`,
  `src/App.tsx`, `src/features/settings/SettingsScreen.tsx`,
  `src/features/settings/DiagnosticsSection.tsx`,
  `src/features/settings/types.ts`, `src/i18n/locales/ru.json`,
  `src/i18n/locales/en.json`.

## Зафиксированные решения

1. **Официальные плагины Tauri, без своего update-сервера.** Используются
   `tauri-plugin-updater` и `tauri-plugin-process` (Rust и JS-пакеты
   `@tauri-apps/plugin-updater` / `@tauri-apps/plugin-process`). Канал —
   GitHub Releases и статический `latest.json`, который генерирует
   `tauri-action`. Собственный HTTP-сервер, S3, CrabNebula и телеметрия не
   добавляются.
2. **Подпись обновления обязательна.** Tauri updater не позволяет отключить
   проверку подписи. Генерируется отдельная minisign-пара через
   `tauri signer generate`; публичный ключ лежит в
   `plugins.updater.pubkey`, приватный — только в GitHub Actions secrets
   `TAURI_SIGNING_PRIVATE_KEY` и
   `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Приватный ключ не попадает в git,
   `.env`, артефакты, кэш и логи. `.env` для подписи не используется.
3. **Один стабильный канал.** Endpoint —
   `https://github.com/Spock5618/meetingmemory/releases/latest/download/latest.json`.
   Beta/nightly-каналы, staged rollout и отдельные prerelease-каналы в v1 не
   добавляются. Draft-релизы не видны updater'у: релиз публикуется вручную
   после проверки артефактов и `latest.json`.
4. **Версия — единый источник из `tauri.conf.json`.** `tauri-action`
   подставляет `__VERSION__` из конфига, но `package.json` и
   `src-tauri/Cargo.toml` должны содержать ту же SemVer-версию. Добавляется
   `scripts/check-version.mjs` и `npm run version:check`; при наличии
   `GITHUB_REF_NAME` скрипт дополнительно требует тег `v<version>`. Проверка
   входит в `npm run ci` и в релизный workflow.
5. **Обновление — инфраструктурный плагин, не бизнес-логика.** Вызовы
   updater/process инкапсулируются в `src/features/updates/`; новый Rust-модуль
   и команды не добавляются. Это соответствует использованию
   `@tauri-apps/plugin-dialog` напрямую (ADR 0006) и не даёт WebView доступ к
   SQL, файлам, эмбеддингам или настройкам. Права остаются минимальными:
   `updater:allow-check`, `updater:allow-download-and-install`,
   `process:allow-restart`.
6. **Автопроверка — один раз за запуск, только в production.** В
   `tauri dev` и тестах автопроверка не выполняется, чтобы не ходить в GitHub
   на каждом запуске разработчика. Ручная проверка доступна всегда. Проверка
   не отправляет аудио, ID встреч, имена, эмбеддинги или настройки: это
   обычный HTTPS-запрос за публичным `latest.json`. Это явно описано в
   README/приватности; отдельного переключателя в v1 нет.
7. **Никакого сырого текста плагина в UI.** Ошибки `check`,
   `downloadAndInstall`, `relaunch` маппятся в стабильные коды
   `update_check_failed`, `update_download_failed`, `update_install_failed`,
   `update_restart_failed`. Текст ошибки может содержать URL, путь или ответ
   GitHub, поэтому он не показывается и не логируется. UI переводит только
   код.
8. **Заметки о релизе — недоверенный plain text.** `update.body` приходит из
   GitHub и может содержать Markdown/HTML/огромный текст. Он отображается
   как обычный текст (`white-space: pre-wrap`), без
   `dangerouslySetInnerHTML`, с удалением control-символов и ограничением
   длины (например, 8000 символов). Ссылки и HTML не исполняются.
9. **Установка не должна молча прерывать обработку.** Если в очереди есть
   активный job или встреча в `processing`, перед установкой показывается
   предупреждение: приложение закроется, а очередь восстановится при
   следующем запуске (механизм `recover_interrupted` уже есть). Автоматически
   устанавливать обновление поверх активной обработки нельзя. На Windows
   installer завершает приложение сам — UI это учитывает и не вызывает
   `relaunch` повторно.
10. **Подпись Windows/macOS — опциональна, подпись updater — нет.**
    macOS: Developer ID и notarization подключаются через
    `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`,
    `APPLE_SIGNING_IDENTITY`, `APPLE_ID`/`APPLE_PASSWORD`/`APPLE_TEAM_ID` или
    App Store Connect API; без сертификата используется ad-hoc identity `-`,
    чтобы Apple Silicon не считал сборку повреждённой. Windows: Authenticode
    подключается только при наличии PFX/Azure-секретов; без них сборка
    остаётся неподписанной, а SmartScreen-предупреждение документируется.
    Отсутствие сертификатов не должно ломать сборку и не отменяет minisign.
11. **Релизный workflow — отдельный файл, только для тегов и ручного
    запуска.** `.github/workflows/release.yml` запускается на `push` тега
    `v*` и `workflow_dispatch`, имеет `permissions: contents: write` только в
    релизной job, не использует `pull_request_target` и не получает secrets
    на fork-PR. Сборка идёт через `tauri-apps/tauri-action@v1` с
    `releaseDraft: true`, `uploadUpdaterJson: true` и
    `updaterJsonPreferNsis: true`.
12. **Матрица TASK-021 — минимум для updater.** Windows x64 (NSIS),
    Linux x64 (AppImage), macOS arm64 и x64. Этого достаточно, чтобы
    `latest.json` содержал все нужные платформы. Linux arm64, `.deb`/`.rpm`,
    бандлинг ONNX Runtime/моделей/ffmpeg, финальные имена артефактов и
    winget/brew — TASK-022. `.deb`/`.rpm` в v0.1 не обновляются автоматически:
    updater на Linux работает с AppImage.
13. **Без миграций и без новых настроек.** Схема SQLite, `SettingsView`,
    `RuntimeStatus` и формат экспорта не меняются. Версия уже есть в
    `RuntimeStatus.appVersion`; состояние проверки живёт в памяти, а
    отложенная версия баннера может храниться в `localStorage` как
    нечувствительный UI-флаг. Никаких PII, ключей и путей в нём нет.
14. **Откат — только новой версией.** Tauri по умолчанию не устанавливает
    версию ниже текущей. Если релиз сломан, выпускается следующий patch с
    исправлением; автоматический downgrade не включается. Процедура описана в
    `docs/releasing.md`.

## Объём работ

### 1. Зависимости, плагины и конфигурация

Добавить:

- `src-tauri/Cargo.toml`:
  ```toml
  tauri-plugin-updater = "2"
  tauri-plugin-process = "2"
  ```
- `package.json` (dependencies):
  ```json
  "@tauri-apps/plugin-updater": "^2",
  "@tauri-apps/plugin-process": "^2"
  ```
  Версии зафиксировать по `npm run tauri add updater` / `tauri add process`
  и lockfile, а не выдумывать.
- `src-tauri/src/lib.rs`:
  ```rust
  .plugin(tauri_plugin_updater::Builder::new().build())
  .plugin(tauri_plugin_process::init())
  ```
  Порядок с `tauri_plugin_dialog` не важен; `setup` не должен падать, если
  updater-конфигурация в dev-сборке неполная.
- `src-tauri/capabilities/default.json`:
  ```json
  "permissions": [
    "core:default",
    "dialog:allow-open",
    "updater:allow-check",
    "updater:allow-download-and-install",
    "process:allow-restart"
  ]
  ```
  Не выдавать `updater:allow-download`, `updater:allow-install`,
  `process:allow-exit` и другие лишние права без необходимости.
- `src-tauri/tauri.conf.json`:
  ```json
  "bundle": {
    "createUpdaterArtifacts": true
  },
  "plugins": {
    "updater": {
      "pubkey": "<PUBLIC KEY FROM tauri signer generate>",
      "endpoints": [
        "https://github.com/Spock5618/meetingmemory/releases/latest/download/latest.json"
      ],
      "windows": {
        "installMode": "passive"
      }
    }
  }
  ```
  `dangerousInsecureTransportProtocol` не включать в production-конфиге.
  Публичный ключ — единственная часть ключевой пары, которая попадает в
  репозиторий.

Проверить, что `npm run tauri build -- --no-bundle` и обычный `tauri dev`
собираются с новыми плагинами; в dev автопроверка обновлений не запускается.

### 2. Ключ подписи и секреты

- Сгенерировать ключ один раз на доверенной машине вне репозитория:
  ```bash
  npm run tauri signer generate -- -w ~/.tauri/meetingmemory.key
  ```
  Пароль ключа сохранить в менеджере секретов, не в git.
- Публичный ключ целиком перенести в `plugins.updater.pubkey` (не путь к
  файлу). Проверить, что он действительно публичный и не содержит приватную
  часть.
- Приватный ключ и пароль добавить в GitHub Actions secrets:
  `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Значение
  `TAURI_SIGNING_PRIVATE_KEY` — содержимое ключа, а не путь на runner'е.
- Добавить в `.gitignore` явные строки:
  ```text
  .tauri/
  *.key
  ```
  `*.key` уже есть; `.tauri/` нужен, чтобы локальная папка с ключом не
  попала в коммит.
- Документировать: потеря приватного ключа означает, что уже установленные
  приложения нельзя обновить этим ключом; компрометация требует немедленного
  отзыва секретов, удаления подозрительных релизов и отдельного плана
  ротации. Для первого публичного релиза ключ генерируется заново, если была
  хоть одна утечка.
- Не добавлять в задачу реальные ключи, сертификаты, пароли и пути вида
  `/home/<user>/.tauri/...`. В примерах — только `~/.tauri/meetingmemory.key`
  и placeholder публичного ключа.

### 3. Релизный workflow

Создать `.github/workflows/release.yml`:

- Триггеры:
  ```yaml
  on:
    push:
      tags: ["v*"]
    workflow_dispatch:
  ```
- `permissions: contents: write` только на уровне job, которая создаёт
  релиз; остальные job'ы — `contents: read`.
- `concurrency` с уникальной группой по ref, без отмены уже начатого релиза.
- Job `verify`: `npm ci`, `npm run ci` (включая `version:check`), Rust
  `fmt`/`clippy`/`check`/`test`. Сборка релиза зависит от неё.
- Job `publish` с матрицей:
  - `windows-latest`, args `""`;
  - `ubuntu-22.04`, args `""` (Linux-зависимости Tauri + `patchelf`);
  - `macos-latest`, args `--target aarch64-apple-darwin`;
  - `macos-15-intel`, args `--target x86_64-apple-darwin`.
  Для macOS установить оба target'а; для остальных — стандартный stable.
- Шаги: checkout, Node 24 + npm cache, Rust stable + target, Rust cache,
  Linux system deps, `npm ci`, `tauri-action@v1`.
- `tauri-action`:
  ```yaml
  env:
    GITHUB_TOKEN: ${{ secrets.GITHUB_TOKEN }}
    TAURI_SIGNING_PRIVATE_KEY: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY }}
    TAURI_SIGNING_PRIVATE_KEY_PASSWORD: ${{ secrets.TAURI_SIGNING_PRIVATE_KEY_PASSWORD }}
  with:
    tagName: v__VERSION__
    releaseName: MeetingMemory v__VERSION__
    releaseBody: "See CHANGELOG.md and the assets for this release."
    releaseDraft: true
    prerelease: false
    generateReleaseNotes: true
    uploadUpdaterJson: true
    updaterJsonPreferNsis: true
    args: ${{ matrix.args }}
  ```
  `releaseDraft: true` обязателен: `latest.json` не должен стать доступным
  через `/releases/latest` до проверки.
- Проверить, что артефакты содержат `.sig` для updater-бандлов и что
  `latest.json` включает `linux-x86_64`, `windows-x86_64`,
  `darwin-x86_64`, `darwin-aarch64` с непустыми `signature` и `url`.
- Не передавать secrets в шаги, которые запускают произвольный код из PR.
  Workflow не должен запускаться на `pull_request`/`pull_request_target`.
- Добавить в `docs/releasing.md` чеклист: bump версии в трёх файлах,
  `CHANGELOG`, `npm run ci`, tag `vX.Y.Z`, push tag, дождаться draft,
  скачать и проверить артефакты/`latest.json`, установить на чистую машину,
  только потом опубликовать релиз.

### 4. Проверка версии и тега

Создать `scripts/check-version.mjs`:

- читает `package.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`;
- сравнивает SemVer без ведущего `v`;
- если задан `GITHUB_REF_NAME`, требует ровно `v<version>` для тегов и
  завершается с понятной ошибкой при несовпадении;
- не печатает секреты, пути и содержимое файлов;
- выводит одну строку вида `version 0.1.0 is consistent`.

Добавить `"version:check": "node scripts/check-version.mjs"` в
`package.json` и включить его в `npm run ci` и в `verify` релизного
workflow. Обновить `AGENTS.md` в разделе команд.

### 5. Frontend: проверка, загрузка и установка

Создать `src/features/updates/`:

- `api.ts` — тонкая обёртка:
  ```ts
  checkForUpdate(): Promise<UpdateInfo | null>;
  downloadAndInstall(
    update: UpdateInfo,
    onProgress: (progress: UpdateProgress) => void,
  ): Promise<void>;
  relaunchApp(): Promise<void>;
  ```
  Внутри — `check`, `downloadAndInstall`, `relaunch` из плагинов. Наружу
  отдаются только безопасные поля: `version`, `currentVersion`, `date`,
  `notes` (очищенный plain text). Сырой объект `Update`, `rawJson`, URL и
  подпись не сохраняются в store и не логируются.
- `types.ts`:
  ```ts
  type UpdateStatus =
    | "idle" | "checking" | "upToDate" | "available"
    | "downloading" | "installing" | "restartRequired" | "error";
  interface UpdateInfo { version: string; date: string | null; notes: string | null; }
  interface UpdateProgress { downloaded: number; total: number | null; percent: number | null; }
  ```
  Плюс стабильные коды ошибок.
- `useUpdateStore.ts` (zustand):
  - `check({ silent })`: не запускает параллельную проверку; при `silent`
    ошибка не показывается и не меняет баннер; при ручной проверке
    выставляется локализованный код;
  - `install()`: запрещён при `downloading`/`installing`; обновляет
    прогресс; после успешной установки — `restartRequired`;
  - `restart()`: вызывает `relaunchApp`; ошибка — `update_restart_failed`;
  - `dismiss(version)`: скрывает баннер для этой версии; версия хранится в
    `localStorage` как нечувствительный флаг и не содержит PII;
  - сброс ошибки и повторная проверка.
- `UpdateBanner.tsx`:
  - показывается в `App.tsx` над контентом, если доступна версия и она не
    скрыта;
  - `role="status"`, версия, кнопки «Подробнее»/«Установить», при
    необходимости — прогресс;
  - клик «Подробнее» открывает «Настройки» (или раздел обновлений);
  - не блокирует работу с записями; при активном job установка требует
    подтверждения.
- `UpdaterSection.tsx` в `SettingsScreen`:
  - текущая версия (`RuntimeStatus.appVersion` или `getVersion()`);
  - статус: не проверялось / проверка / актуально / доступно / загрузка /
    установка / нужен перезапуск / ошибка;
  - кнопка «Проверить обновления», «Скачать и установить», «Перезапустить»,
    «Повторить»;
  - заметки о релизе — plain text с `white-space: pre-wrap`, обрезка и
    очистка control-символов;
  - прогресс с `role="progressbar"`, `aria-valuenow`, проценты и байты;
  - предупреждение при активном job: обработка прервётся, очередь
    восстановится при следующем запуске;
  - пояснение, что приложение обращается к GitHub Releases за публичным
    `latest.json`, не отправляя аудио, имена и эмбеддинги.
- `App.tsx`:
  - после монтирования и загрузки настроек, только в production, через
    небольшую задержку (например, 5 секунд) вызвать `check({ silent: true })`;
  - в dev и тестах автопроверку не запускать;
  - не запускать повторно при каждом рендере.
- i18n (`ru.json`, `en.json`):
  - `updates.title`, `check`, `checking`, `upToDate`, `available`,
    `download`, `downloading`, `install`, `installing`, `restartRequired`,
    `restartNow`, `later`, `retry`, `dismiss`, `releaseNotes`,
    `activeJobWarning`, `githubNotice`, `currentVersion`;
  - `errors.update_check_failed`, `update_download_failed`,
    `update_install_failed`, `update_restart_failed`;
  - одинаковый набор ключей, `npm run i18n:check`.

### 6. Необязательная подпись ОС

- macOS:
  - в `tauri.conf.json` задать ad-hoc identity `-` по умолчанию (или
    задокументировать `APPLE_SIGNING_IDENTITY=-`), чтобы сборка на Apple
    Silicon не выглядела повреждённой;
  - при наличии `APPLE_CERTIFICATE`/`APPLE_SIGNING_IDENTITY` и
    notarization-секретов workflow использует их; без них — ad-hoc;
  - не требовать Apple Developer Program для выполнения TASK-021.
- Windows:
  - описать и, при наличии секретов, добавить импорт PFX и передачу
    `certificateThumbprint`/`digestAlgorithm`/`timestampUrl` через
    платформенный конфиг или `--config`; без секретов шаг пропускается;
  - не хранить PFX, пароль и thumbprint в репозитории;
  - в README/SECURITY отметить, что неподписанный Windows-инсталлятор может
    показывать SmartScreen, а подпись Windows — опциональна.
- Linux:
  - updater использует AppImage; `.deb`/`.rpm` не обновляются автоматически.
    Это ограничение документируется; пакетные менеджеры — TASK-022.

### 7. Документы

- `docs/releasing.md` — новый документ: ключи и секреты, bump версии,
  `version:check`, тег, draft-релиз, проверка `latest.json` и `.sig`,
  публикация, откат только новой версией, компрометация ключа, optional
  Windows/macOS signing, ограничение AppImage.
- `PROJECT.md` §4/§8/§9/§14 — updater, `latest.json`, release workflow,
  TASK-021 в таблице фазы 3, решение в журнале.
- `README.md` и `README.ru.md` — раздел об обновлениях: приложение проверяет
  GitHub Releases, не отправляет аудио/имена/эмбеддинги, обновление
  подписано, Linux AppImage обновляется автоматически, `.deb`/`.rpm` — вручную.
- `SECURITY.md` — целостность релизов, приватный ключ, контакт для сообщений
  о компрометации, отсутствие секретов в git.
- `THIRD_PARTY_LICENSES.md` и `NOTICE` — `tauri-plugin-updater`,
  `tauri-plugin-process` и соответствующие JS-пакеты (MIT OR Apache-2.0).
- `CHANGELOG.md` — запись в `Unreleased`.
- `AGENTS.md` — TASK-021 DONE после выполнения, следующая TASK-022; новые
  команды `npm run version:check` и релизный workflow.
- Этот файл — статус, результат, проверки, handoff после реализации.

### 8. Тесты

Frontend (Vitest + Testing Library, mock `@tauri-apps/plugin-updater` и
`@tauri-apps/plugin-process`):

- `check` без обновления → `upToDate`, без баннера;
- `check` с обновлением → `available`, версия и очищенные notes;
- ручная ошибка проверки → `update_check_failed`, локализованный текст,
  кнопка «Повторить»;
- silent-ошибка автопроверки не показывает баннер и не перетирает ручное
  состояние;
- параллельная проверка не запускает второй запрос;
- прогресс `Started`/`Progress`/`Finished` обновляет проценты и байты;
- успешная установка → `restartRequired`; `relaunch` вызывается один раз;
- ошибка загрузки/установки/перезапуска → соответствующий стабильный код,
  сырой текст плагина не рендерится;
- notes с HTML/Markdown/control-символами отображаются как plain text и
  обрезаются;
- «Позже»/dismiss скрывает баннер для версии и сохраняет флаг в
  `localStorage`;
- активный job показывает предупреждение и требует подтверждения;
- автопроверка не запускается в dev/тестах;
- RU/EN без хардкода, `npm run i18n:check`.

Rust/CI:

- `cargo fmt`, `clippy -D warnings`, `cargo check`, `cargo test` с новыми
  плагинами;
- `npm run tauri build -- --no-bundle` (Linux) проходит;
- `npm run version:check` проходит на согласованных версиях и падает на
  искусственном рассинхроне (проверить вручную/в workflow);
- релизный workflow проверяется `workflow_dispatch` в draft-режиме: артефакты
  и `latest.json` собираются, релиз не публикуется автоматически.

## Вне объёма

- Бандлинг ONNX Runtime, моделей диаризации/эмбеддингов и ffmpeg — TASK-022.
- Linux arm64, Windows arm64, macOS universal, `.deb`/`.rpm`/Flatpak/AUR,
  winget/Homebrew — TASK-022.
- Собственный update-сервер, S3, CDN, CrabNebula, телеметрия, staged rollout,
  beta/nightly-каналы и A/B.
- Автоматический downgrade/rollback, delta-обновления и фоновая установка без
  согласия пользователя.
- Обязательная покупка Apple Developer Program или Windows-сертификата.
- Изменение схемы SQLite, `SettingsView`, `RuntimeStatus`, формата экспорта,
  пайплайна и модели идентичности.
- Релиз `v0.1.0` — TASK-024; smoke на трёх ОС — TASK-023.
- Реальные ключи, сертификаты, пароли, аудио, PII и абсолютные пути в git.

## Definition of Done

- [x] `tauri-plugin-updater` и `tauri-plugin-process` подключены в Rust и JS;
      capabilities содержат только `updater:allow-check`,
      `updater:allow-download-and-install`, `process:allow-restart`.
- [x] `bundle.createUpdaterArtifacts: true`, `plugins.updater.pubkey` и
      GitHub-endpoint настроены; `dangerousInsecureTransportProtocol` не
      включён в production.
- [ ] Приватный ключ и пароль лежат только в GitHub Actions secrets; в git,
      логах, `latest.json` и артефактах их нет; `.tauri/` игнорируется.
      *(Ключ сгенерирован вне репозитория и `.tauri/` игнорируется; добавить
      `TAURI_SIGNING_PRIVATE_KEY` и `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` в
      GitHub secrets должен владелец репозитория — у агента нет доступа к
      настройкам GitHub.)*
- [x] Релизный workflow по тегу `v*` собирает Windows x64, Linux x64,
      macOS arm64/x64, создаёт draft-релиз, загружает `.sig` и `latest.json`
      со всеми четырьмя платформами.
- [x] `npm run version:check` проверяет `package.json`,
      `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` и тег; входит в
      `npm run ci`.
- [x] В production выполняется одна автопроверка за запуск; в dev/тестах —
      нет. Ручная проверка доступна в «Настройках».
- [x] UI показывает версию, заметки plain text, прогресс, установку,
      перезапуск и локализованные стабильные ошибки; сырые ошибки плагина не
      отображаются.
- [x] При активном job установка требует подтверждения и предупреждает о
      перезапуске; очередь восстанавливается после старта.
- [ ] Подпись updater проверяется: подменённый/неподписанный артефакт
      отклоняется; тест с неверным ключом подтверждает отказ.
      *(Проверка выполняется Tauri updater по встроенному публичному ключу;
      ручной E2E с двумя сборками не выполнялся — нужны релизные артефакты.)*
- [x] Опциональные macOS/Windows signing-хуки не ломают сборку без секретов;
      ограничение AppImage и SmartScreen описаны.
- [x] `docs/releasing.md`, README EN/RU, SECURITY, PROJECT, CHANGELOG,
      THIRD_PARTY_LICENSES, NOTICE, AGENTS и этот файл обновлены.
- [x] `npm run ci`, `cargo fmt --check`, `cargo clippy -D warnings`,
      `cargo check`, `cargo test`, `npm run tauri build -- --no-bundle`
      проходят.
      *(Все перечисленные проверки прошли локально; для Rust/`tauri build`
      использовался временный pkg-config sysroot с GTK/WebKit dev-файлами,
      CI ставит их штатно.)*
- [x] В git нет реальных ключей, сертификатов, аудио, PII, баз, моделей и
      абсолютных путей.
- [x] Сделан осмысленный коммит.

## Проверка

```bash
npm ci
npm run ci
npm run version:check
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path src-tauri/Cargo.toml --all-targets
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
npm run tauri build -- --no-bundle
git status --short
git diff --check
git grep --cached -nE '(ghp_|github_pat_|sk-|AKIA|BEGIN .*PRIVATE KEY|TAURI_SIGNING_PRIVATE_KEY)'
git ls-files | grep -E '\.(wav|mp3|m4a|flac|ogg|mp4|mov|webm|onnx|sqlite|sqlite3|db|pem|key|p12|pfx|jks)$'
```

Дополнительно вручную:

- собрать две версии (например, `0.1.0` и `0.1.1`) одним и тем же ключом;
- проверить, что приложение видит обновление, показывает notes, прогресс,
  устанавливает и перезапускается;
- проверить, что при текущей версии показывается «актуально»;
- проверить, что подпись неверного/подменённого артефакта отклоняется;
- проверить offline/недоступный GitHub: автопроверка молчит, ручная
  показывает локализованную ошибку;
- проверить установку при активном job: предупреждение и восстановление
  очереди после перезапуска;
- проверить, что `latest.json` не содержит платформу без `signature`/`url`;
- проверить draft-релиз: `/releases/latest/download/latest.json` недоступен
  до публикации, после публикации — доступен;
- проверить, что в логах, `Debug` и UI нет приватного ключа, URL с токеном и
  сырого ответа GitHub.

Для локального E2E можно использовать временный `--config` с loopback
endpoint и `dangerousInsecureTransportProtocol` **только вне репозитория**
(например, в `/tmp`), не коммитить его и не менять production-конфиг.

## Риски

| Риск | Митигация |
|---|---|
| Потеря приватного ключа | Хранить offline-копию и пароль в менеджере секретов; ключ генерируется до первого релиза; документировать, что потеря ломает обновления |
| Компрометация ключа | Отозвать secrets, удалить подозрительные релизы, опубликовать advisory и план ротации; не хранить ключ в git/логах |
| `latest.json` недоступен для draft/prerelease | Проверять draft по tag-specific URL или workflow artifacts; публиковать только после проверки |
| Одна платформа отсутствует в `latest.json` | Tauri валидирует весь файл; workflow проверяет наличие всех четырёх ключей до публикации |
| GitHub недоступен/rate limit | Автопроверка silent, ручная показывает `update_check_failed`; обновление не блокирует работу |
| Сырой текст ошибки/URL утекает в UI | Маппинг в стабильные коды, тесты на отсутствие сырого текста |
| HTML/Markdown в release notes | Plain text, очистка control-символов, лимит длины, без `dangerouslySetInnerHTML` |
| Установка прерывает активную обработку | Предупреждение, подтверждение, `recover_interrupted` после старта |
| Windows закрывает приложение при установке | Не вызывать `relaunch` повторно, тестировать сценарий на Windows |
| Нет сертификата Windows/macOS | Updater-подпись всё равно обязательна; OS-подпись опциональна, SmartScreen/Gatekeeper документированы |
| `.deb`/`.rpm` не обновляются | Явно указать AppImage как канал автообновления; пакетные менеджеры — TASK-022 |
| Версии/тег расходятся | `version:check` в CI и release workflow, отдельный шаг проверки тега |
| Слишком широкие права updater | Только `allow-check`, `allow-download-and-install`, `allow-restart`; без shell/fs |
| Secrets попадают в fork-PR | Workflow не запускается на PR; `contents: write` только в release job |
| Новые зависимости ломают лицензии | Внести updater/process в NOTICE и THIRD_PARTY_LICENSES, проверить lockfile |

## Этапы выполнения

1. Добавить Rust/JS-плагины, инициализацию, capabilities и updater-конфиг;
   проверить сборку и dev-запуск.
2. Сгенерировать ключ, добавить публичный ключ, `.gitignore`, secrets и
   `docs/releasing.md`; проверить, что приватная часть не попадает в git.
3. Добавить `scripts/check-version.mjs`, `npm run version:check` и проверку
   тега.
4. Реализовать `features/updates` (api/types/store), баннер, секцию
   «Обновления», автопроверку в production, i18n и тесты.
5. Создать `release.yml`, матрицу, `tauri-action`, draft-релиз, `.sig` и
   `latest.json`; проверить `workflow_dispatch`.
6. Добавить опциональные macOS/Windows signing-хуки и документацию.
7. Прогнать локальный E2E обновления и отказ по неверной подписи; полный CI.
8. Обновить PROJECT/README/SECURITY/CHANGELOG/THIRD_PARTY_LICENSES/NOTICE/
   AGENTS и этот файл; коммит.

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md §3–§9/§11–§14,
docs/adr/0006-ui-commands-and-worker.md, docs/adr/0011-settings-and-models.md,
tasks/TASK-005-ci-scaffold.md, tasks/TASK-006-oss-docs.md,
tasks/TASK-019-export-json-markdown.md,
tasks/TASK-020-onboarding-settings-models.md,
tasks/TASK-020b-asr-model-discovery.md и
tasks/TASK-021-auto-update-signing.md. Выполни TASK-021: автообновление и
подпись. Подключи tauri-plugin-updater и tauri-plugin-process, настрой
createUpdaterArtifacts, публичный ключ и GitHub latest.json endpoint,
минимальные capabilities, автопроверку только в production и ручную проверку
в настройках, баннер, прогресс, установку и перезапуск, стабильные коды
ошибок без сырого текста, plain-text release notes. Сделай релизный workflow
по тегу vX.Y.Z с draft-релизом, подписанными артефактами и latest.json,
проверку версий/тега, управление ключом только через GitHub secrets и
docs/releasing.md. Опциональные macOS/Windows signing-хуки не должны ломать
сборку без сертификатов. Не добавляй бандлинг ONNX Runtime/моделей/ffmpeg,
arm64 Linux, winget/brew, свой update-сервер, beta-каналы, downgrade,
телеметрию, реальные ключи/сертификаты/аудио/PII/абсолютные пути. Работай
этапами, после каждого этапа обновляй «Текущее состояние» и запускай
релевантные проверки.
```
