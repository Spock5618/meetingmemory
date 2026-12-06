# ADR 0012 — упаковка runtime-ресурсов, моделей и ffmpeg

- **Статус:** принято в TASK-022
- **Дата:** 2026-12-06
- **Контекст:** TASK-005, TASK-006, TASK-008, TASK-010, TASK-020,
  TASK-020b, TASK-021
- **Связанные документы:** `PROJECT.md` §8–§12, §14, ADR 0001, 0006, 0011,
  `docs/packaging.md`, `docs/releasing.md`,
  `tasks/TASK-022-platform-builds-bundling.md`

## 1. Контекст

До TASK-022 приложение работало только при ручной установке ONNX Runtime,
двух моделей и системного ffmpeg. Это несовместимо с обещанием «поставил и
пользуешься»: пользователь не должен искать бинарники, а релиз не должен
зависеть от того, что окажется в `PATH` на машине. При этом бинарники и
модели нельзя коммитить: они большие, часть из них несёт лицензионные
обязательства, а репозиторий должен оставаться чистым от PII и артефактов.

Нужен воспроизводимый пайплайн, который:

- фиксирует версию, URL, размер и SHA-256 каждого runtime-ресурса;
- скачивает и проверяет ресурсы до сборки, падая при любом расхождении;
- бандлит базовые модели и ONNX Runtime, но не альтернативные модели;
- собирает LGPL ffmpeg/ffprobe без GPL и nonfree;
- не требует ресурсов для `tauri dev`, обычного CI и `--no-bundle`;
- даёт пользователю явную загрузку альтернативных моделей с прогрессом,
  отменой, проверкой SHA-256 и показом лицензии;
- выпускает пять артефактов и корректный `latest.json` для arm64 Linux.

## 2. Решение

1. **Манифест — единственный источник истины.** `packaging/runtime-assets.json`
   содержит ORT (по target triple), исходники ffmpeg и модели. Все URL —
   HTTPS без credentials/query/fragment; SHA-256 — 64 hex; размеры
   положительные; у каждой записи есть лицензия и ссылка. Схему проверяет
   `scripts/verify-runtime-assets.mjs`; `npm run assets:verify` входит в
   `npm run ci`. Бинарники и распакованные файлы не попадают в git.
2. **Загрузка и распаковка — отдельный скрипт.** `assets:fetch` качает с
   таймаутом и повторными попытками, ограничивает редиректы и принимает
   только HTTPS, проверяет размер и SHA-256 архива, безопасно извлекает один
   member (zip/tar), проверяет SHA-256 и размер извлечённого файла и пишет
   результат атомарно. Архивы с `..`, абсолютными путями, symlink/hardlink
   отклоняются. Staging — `.cache/runtime-assets/`, `src-tauri/resources/`,
   `src-tauri/binaries/`; всё игнорируется git.
3. **ONNX Runtime динамический.** Версия 1.22.0 соответствует `ort` rc.15 и
   `api-22`. Готовые shared libraries берутся из официального wheel-дистрибутива
   Microsoft на PyPI (pinned URL + SHA-256), а не из «последней» сборки.
   Windows/Linux кладут библиотеку в `resources/ort/`; macOS — в
   `Contents/Frameworks` через `bundle.macOS.frameworks`, чтобы Tauri подписал
   dylib вместе с приложением. Статическая линковка ORT не используется.
4. **`ORT_DYLIB_PATH` выставляется до ORT.** `runtime::configure_ort_dylib`
   вызывается в Tauri `setup` до создания `ort::Environment` и до старта
   worker. Явный env имеет приоритет. Бандленный файл принимается только как
   регулярный непустой файл; symlink и каталог отклоняются. Если файла нет,
   приложение открывается, а диаризация показывает `model_unavailable`.
   Путь не логируется и не уходит во frontend.
5. **ffmpeg/ffprobe — статическая LGPL-сборка.** `scripts/build-ffmpeg.mjs`
   скачивает закреплённый tarball, сверяет SHA-256, конфигурирует с
   `--disable-gpl --disable-nonfree --disable-network --disable-autodetect`,
   оставляет декодеры/демуксеры поддерживаемых форматов и только
   `pcm_s16le`/`wav` из энкодеров/мультиплексоров. Бинарники получают суффикс
   target triple и подключаются как `externalBin` только в release-конфиге.
   Исходники, configure-строка и relink-материалы описаны в
   `THIRD_PARTY_LICENSES.md`; в артефакт кладётся
   `ffmpeg-build-info.json` без локальных путей.
6. **Поиск инструментов сохраняет dev-сценарий.** `MEETINGMEMORY_FFMPEG` и
   `MEETINGMEMORY_FFPROBE` имеют приоритет; затем ищется файл рядом с
   `current_exe()` (так Tauri кладёт `externalBin`), затем имя в `PATH`.
   Ошибка `ToolMissing` не содержит абсолютного пути.
7. **Базовые модели бандлятся, альтернативные — по действию пользователя.**
   pyannote segmentation-3.0 (MIT) и WeSpeaker ResNet34-LM (CC-BY-4.0)
   попадают в `resources/models/` и находятся существующим `resolve()`
   через `resource_dir`. CAM++ и ERes2NetV2 не входят в установщик.
   Автозагрузки, фоновой догрузки и «рекомендаций» нет.
8. **Загрузка модели — Rust-команда.** WebView передаёт только id.
   `download_model` проверяет id по каталогу, требует `downloadable: true`,
   отказывает для бандленной/уже установленной модели, ограничивает
   редиректы/время/размер, пишет `.part`, считает SHA-256 по мере записи,
   делает `fsync` и атомарное переименование без перезаписи. Отмена —
   `cancel_model_download`. Коды стабильны: `model_download_failed`,
   `model_checksum_mismatch`, `model_download_cancelled`,
   `model_download_in_progress`, `model_already_installed`,
   `model_not_downloadable`. URL, пути и тело ответа не покидают Rust.
9. **Лицензия показывается до загрузки.** UI показывает название лицензии,
   ссылку и пояснение, что скачивается только файл модели; без подтверждения
   запрос не начинается. Прогресс идёт через Tauri `Channel`, есть отмена и
   повтор. Выбор активной модели по-прежнему требует явной миграции
   `active_model`.
10. **Релизная конфигурация отделена от dev.** `tauri.conf.json` не содержит
    `resources`, `externalBin` и `frameworks`. `tauri.release.conf.json` и
    платформенные release-конфиги подключаются только в релизном workflow.
    `tauri dev`, `npm run ci`, `cargo test` и `tauri build --no-bundle`
    работают без скачанных ресурсов.
11. **Пять платформ.** Windows x64 (NSIS), Linux x64 и arm64 (AppImage,
    `.deb`, `.rpm`), macOS arm64 и x64 (`.dmg`, `.app.tar.gz`). `latest.json`
    обязан содержать `windows-x86_64`, `linux-x86_64`, `linux-aarch64`,
    `darwin-aarch64`, `darwin-x86_64` с непустыми `url`/`signature`.
    `scripts/check-release.mjs` проверяет это на скачанных draft-активах.
    На Linux обновляется только AppImage; `.deb`/`.rpm` — через пакетный
    менеджер.
12. **winget и Homebrew генерируются из фактических артефактов.**
    `scripts/build-release-report.mjs` считает SHA-256 скачанных файлов,
    `scripts/render-packaging.mjs` подставляет версию, URL и хэши в шаблоны.
    Первая публикация winget — ручной PR в `microsoft/winget-pkgs`. Cask
    публикуется в собственный tap `Spock5618/homebrew-tap`. Автоматическая
    публикация возможна только при `WINGET_TOKEN`/`HOMEBREW_TAP_TOKEN` из
    GitHub secrets; без токенов манифесты выкладываются артефактом.
13. **Подпись вложенных файлов.** macOS dylib входит через `frameworks`,
    ffmpeg/ffprobe — через `externalBin`; Tauri подписывает их тем же
    identity. Ad-hoc подпись (`-`) допускается для локальных сборок, но не
    снимает предупреждения Gatekeeper. Notarization остаётся опциональной.
14. **Никаких новых сетевых зависимостей.** Обновления — GitHub Releases;
    загрузка альтернативной модели — явный запрос к закреплённому upstream;
    аудио, транскрипты и эмбеддинги никуда не отправляются. В манифесте и
    UI нет токенов, PII и абсолютных путей.
15. **Схема БД и контракты не ломаются.** Миграции не добавляются.
    `ModelsView` получает только безопасные аддитивные поля; `path`, `url` и
    `sha256` не выходят из Rust.

## 3. Последствия

- Установщик вырос примерно на 32.5 МБ моделей, ~56 МБ universal dylib на
  macOS (для обеих архитектур) и несколько десятков мегабайт ffmpeg.
  Альтернативные модели не входят в бандл.
- CI и разработка не требуют ресурсов; релизная сборка требует сети или
  прогретого кэша и падает при несовпадении SHA-256.
- Сборка ffmpeg самая долгая часть релиза; она кэшируется по хэшу исходников,
  configure-строке и target.
- Появляется обязанность поддерживать source offer и relink-материалы для
  LGPL ffmpeg. Это описано в `THIRD_PARTY_LICENSES.md`.
- Пользователь получает офлайн-первый запуск с базовыми моделями и осознанную
  загрузку альтернатив вместо «звонящего домой» клиента.

## 4. Addendum — TASK-022g (2026-12-06)

Пункт 3 фиксировал `1.22.0`/`api-22` на момент TASK-022. TASK-022g обновил
пин до ONNX Runtime **1.23.2** и feature `ort` до **`api-23`**: диаризация
просит `GraphOptimizationLevel::Level3` (`ORT_ENABLE_LAYOUT = 3`), а этот
уровень появился только в 1.23, и runtime обязан совпадать с feature крейта.
macOS больше не использует universal2: arm64 и x86_64 колёса запинены
отдельно. `npm run assets:verify` проверяет, что `onnxruntime.apiVersion`
совпадает с `api-NN` в `src-tauri/Cargo.toml`, а `major.minor` версии ORT
соответствует `apiVersion`. Историческая часть выше не переписана.
