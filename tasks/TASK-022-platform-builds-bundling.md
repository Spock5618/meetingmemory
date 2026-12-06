# TASK-022 — IMPL: сборки трёх платформ, arm64 Linux, бандлинг runtime и winget/brew

Status: DONE (implementation; five-platform release smoke — TASK-023)
Type: IMPL (финальные установочные артефакты Windows/macOS/Linux, arm64 Linux,
бандлинг ONNX Runtime/моделей/ffmpeg, загрузка альтернативных моделей,
winget/Homebrew; без изменения схемы БД, пайплайна и формата экспорта)
Оценка: 8–12 дней
Зависимости: TASK-021 (release workflow, подпись, `latest.json`,
`docs/releasing.md`), TASK-020b (каталог моделей, настройки, `/models`,
стабильные коды ошибок), TASK-020 (экран настроек, `ModelResolution`,
миграция `active_model`), TASK-010 (ONNX Runtime, `ORT_DYLIB_PATH`),
TASK-008 (ffmpeg/ffprobe, импорт), TASK-005 (CI), TASK-006 (OSS-документы,
`THIRD_PARTY_LICENSES.md`, `NOTICE`). TASK-023 (smoke на трёх ОС) и TASK-024
(`v0.1.0`) идут после этой задачи.
Приоритет: следующий после TASK-021; последняя техническая задача перед
smoke и публичным релизом.

## Цель

Сделать установку «поставил и пользуешься» на всех заявленных платформах:
Windows x64, macOS arm64/x64, Linux x64/arm64. Пользователь не должен
вручную искать ONNX Runtime, модели диаризации или ffmpeg — базовый набор
идёт в установочном пакете и работает офлайн с первого запуска.

Задача должна дать:

- воспроизводимый пайплайн runtime-ресурсов: URL, версия, размер и SHA-256
  зафиксированы в манифесте, бинарники и модели не лежат в git;
- базовые модели диаризации (pyannote segmentation-3.0 + WeSpeaker
  ResNet34-LM, ~32.5 МБ) и ONNX Runtime в составе релиза;
- LGPL-сборку ffmpeg/ffprobe в составе релиза, с корректной лицензией,
  исходниками и возможностью relink;
- загрузку альтернативных моделей (CAM++/ERes2NetV2) только по явному
  действию пользователя, с показом лицензии, проверкой SHA-256 и понятным
  прогрессом;
- сборки Windows x64, Linux x64, Linux arm64, macOS arm64 и macOS x64;
- обновление `latest.json` для `linux-aarch64`, чтобы автообновление работало
  и на arm64 Linux (AppImage);
- манифесты winget и Homebrew cask, сгенерированные из реальных артефактов,
  а не написанные вручную;
- отсутствие регрессий: схема SQLite, пайплайн, идентичность спикеров,
  формат экспорта и существующие Tauri-команды не меняются.

## Исходное состояние (до реализации)

- `src-tauri/tauri.conf.json` содержит `bundle.active: true`,
  `bundle.targets: "all"`, иконки, `bundle.createUpdaterArtifacts: true` и
  `plugins.updater`, но не содержит `bundle.resources`,
  `bundle.externalBin` и `bundle.macOS.frameworks`.
- `src-tauri/src/settings/models.rs` — фиксированный каталог из четырёх
  моделей. Путь ищется в порядке env → app data `models/` → ресурсы
  приложения; проверяется только то, что это регулярный непустой файл.
  SHA-256, лицензионные ссылки, признак «входит в поставку» и загрузка
  отсутствуют. Имена файлов: `pyannote-segmentation-3.0.onnx`,
  `wespeaker-resnet34-lm.onnx`, `campplus-en-voxceleb.onnx`,
  `eres2netv2-zh-cn.onnx`.
- `src-tauri/src/diarize/onnx.rs` создаёт `ort::Environment` с
  `with_telemetry(false)`, но `ORT_DYLIB_PATH` только читается для очистки
  сообщения об ошибке. Приложение не задаёт путь к бандленному
  `libonnxruntime`; `ort` собран с `load-dynamic`.
- `src-tauri/src/audio/mod.rs`: `AudioTools::default()` использует имена
  `ffmpeg` и `ffprobe` из `PATH`. Переопределения через env, поиска рядом с
  исполняемым файлом и бандленной сборки нет. При отсутствии инструмента
  возвращается `ToolMissing`.
- `.github/workflows/release.yml` собирает Windows x64, Linux x64, macOS
  arm64 и macOS x64, создаёт draft-релиз, `.sig` и `latest.json` для
  четырёх платформ. Linux arm64 в матрице нет.
- `.github/workflows/ci.yml`: `platform-check` проверяет Windows и macOS
  Intel; отдельной проверки Linux arm64 и macOS arm64 нет. `tauri-build`
  собирает Linux x64 без бандла.
- `.gitignore` уже игнорирует `*.onnx`, `spike/models/`, медиа, БД, ключи и
  сертификаты, но не содержит каталогов для staging runtime-ресурсов.
- `THIRD_PARTY_LICENSES.md` прямо пишет, что ONNX Runtime, модели и ffmpeg
  **не** распространяются репозиторием; модели описаны как «not bundled
  yet». `NOTICE` содержит только общие сведения.
- `docs/releasing.md` описывает релиз четырёх платформ и обновление только
  через AppImage на Linux. Разделов о runtime-ресурсах, arm64, winget и
  Homebrew нет.
- `PROJECT.md` §12 фиксирует решение: базовые модели бандлятся, альтернативные
  скачиваются по запросу с SHA-256 и показом лицензии. Реализация отложена
  до TASK-022.
- Каталога `packaging/` нет. Манифестов winget/Homebrew и скриптов их
  генерации нет.
- В git нет реальных ONNX-моделей, dylib/dll/so, ffmpeg, аудио, PII, баз и
  абсолютных путей. `spike/models/` остаётся локальным и игнорируется.

Перед началом прочитать:

- `AGENTS.md` — правила, команды, безопасность, запрет на реальные данные;
- `PROJECT.md` §3–§9, §11–§14 — платформы, приватность, CI/CD,
  распространение, roadmap, риски и журнал решений;
- `docs/adr/0001-speaker-stack.md`, `docs/adr/0002-identity-in-rust.md`,
  `docs/adr/0006-ui-commands-and-worker.md`,
  `docs/adr/0011-settings-and-models.md` — модели, ORT, команды, границы UI
  и Rust, каталог моделей;
- `tasks/TASK-005-ci-scaffold.md`, `tasks/TASK-006-oss-docs.md`,
  `tasks/TASK-008-audio-import-ffmpeg.md`, `tasks/TASK-010-diarization.md`,
  `tasks/TASK-020-onboarding-settings-models.md`,
  `tasks/TASK-020b-asr-model-discovery.md`,
  `tasks/TASK-021-auto-update-signing.md`;
- `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`,
  `src-tauri/src/lib.rs`, `src-tauri/src/settings/models.rs`,
  `src-tauri/src/diarize/onnx.rs`, `src-tauri/src/audio/mod.rs`,
  `src-tauri/src/runtime.rs`, `src-tauri/src/commands/`,
  `src/features/settings/ModelsSection.tsx`,
  `src/features/settings/types.ts`, `src/features/settings/api.ts`,
  `.github/workflows/ci.yml`, `.github/workflows/release.yml`,
  `docs/releasing.md`, `THIRD_PARTY_LICENSES.md`, `NOTICE`, `.gitignore`.

## Зафиксированные решения

1. **Runtime-ресурсы не хранятся в git.** Все бинарники, архивы и модели
   скачиваются из закреплённых upstream-URL в CI или локально скриптом.
   Источник истины — `packaging/runtime-assets.json`: версия, URL, размер,
   SHA-256, лицензия и лицензионная ссылка. Staging-каталоги
   (`.cache/runtime-assets/`, `src-tauri/resources/models/`,
   `src-tauri/resources/ort/`, `src-tauri/binaries/`) игнорируются git.
   Хэши не «примерные»: значение фиксируется после проверки артефакта и
   сверки с upstream; при расхождении сборка падает.
2. **Базовые модели бандлятся, альтернативные скачиваются по запросу.**
   В поставку входят pyannote segmentation-3.0 (MIT, ~6 МБ) и WeSpeaker
   ResNet34-LM (CC-BY-4.0, ~26.5 МБ). CAM++ (Apache-2.0) и ERes2NetV2
   (Apache-2.0) доступны для загрузки в «Настройках»: только по нажатию,
   с показом лицензии и подтверждением, с проверкой SHA-256. Автоматической
   загрузки моделей при старте нет. Это сохраняет офлайн-первый запуск и не
   превращает приложение в «звонящий домой» клиент.
3. **ONNX Runtime остаётся динамическим и официальным.** Используется
   `ort` с `load-dynamic`, версия совместима с текущим `api-22` и
   фиксируется в манифесте. На Windows/Linux `libonnxruntime` кладётся в
   ресурсы приложения; на macOS — в `Contents/Frameworks` через
   `bundle.macOS.frameworks`, чтобы Tauri подписал вложенный dylib вместе с
   приложением. Статическая линковка ORT не добавляется.
4. **ffmpeg/ffprobe — статическая LGPL-сборка из закреплённых исходников.**
   Сборка без `--enable-gpl` и `--enable-nonfree`, без сети и документации;
   оставлены декодеры/демуксеры для поддерживаемых форматов, отключены
   лишние энкодеры и мультиплексоры, кроме `pcm_s16le`/`wav` для
   нормализации. Бинарники распространяются как `externalBin`, чтобы Tauri
   копировал их рядом и подписывал на macOS; на Windows при наличии
   сертификата они подписываются отдельно. Для соблюдения LGPL публикуются
   исходники, configure-строка, скрипт сборки и объектные файлы/статические
   библиотеки, достаточные для relink; ссылки и порядок описаны в
   `THIRD_PARTY_LICENSES.md`.
5. **Релизная конфигурация отделена от dev.** `src-tauri/tauri.conf.json`
   остаётся рабочим без скачанных ресурсов: `tauri dev`, `npm run ci` и
   `tauri build --no-bundle` не требуют моделей, dylib и ffmpeg.
   `src-tauri/tauri.release.conf.json` добавляет `resources`, `externalBin`
   и `macOS.frameworks`; он подключается только в релизной сборке через
   `--config`. Локальный релизный билд без ресурсов должен падать с
   понятной ошибкой, а не собирать неполный установщик.
6. **Бандленные ресурсы только для чтения, загрузки — только в app data.**
   Порядок поиска моделей сохраняется: env → app data `models/` → ресурсы.
   Скачанные модели пишутся в app data `models/<file_name>`, не
   перезаписывают существующий валидный файл, не следуют symlink'ам и не
   создают каталогов вне разрешённого пути.
7. **Загрузка модели — Rust-команда, а не WebView.** Frontend передаёт
   только id модели. Rust проверяет id по каталогу, качает по закреплённому
   HTTPS-URL, ограничивает редиректы, время и размер, считает SHA-256 по
   мере записи, пишет `.part` и переименовывает атомарно. Прогресс идёт
   через Tauri `Channel`, отмена — отдельной командой. URL, абсолютные пути
   и сырые ошибки не покидают Rust.
8. **Лицензия модели показывается до загрузки.** Для альтернативной модели
   UI показывает название лицензии, ссылку и требуемую атрибуцию; без
   подтверждения загрузка не начинается. Для бандленных моделей лицензии
   видны в «Настройках» и в `THIRD_PARTY_LICENSES.md`/`NOTICE`.
9. **Матрица релиза — пять артефактов.** Windows x64, Linux x64, Linux
   arm64 (`ubuntu-24.04-arm`), macOS arm64 (`macos-latest`), macOS x64
   (`macos-15-intel`). Windows arm64, macOS universal и Linux 32-bit в v0.1
   не входят. `latest.json` должен содержать `linux-aarch64` наряду с
   `linux-x86_64`, `windows-x86_64`, `darwin-aarch64` и `darwin-x86_64`.
10. **Linux: AppImage — канал автообновления, `.deb`/`.rpm` — пакетный
    менеджер.** Это правило распространяется и на arm64. Flatpak, Snap и AUR
    не добавляются. Для `.deb`/`.rpm` документируется, что обновление идёт
    через систему, а не updater.
11. **Windows: NSIS x64 — основной установщик.** Он используется updater'ом
    и winget (`installerType: nullsoft`). MSI может оставаться вторичным
    артефактом, но winget и `latest.json` ориентируются на NSIS. Область
    установки (per-user/per-machine) фиксируется одинаково в NSIS, winget и
    документации; по умолчанию выбирается per-user без требования прав
    администратора.
12. **winget-манифесты генерируются из фактических артефактов.** Шаблоны
    лежат в `packaging/winget/`; скрипт подставляет версию, URL и SHA-256
    из отчёта релизной сборки. Первая публикация в
    `microsoft/winget-pkgs` — ручной PR. Автоматическое обновление через
    `wingetcreate` допускается только при наличии `WINGET_TOKEN`; токен не
    попадает в git, логи и артефакты. Без токена workflow публикует готовые
    манифесты артефактом и оставляет ручной шаг.
13. **Homebrew — собственный tap, не homebrew/cask в v0.1.**
    Cask-шаблон лежит в `packaging/homebrew/`; публикация — в
    `Spock5618/homebrew-tap`. Один cask содержит arm64- и x64-варианты
    `dmg` с отдельными SHA-256. При наличии `HOMEBREW_TAP_TOKEN` workflow
    может обновить tap; без токена cask выкладывается артефактом и
    публикуется вручную. Заявка в homebrew/cask не входит в v0.1.
14. **Никаких новых облачных сервисов и телеметрии.** Обновления — GitHub
    Releases; загрузка моделей — явный запрос к закреплённому upstream;
    анализ, аудио и эмбеддинги никуда не отправляются. Проверка модели не
    содержит PII; в запросе нет ключей, имён и идентификаторов встреч.
15. **Схема БД и контракты не ломаются.** Миграции не добавляются. В
    `ModelsView` появляются только аддитивные безопасные поля (например,
    `bundled`, `downloadable`, `licenseUrl`, `sha256` не отдаётся), плюс
    новые команды загрузки/отмены и событие прогресса. `active_model`
    по-прежнему меняется только через существующую явную миграцию.
16. **Решения по упаковке фиксируются в ADR.** Добавляется
    `docs/adr/0012-packaging-runtime-assets.md`: почему динамический ORT,
    почему статический LGPL ffmpeg, почему базовые модели бандлятся, как
    устроены checksums, подпись вложенных файлов и winget/brew.

## Объём работ

### 1. Манифест runtime-ресурсов и скрипты

Создать `packaging/runtime-assets.json` со схемой:

```json
{
  "schema": 1,
  "onnxruntime": {
    "version": "<pinned>",
    "targets": {
      "x86_64-pc-windows-msvc": {
        "url": "https://...",
        "sha256": "<64 hex>",
        "size": 0,
        "archive": "zip",
        "member": "onnxruntime.dll",
        "license": "MIT",
        "licenseUrl": "https://github.com/microsoft/onnxruntime"
      }
    }
  },
  "ffmpeg": {
    "version": "<pinned>",
    "sourceUrl": "https://...",
    "sourceSha256": "<64 hex>",
    "license": "LGPL-2.1-or-later",
    "sourceOfferUrl": "https://..."
  },
  "models": [
    {
      "id": "pyannote-segmentation-3.0",
      "fileName": "pyannote-segmentation-3.0.onnx",
      "bundled": true,
      "url": "https://...",
      "sha256": "<64 hex>",
      "size": 0,
      "license": "MIT",
      "licenseUrl": "https://..."
    }
  ]
}
```

Требования к манифесту:

- все URL — `https`, без credentials, query-токенов и фрагментов;
- SHA-256 — ровно 64 hex-символа, размер — положительное число;
- у каждой записи есть лицензия и лицензионная ссылка;
- пути назначения — относительные, без `..`, абсолютных путей и
  symlink'ов;
- записи не дублируются по id/назначению;
- в git попадает только манифест и скрипты, не бинарники.

Скрипты:

- `scripts/fetch-runtime-assets.mjs`:
  - аргументы `--target <triple>`, `--only models|ort|ffmpeg`,
    `--check`, `--clean`;
  - скачивает с таймаутом, ограниченным числом редиректов и повторными
    попытками; не печатает секреты (их и нет) и не следует на не-HTTPS;
  - проверяет размер до распаковки и SHA-256 после;
  - безопасно распаковывает zip/tar: запрещает абсолютные пути, `..`,
    symlink/hardlink и выход за staging-каталог;
  - раскладывает результат в `src-tauri/resources/models/`,
    `src-tauri/resources/ort/` и `src-tauri/binaries/` с именами,
    которые ожидает код;
  - при несовпадении хэша удаляет временные файлы и завершается с
    понятной ошибкой; не оставляет частично распакованный набор.
- `scripts/verify-runtime-assets.mjs`:
  - валидирует схему, уникальность, хэши, размеры, лицензии и URL;
  - проверяет, что файлы на диске (если есть) совпадают с манифестом;
  - используется в CI и в `npm run assets:verify`.
- `package.json`: `assets:fetch`, `assets:verify`, `assets:clean`.
- `.gitignore`: staging-каталоги и скачанные архивы; убедиться, что
  `git ls-files` не содержит `onnx`, `dll`, `dylib`, `so`, `exe`,
  `AppImage`, `dmg`, `deb`, `rpm`, `zip`, `tar.*`.
- CI: кэш по хэшу манифеста; при промахе — скачивание; при несовпадении
  хэша job падает, а не собирает релиз с другим бинарником.

### 2. ONNX Runtime

- Зафиксировать версию ORT, совместимую с `ort = 2.0.0-rc.15` и
  `api-22`; не обновлять `ort` в этой задаче без необходимости.
- Разложить dylib по платформам:
  - Windows x64: `resources/ort/onnxruntime.dll`;
  - Linux x64/arm64: `resources/ort/libonnxruntime.so`;
  - macOS arm64/x64: `Contents/Frameworks/libonnxruntime.dylib` через
    `bundle.macOS.frameworks`.
- В `src-tauri/src/lib.rs`/`runtime.rs` добавить настройку пути **до**
  создания `ort::Environment` и до старта worker:
  - если `ORT_DYLIB_PATH` уже задан, не переопределять (dev/override);
  - иначе найти бандленный файл по `resource_dir`/`Contents/Frameworks`;
  - проверить, что это регулярный непустой файл, а не symlink/каталог;
  - задать `ORT_DYLIB_PATH` через `unsafe { std::env::set_var(...) }`
    (Rust 2024) в одном потоке до запуска worker, с комментарием о
    безопасности;
  - если файла нет, не падать: приложение открывается, модели показывают
    статус, ошибка инициализации ORT остаётся понятной и без абсолютного
    пути.
- Не логировать путь к dylib и не отдавать его во frontend. Сообщения
  `DiarizeError` продолжают очищаться существующим `sanitize_message`.
- macOS: убедиться, что вложенный dylib подписан тем же identity и
  проходит `codesign --verify --deep --strict`; при ad-hoc подписи
  задокументировать ограничения Gatekeeper. Если Tauri не подписывает
  `frameworks` автоматически, добавить шаг подписи до сборки бандла.
- Лицензия MIT и версия ORT — в `THIRD_PARTY_LICENSES.md` и `NOTICE`.

### 3. ffmpeg/ffprobe (LGPL)

- `scripts/build-ffmpeg.mjs` (или `.sh`/`.ps1` + общий Node-оркестратор):
  - скачивает закреплённый tarball исходников, проверяет SHA-256;
  - конфигурирует без GPL/nonfree: `--disable-gpl --disable-nonfree
    --disable-doc --disable-debug --disable-network --disable-autodetect
    --enable-static --disable-shared`, оставляет декодеры/демуксеры
    поддерживаемых форматов и отключает лишние энкодеры/мультиплексоры,
    кроме `pcm_s16le`/`wav`; набор проверяется тестами импорта;
  - собирает `ffmpeg` и `ffprobe` под target;
  - кладёт бинарники в `src-tauri/binaries/ffmpeg-<target>` и
    `src-tauri/binaries/ffprobe-<target>` (суффикс target triple обязателен
    для `externalBin`);
  - кэшируется по хэшу исходников, configure-строке и target.
- `src-tauri/tauri.release.conf.json`:
  ```json
  {
    "bundle": {
      "externalBin": ["binaries/ffmpeg", "binaries/ffprobe"]
    }
  }
  ```
  Tauri копирует их рядом с исполняемым файлом и подписывает на macOS;
  на Windows подпись выполняется при наличии Authenticode-сертификата.
- `AudioTools`/`AudioImporter`:
  - добавить переопределение `MEETINGMEMORY_FFMPEG`/`MEETINGMEMORY_FFPROBE`
    (и включить их в `EnvSettings::from_process`);
  - иначе искать `ffmpeg`/`ffprobe` рядом с текущим исполняемым файлом
    (`current_exe().parent()`), затем в `PATH` — это сохраняет dev-сценарий
    и работу из исходников;
  - проверять регулярность файла и исполняемость; ошибка `ToolMissing`
    дополняется понятной подсказкой, но без абсолютных путей в UI.
- Лицензия:
  - `THIRD_PARTY_LICENSES.md`: версия, configure-строка, LGPL-2.1-or-later,
    ссылка на исходники, порядок получения объектных файлов для relink;
  - `NOTICE`: уведомление о ffmpeg и отсутствии GPL-компонентов;
  - в релизных артефактах — `ffmpeg-build-info.json` с версией и
    configure-строкой (без локальных путей).
- Проверить импорт mp3/m4a/wav/mp4/mov/webm собранной сборкой на каждой
  платформе; отсутствие сетевых протоколов не должно ломать локальные
  файлы.

### 4. Модели: базовый бандл и загрузка альтернативных

- Расширить `ModelDefinition`/`ModelsView` аддитивными полями:
  `bundled`, `downloadable`, `license_url`; во frontend не отдавать
  SHA-256, URL загрузки и абсолютные пути.
- Бандленные модели:
  - `resources/models/pyannote-segmentation-3.0.onnx`;
  - `resources/models/wespeaker-resnet34-lm.onnx`;
  - имена совпадают с `file_name` в каталоге, поэтому существующий
    `resolve()` находит их через `resource_dir` без изменений логики.
- Загрузка:
  - новый Rust-модуль `settings/models_download.rs` (или аналог) с
    реестром активных загрузок;
  - команда `download_model(id, on_event: Channel<ModelDownloadEvent>)`:
    - разрешены только id из каталога с `downloadable: true`;
    - уже установленная/бандленная модель — `model_already_installed`;
    - HTTPS, ограниченные редиректы, таймауты, максимальный размер;
    - потоковая запись в `models/<file_name>.part`, инкрементальный
      SHA-256, проверка размера;
    - при несовпадении — удалить `.part`, вернуть
      `model_checksum_mismatch`;
    - при успехе — `fsync` (где доступно) и атомарное переименование;
    - не перезаписывать существующий валидный файл, не следовать symlink;
    - одна загрузка на id, повторная — `model_download_in_progress`;
  - команда `cancel_model_download(id)`:
    - выставляет флаг, потоковая запись прекращается, `.part` удаляется,
      возвращается `model_download_cancelled`;
  - стабильные коды: `model_download_failed`,
    `model_checksum_mismatch`, `model_download_cancelled`,
    `model_download_in_progress`, `model_already_installed`,
    `model_not_downloadable`;
  - ошибки не содержат URL, пути, ответа upstream и тела файла; в
    `Debug` — только id и код.
- UI (`ModelsSection`):
  - карточка каждой модели: имя, версия, размер, лицензия (ссылка),
    статус «входит в поставку»/«установлена»/«не установлена»;
  - для альтернативной модели — «Скачать», прогресс с
    `role="progressbar"`, «Отмена», «Повторить»;
  - перед первой загрузкой — подтверждение с лицензией и пояснением, что
    скачивается только файл модели, без аудио, транскриптов и телеметрии;
  - после успеха — обновить `ModelsView`; выбор модели по-прежнему идёт
    через существующую миграцию `active_model`;
  - ошибки локализованы, сырой текст не показывается;
  - RU/EN, `npm run i18n:check`.
- Не добавлять автозагрузку, фоновую догрузку и «рекомендации» моделей.

### 5. Релизная конфигурация, матрица сборок и arm64

- `src-tauri/tauri.release.conf.json`:
  - `bundle.resources` для моделей и ORT (Windows/Linux);
  - `bundle.externalBin` для ffmpeg/ffprobe;
  - `bundle.macOS.frameworks` для ORT;
  - при необходимости — platform-specific настройки в отдельных
    `tauri.windows.conf.json`/`tauri.macos.conf.json`, но без секретов.
- Релизный workflow:
  - матрица: `windows-latest` (x64), `ubuntu-22.04` (x64),
    `ubuntu-24.04-arm` (arm64), `macos-latest` (arm64),
    `macos-15-intel` (x64);
  - для каждого target — `assets:fetch`/`build-ffmpeg` до
    `tauri-action`;
  - `tauri-action` получает `args` с `--target` и
    `--config src-tauri/tauri.release.conf.json`;
  - кэш runtime-ресурсов и ffmpeg по target и хэшу манифеста;
  - таймаут job'а увеличить с учётом сборки ffmpeg (например, 90 минут);
  - Linux-зависимости Tauri и инструменты сборки ffmpeg — на обоих
    Linux-раннерах;
  - macOS: подпись вложенных dylib/бинарников; notarization остаётся
    опциональной, как в TASK-021.
- Артефакты:
  - Windows: NSIS x64 (основной), MSI (если остаётся);
  - Linux x64/arm64: AppImage, `.deb`, `.rpm`;
  - macOS arm64/x64: `.dmg` (+ `.app.tar.gz` для updater).
- `latest.json`:
  - пять платформ: `windows-x86_64`, `linux-x86_64`, `linux-aarch64`,
    `darwin-aarch64`, `darwin-x86_64`;
  - у каждой — непустые `url` и `signature`;
  - добавить `scripts/check-release.mjs`, который проверяет
    `latest.json`, наличие артефактов и SHA-256; запускать после
    draft-релиза на скачанных активах;
  - при отсутствии платформы workflow падает, публикация вручную
    запрещена.
- CI `platform-check`:
  - добавить `ubuntu-24.04-arm` и `macos-latest` (arm64); сохранить
    Windows x64;
  - не собирать бандлы в обычном CI, только `cargo check`/`tauri build
    --no-bundle` без runtime-ресурсов;
  - убедиться, что отсутствие ресурсов не ломает dev/CI.
- Документировать, что `.deb`/`.rpm` не обновляются updater'ом; на Linux
  автообновление — только AppImage.

### 6. winget

- `packaging/winget/`:
  - версия: `Spock5618.MeetingMemory.yaml`;
  - установщик: `Spock5618.MeetingMemory.installer.yaml`;
  - локали en-US и ru-RU: `...locale.en-US.yaml`, `...locale.ru-RU.yaml`.
- Поля:
  - `PackageIdentifier: Spock5618.MeetingMemory`;
  - `PackageName: MeetingMemory`, `Publisher: Spock5618`,
    `License: AGPL-3.0-only`, `Moniker: meetingmemory`;
  - `InstallerType: nullsoft`, `Architecture: x64`,
    `InstallerUrl` и `InstallerSha256` из артефакта;
  - `Scope` соответствует выбранному режиму NSIS (per-user);
  - `ShortDescription`, `Description`, `Tags`, `HomepageUrl`,
    `PublisherUrl`, `LicenseUrl`;
  - версия — SemVer без ведущего `v`.
- `scripts/render-packaging.mjs`:
  - читает отчёт релизной сборки (версия, URL, SHA-256, имена
    артефактов);
  - подставляет значения в шаблоны;
  - валидирует HTTPS, 64 hex, SemVer и отсутствие абсолютных путей;
  - не содержит токенов и не печатает их.
- Публикация:
  - первая — ручной PR в `microsoft/winget-pkgs` по инструкции в
    `docs/packaging.md`;
  - последующие — `wingetcreate update --submit` только при наличии
    `WINGET_TOKEN`; иначе манифесты выкладываются артефактом;
  - проверить `winget validate` и `winget install` на чистой Windows VM.
- Не добавлять зависимости winget на GPL-сборку ffmpeg: она уже входит в
  приложение.

### 7. Homebrew

- `packaging/homebrew/Casks/meetingmemory.rb`:
  - один cask с `on_arm`/`on_intel` или эквивалентными блоками;
  - URL на `dmg` соответствующей архитектуры, отдельный `sha256`;
  - `name "MeetingMemory"`, `desc`, `homepage`;
  - `app "MeetingMemory.app"`;
  - `zap trash:` для данных приложения (без пользовательских путей в
    репозитории).
- `scripts/render-packaging.mjs` генерирует cask из фактических `dmg` и
  SHA-256; значения не пишутся вручную.
- Публикация:
  - tap `Spock5618/homebrew-tap`, cask `meetingmemory`;
  - при наличии `HOMEBREW_TAP_TOKEN` — автоматический коммит в tap;
  - без токена — cask выкладывается артефактом и обновляется вручную;
  - проверить `brew audit --cask --strict` и
    `brew install --cask spock5618/tap/meetingmemory` на macOS arm64 и
    x64.
- Не подавать в homebrew/cask в v0.1; это отдельная задача после
  набора популярности.

### 8. Документы и лицензии

- `docs/adr/0012-packaging-runtime-assets.md` — решения по ORT, ffmpeg,
  моделям, checksums, подписи, winget/brew.
- `docs/packaging.md` — как устроены runtime-ресурсы, как собрать локально,
  как проверить хэши, как выпустить winget/brew, какие файлы нельзя
  коммитить.
- `docs/releasing.md` — обновить матрицу до пяти платформ, добавить
  `linux-aarch64`, runtime-ресурсы, проверку `latest.json`, лицензии,
  winget/brew и smoke-чеклист.
- `README.md`/`README.ru.md` — установка на трёх ОС, офлайн-первый запуск,
  базовые и альтернативные модели, лицензии, winget/brew, ограничения
  `.deb`/`.rpm` и неподписанных сборок.
- `SECURITY.md` — целостность runtime-ресурсов, SHA-256, запрет бинарников
  в git, проверка релизов, отсутствие секретов и PII в манифестах.
- `THIRD_PARTY_LICENSES.md` — перевести ONNX Runtime, модели и ffmpeg из
  «not bundled» в «bundled»: версии, лицензии, ссылки, атрибуция
  WeSpeaker/VoxCeleb (CC-BY-4.0), LGPL-условия ffmpeg и source offer.
- `NOTICE` — атрибуция моделей, ORT и ffmpeg.
- `CHANGELOG.md` — запись в `Unreleased`.
- `PROJECT.md` §8/§9/§11/§12/§14 — обновить после выполнения: матрица,
  размеры, риски, решения, журнал.
- `AGENTS.md` — TASK-022 DONE после выполнения, следующая TASK-023; новые
  команды `assets:fetch`/`assets:verify`/`assets:clean`.
- Этот файл — статус, результат, проверки и handoff после реализации.

### 9. Тесты

Node (Vitest или node:test):

- `runtime-assets`:
  - валидный манифест проходит;
  - дубликат id, неверный SHA-256, HTTP-URL, отсутствующая лицензия,
    абсолютный путь и `..` отклоняются;
  - несовпадение размера/хэша даёт понятную ошибку;
  - распаковка архива с `../` и symlink отклоняется;
  - staging не выходит за пределы каталога.
- `render-packaging`:
  - winget-манифесты содержат версию, URL, SHA-256, лицензию и
    архитектуру;
  - cask содержит arm64/x64 URL и разные SHA-256;
  - SemVer и 64 hex валидируются;
  - в выводе нет абсолютных путей и токенов.
- `check-release`:
  - `latest.json` с пятью платформами проходит;
  - отсутствие `linux-aarch64`, пустой `signature`/`url` или
    отсутствующий артефакт — ошибка.

Rust:

- ORT:
  - env имеет приоритет;
  - бандленный путь находится через resource dir/Frameworks;
  - symlink, каталог и пустой файл отклоняются;
  - отсутствие dylib не паникует, приложение собирается и открывается.
- ffmpeg:
  - env override имеет приоритет;
  - бинарник рядом с `current_exe` находится раньше `PATH`;
  - отсутствие инструмента даёт `ToolMissing` без абсолютного пути.
- Модели:
  - бандленные модели находятся через `resources/models`;
  - загрузка с корректным SHA-256 пишет файл атомарно;
  - неверный SHA-256 удаляет `.part` и возвращает
    `model_checksum_mismatch`;
  - превышение размера/обрыв потока отклоняются;
  - не-HTTPS URL, неизвестный id и повторная загрузка отклоняются;
  - существующий валидный файл не перезаписывается;
  - symlink и путь вне app data отклоняются;
  - `Debug`/ошибки не содержат URL, пути и тела ответа;
  - `ModelsView` не содержит `path`, `url` и `sha256`.
- Существующие тесты `cargo test`, `npm run ci` остаются зелёными.

CI/ручные:

- `npm run ci`, `cargo fmt --check`, `cargo clippy -D warnings`,
  `cargo check`, `cargo test`, `tauri build --no-bundle` — без
  runtime-ресурсов.
- Локальная релизная сборка с `assets:fetch` и
  `tauri.release.conf.json` — на Linux x64.
- Чистая VM/устройство на каждой ОС:
  - установка и запуск;
  - базовые модели находятся без env и интернета;
  - импорт и диаризация работают офлайн;
  - альтернативная модель скачивается, проверяется SHA-256, не
    активируется автоматически;
  - повреждённый/подменённый файл отклоняется;
  - импорт с бандленным ffmpeg работает для всех заявленных форматов;
  - обновление с предыдущей версии работает на Windows x64, macOS
    arm64/x64, Linux x64/arm64 (AppImage);
  - winget install/upgrade и brew install/upgrade работают;
  - macOS: `codesign --verify --deep --strict` и (при наличии
    сертификата) notarization;
  - в логах и UI нет абсолютных путей, URL с токенами, приватных ключей
    и PII.

## Вне объёма

- Windows arm64, macOS universal binary, Linux 32-bit и RISC-V.
- Flatpak, Snap, AUR, Docker, portable-архивы сверх уже выбранных
  форматов.
- Статическая линковка ONNX Runtime, замена `ort`, GPU/CUDA/DirectML
  провайдеры.
- Конвертация моделей в ONNX внутри продукта; конвертация остаётся в
  `spike/`, в поставку попадают готовые `.onnx`.
- Автоматическая загрузка моделей, «рекомендации», фоновые обновления
  моделей и каталог с сервера.
- Homebrew core/cask, автоматическая первая публикация в winget,
  code-signing сертификаты (остаются опциональными, как в TASK-021).
- Изменение схемы SQLite, пайплайна, идентичности спикеров, формата
  экспорта и существующих команд.
- Новые ASR-провайдеры, облачная диаризация, телеметрия, аналитика,
  LLM-функции.
- Релиз `v0.1.0` и полный smoke на трёх ОС — TASK-023/TASK-024.

## Результат выполнения

Реализовано:

- `packaging/runtime-assets.json` с закреплёнными HTTPS URL, размерами и
  SHA-256 для ONNX Runtime 1.22.0 (5 target triple), исходников ffmpeg 7.1.1
  и четырёх моделей; лицензии и license URL у каждой записи.
- `scripts/fetch-runtime-assets.mjs`, `verify-runtime-assets.mjs`,
  `build-ffmpeg.mjs`, `build-release-report.mjs`, `render-packaging.mjs`,
  `check-release.mjs` и общие модули `scripts/lib/`; безопасная распаковка
  zip/tar, проверка извлечённого файла, атомарная запись, staging в
  игнорируемых каталогах.
- `npm run assets:fetch` / `assets:verify` / `assets:clean`,
  `packaging:render`, `release:check`; `assets:verify` входит в `npm run ci`.
- Rust: `runtime::configure_ort_dylib` до инициализации ORT; `AudioTools`
  с env override, поиском рядом с `current_exe` и fallback в `PATH`;
  `settings/models_download.rs` с реестром загрузок, Channel-прогрессом,
  отменой, ограничениями, инкрементальным SHA-256, `.part` + atomic rename,
  отказом от symlink и стабильными кодами без URL/путей.
- Tauri-команды `download_model` и `cancel_model_download`; аддитивные
  `bundled`, `downloadable`, `licenseUrl`, `downloadSizeBytes` в
  `ModelOptionView`; `path`/`url`/`sha256` остаются в Rust.
- UI «Настройки → Локальные модели»: статусы «входит в поставку»/
  «установлена»/«не установлена», ссылка на лицензию, подтверждение перед
  первой загрузкой, `role="progressbar"`, отмена, повтор, RU/EN.
- Релизные конфиги `tauri.release*.conf.json`, матрица из пяти платформ,
  `verify-release`, `packaging`, опциональные winget/Homebrew jobs, кэш
  runtime-ресурсов, `platform-check` с Linux arm64 и macOS arm64.
- `docs/adr/0012-packaging-runtime-assets.md`, `docs/packaging.md`,
  обновлённые `docs/releasing.md`, README EN/RU, SECURITY,
  THIRD_PARTY_LICENSES, NOTICE, CHANGELOG, PROJECT и AGENTS.

Проверено локально:

- `npm run lint`, `npm run typecheck`, `npm run test` (включая Node-тесты
  манифеста, распаковки, packaging и `latest.json`), `npm run i18n:check`,
  `npm run assets:verify`.
- `cargo check --all-targets`, `cargo test --lib` (372 passed, 1 ignored) —
  с локальным pkg-config/sysroot окружением.
- `npm run assets:fetch -- --only models,ort --target x86_64-unknown-linux-gnu`
  и `--check`: базовые модели и `libonnxruntime.so` скачаны и совпали с
  манифестом.
- `assets:fetch --only ffmpeg` не запускался целиком: сборка ffmpeg требует
  отдельного toolchain и времени; скрипт и configure-строка проверены
  статически и входят в релизный workflow.

Не выполнено в этом окружении: реальные сборки/подписи на пяти платформах,
`winget validate`, `brew audit`, чистая VM/smoke. Это переносится в TASK-023
и выполняется по чеклисту ниже.

## Definition of Done

- [ ] `packaging/runtime-assets.json` содержит ORT, ffmpeg, базовые и
      альтернативные модели с версиями, URL, размерами, SHA-256 и
      лицензиями; `assets:verify` проходит.
- [ ] `assets:fetch` скачивает и проверяет ресурсы, безопасно
      распаковывает архивы и не оставляет частичных файлов; staging
      игнорируется git.
- [ ] Базовые модели и ONNX Runtime входят в релизные артефакты; на
      чистой машине диаризация работает офлайн без env-переменных.
- [ ] ffmpeg/ffprobe LGPL-сборки входят в артефакты; импорт работает без
      системного ffmpeg; лицензия, исходники и relink-материалы описаны и
      доступны.
- [ ] `ORT_DYLIB_PATH` выставляется на бандленный dylib до инициализации
      ORT; отсутствие файла не мешает запуску приложения.
- [ ] Альтернативные модели скачиваются только по действию пользователя,
      с показом лицензии, подтверждением, прогрессом, отменой и проверкой
      SHA-256; ошибки стабильны и не содержат URL/путей.
- [ ] `ModelsView` отдаёт только безопасные аддитивные поля; `path`,
      `url` и `sha256` не покидают Rust.
- [ ] Релиз собирает пять артефактов: Windows x64, Linux x64, Linux
      arm64, macOS arm64, macOS x64; `latest.json` содержит
      `linux-aarch64` и все остальные платформы с непустыми
      `url`/`signature`.
- [ ] `platform-check` включает Linux arm64 и macOS arm64; обычный CI не
      требует runtime-ресурсов.
- [ ] winget-манифесты генерируются из фактических артефактов, проходят
      `winget validate`, первая публикация описана; токены не в git.
- [ ] Homebrew cask генерируется из фактических `dmg`, проходит
      `brew audit --cask --strict`, публикуется в собственный tap;
      arm64/x64 используют разные SHA-256.
- [ ] macOS вложенные dylib/бинарники подписаны; ad-hoc и notarization
      ограничения описаны.
- [ ] `docs/adr/0012-packaging-runtime-assets.md`, `docs/packaging.md`,
      `docs/releasing.md`, README EN/RU, SECURITY, THIRD_PARTY_LICENSES,
      NOTICE, CHANGELOG, PROJECT и AGENTS обновлены.
- [ ] `npm run ci`, `npm run assets:verify`, `cargo fmt --check`,
      `cargo clippy -D warnings`, `cargo check`, `cargo test` и
      `tauri build --no-bundle` проходят.
- [ ] В git нет моделей, dylib/dll/so, ffmpeg, установщиков, аудио, PII,
      баз, ключей и абсолютных путей; проверки из AGENTS.md проходят.
- [ ] Сделан осмысленный коммит с DCO sign-off.

## Проверка

```bash
npm ci
npm run ci
npm run assets:verify
npm run assets:fetch -- --target x86_64-unknown-linux-gnu
npm run tauri build -- --config src-tauri/tauri.release.conf.json
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path src-tauri/Cargo.toml --all-targets
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
npm run tauri build -- --no-bundle
node scripts/check-release.mjs --release-dir <draft-assets>
git status --short
git diff --check
git grep --cached -nE '(ghp_|github_pat_|sk-|AKIA|BEGIN .*PRIVATE KEY|TAURI_SIGNING_PRIVATE_KEY|WINGET_TOKEN|HOMEBREW_TAP_TOKEN)'
git ls-files | grep -E '\.(wav|mp3|m4a|flac|ogg|mp4|mov|webm|onnx|sqlite|sqlite3|db|pem|key|p12|pfx|jks|dll|dylib|so|exe|dmg|AppImage|deb|rpm|zip|tar|bz2|xz|gz)$'
```

Дополнительно вручную:

- собрать релизные артефакты на всех пяти платформах и проверить, что
  базовые модели и ffmpeg находятся без env и системных пакетов;
- установить на чистые VM/устройства Windows x64, macOS arm64/x64, Linux
  x64/arm64;
- проверить импорт mp3/m4a/wav/mp4/mov/webm бандленным ffmpeg;
- скачать CAM++ и ERes2NetV2, проверить SHA-256, отмену, повтор и отказ
  при подмене файла;
- проверить, что при отсутствии интернета приложение работает с базовыми
  моделями, а загрузка альтернативной показывает локализованную ошибку;
- проверить автообновление с предыдущей версии на всех платформах,
  включая Linux arm64 AppImage;
- проверить `latest.json` на пять платформ и отсутствие платформы без
  `signature`/`url`;
- проверить `winget install`/`winget upgrade` и
  `brew install --cask`/`brew upgrade --cask`;
- проверить `codesign --verify --deep --strict` на macOS и отсутствие
  предупреждений о повреждённом dylib;
- проверить, что в логах, `Debug`, UI и манифестах нет абсолютных путей,
  URL с токенами, приватных ключей и PII.

## Риски

| Риск | Митигация |
|---|---|
| arm64-раннер GitHub недоступен или медленный | Использовать `ubuntu-24.04-arm`; при недоступности — cross-compile в отдельной job с явной пометкой; smoke всё равно на arm64 |
| Сборка ffmpeg долгая/хрупкая | Кэш по хэшу исходников и configure-строке; фиксированная версия; отдельная job с увеличенным таймаутом; альтернатива — закреплённый LGPL-бинарник для Windows/Linux и собственная сборка для macOS |
| LGPL-претензии к статической сборке | Публиковать исходники, configure-строку, скрипт и объектные файлы для relink; не включать GPL/nonfree; описать source offer в THIRD_PARTY_LICENSES |
| Подпись вложенных dylib/бинарников на macOS | `bundle.macOS.frameworks` + `externalBin`; подписывать до бандла; проверять `codesign --deep --strict`; ad-hoc ограничения документировать |
| Notarization ломается из-за вложенных файлов | Явно подписывать каждый dylib/бинарник; не использовать `--deep` для подписи; проверять в smoke |
| ORT не загружается из ресурсов/AppImage | Тест на чистой машине и в AppImage; путь из `resource_dir`/Frameworks; env override; отсутствие файла не блокирует запуск |
| Версия ORT несовместима с `api-22` | Зафиксировать совместимую версию; smoke-тест диаризации; не обновлять `ort` в этой задаче |
| Хэш/URL upstream изменился | SHA-256 в манифесте; сборка падает при несовпадении; mirror только с тем же хэшем; не подставлять «последнюю» версию |
| Модель скачана повреждённой/подменённой | Потоковый SHA-256, лимит размера, `.part` + atomic rename, удаление при ошибке, отказ от symlink |
| Загрузка модели утекает в WebView | Только Rust-команда; id вместо URL; ошибки без URL/пути; тесты на `ModelsView` |
| Автозагрузка модели нарушает офлайн/приватность | Нет автозагрузки; только явное действие; текст в UI; базовые модели уже в поставке |
| Размер установщика вырос | Базовые модели ~32.5 МБ; ffmpeg static; измерить артефакты; альтернативные модели не бандлятся; сжатие NSIS/dmg |
| Антивирус ложно срабатывает на ffmpeg | Подписывать бинарники при наличии сертификата; документировать; использовать официальную сборку из исходников |
| Linux AppImage не видит ресурсы | Проверка `resource_dir` в AppImage; smoke на x64/arm64; не полагаться на текущий каталог |
| `.deb`/`.rpm` не обновляются | Явно указать AppImage как канал; пакетный менеджер — для `.deb`/`.rpm`; документация |
| winget/brew отклоняют манифест | Валидация `winget validate`/`brew audit`; генерировать из реальных артефактов; первая публикация вручную |
| Токены winget/brew утекают | Только GitHub secrets; не логировать; не коммитить; workflow не на fork-PR |
| macOS cask не различает arm64/x64 | Отдельные URL и SHA-256 в `on_arm`/`on_intel`; проверка на обеих архитектурах |
| CI начинает требовать тяжёлые ресурсы | Релизная конфигурация отдельно; обычный CI без `assets:fetch`; `tauri build --no-bundle` без ресурсов |
| Случайная утечка моделей/бинарников в git | `.gitignore`, `git ls-files`-проверка, pre-publication grep, code review |

## Этапы выполнения

1. Добавить `packaging/runtime-assets.json`, скрипты `assets:*`,
   `.gitignore` и тесты манифеста/распаковки.
2. Подключить бандленный ONNX Runtime, настроить путь до `ort::init`,
   релизную конфигурацию и проверить запуск без ресурсов.
3. Собрать LGPL ffmpeg/ffprobe, подключить `externalBin`, добавить
   переопределения и тесты импорта.
4. Забандлить базовые модели, реализовать Rust-загрузку альтернативных
   моделей, команды, прогресс/отмену, UI и i18n.
5. Расширить матрицу релиза до пяти платформ, добавить arm64 Linux,
   `latest.json` и `check-release`.
6. Добавить генерацию winget/Homebrew, шаблоны, валидацию и документацию
   публикации.
7. Обновить ADR, `docs/packaging.md`, `docs/releasing.md`, README,
   SECURITY, THIRD_PARTY_LICENSES, NOTICE, CHANGELOG, PROJECT и AGENTS.
8. Прогнать полный CI, локальную релизную сборку и smoke на чистых
   машинах; исправить найденное; сделать коммит.

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md §3–§9/§11–§14,
docs/adr/0001-speaker-stack.md, docs/adr/0006-ui-commands-and-worker.md,
docs/adr/0011-settings-and-models.md, tasks/TASK-005-ci-scaffold.md,
tasks/TASK-006-oss-docs.md, tasks/TASK-008-audio-import-ffmpeg.md,
tasks/TASK-010-diarization.md, tasks/TASK-020-onboarding-settings-models.md,
tasks/TASK-020b-asr-model-discovery.md,
tasks/TASK-021-auto-update-signing.md и
tasks/TASK-022-platform-builds-bundling.md. Выполни TASK-022: сборки трёх
платформ, arm64 Linux, бандлинг ONNX Runtime/моделей/ffmpeg и winget/brew.

Сделай воспроизводимый манифест runtime-ресурсов с URL/размером/SHA-256,
скрипты assets:fetch/verify/clean и безопасную распаковку; бинарники и
модели не коммить. Забандли базовые модели pyannote segmentation-3.0 и
WeSpeaker ResNet34-LM в resources, ONNX Runtime — динамически (macOS через
bundle.macOS.frameworks), задай ORT_DYLIB_PATH до инициализации ORT.
Собери статический LGPL ffmpeg/ffprobe без GPL/nonfree, подключи как
externalBin, сохрани env override и PATH fallback, оформи лицензию,
исходники и relink-материалы. Добавь загрузку CAM++/ERes2NetV2 только по
действию пользователя: Rust-команда с Channel-прогрессом, отменой,
проверкой SHA-256, atomic rename, стабильными кодами ошибок без URL/путей;
UI с лицензией, подтверждением и прогрессом. Расширь релизную матрицу до
Windows x64, Linux x64, Linux arm64, macOS arm64/x64; latest.json должен
содержать linux-aarch64; AppImage — канал обновления Linux, .deb/.rpm —
пакетный менеджер. Сгенерируй winget-манифесты и Homebrew cask из реальных
артефактов, публикация вручную или по токену из secrets. Подпиши вложенные
macOS dylib/бинарники. Обнови ADR, docs/packaging.md, docs/releasing.md,
README EN/RU, SECURITY, THIRD_PARTY_LICENSES, NOTICE, CHANGELOG, PROJECT и
AGENTS.

Не добавляй Windows arm64, macOS universal, Flatpak/Snap/AUR, статический
ORT, GPU, автозагрузку моделей, телеметрию, облачную обработку, реальные
модели/бинарники/аудио/PII/ключи/абсолютные пути в git.

Работай этапами, после каждого этапа обновляй «Текущее состояние» и
запускай релевантные проверки.
```
