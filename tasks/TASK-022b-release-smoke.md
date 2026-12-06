# TASK-022b — IMPL/QA: завершение TASK-022 — release smoke и найденные проблемы

Status: PAUSED (Linux x64 smoke выполнен; кросс-платформенные сборки и
проверки вернутся после TASK-022c–022f)
Type: IMPL/QA follow-up (реальные сборки и smoke TASK-022; без новых
пользовательских функций, схемы БД, пайплайна и формата экспорта)
Зависимости: TASK-022 (`87e0680` + исправление имён `externalBin`), TASK-021,
TASK-020b, TASK-013
Приоритет: следующий; после него — TASK-023 (финальный smoke трёх ОС) и
TASK-024 (`v0.1.0`).

## Цель

Довести TASK-022 от «код и локальные тесты» до подтверждённого релизного
результата: собрать и проверить runtime-ресурсы на реальных платформах,
убедиться, что упакованное приложение находит ONNX Runtime, модели и ffmpeg
без env, проверить загрузку альтернативных моделей и выпустить пять
артефактов с корректным `latest.json`, подписью, winget и Homebrew.

Задача не добавляет новых функций. Всё найденное в smoke чинится в рамках
этой задачи.

## Исходное состояние

TASK-022 реализована и закоммичена (`87e0680`): манифест runtime-ресурсов,
`assets:fetch/verify/clean`, безопасная распаковка, бандлинг ORT и базовых
моделей, LGPL ffmpeg, загрузка CAM++/ERes2NetV2, UI моделей, релизная
матрица, winget/Homebrew, документация.

Локальный Linux x64 smoke уже дал результаты:

- ffmpeg 7.1.1 собран из pinned tarball; `ldd` показывает только `libc` и
  `libm`, сетевые протоколы отключены;
- бандленным ffmpeg/ffprobe успешно импортированы синтетические
  wav/mp3/m4a/mp4/mov/webm в mono 16 kHz `pcm_s16le`;
- собраны AppImage, `.deb` и `.rpm`; внутри есть модели, `ort/libonnxruntime.so`
  и `ffmpeg-build-info.json`;
- найдена проблема: `externalBin` с именами `ffmpeg`/`ffprobe` ставился в
  `/usr/bin/ffmpeg` и конфликтовал с системным пакетом. Исправление —
  `meetingmemory-ffmpeg`/`meetingmemory-ffprobe` как `externalBin`, поиск
  сначала prefixed-имени рядом с executable, затем обычного `ffmpeg` в `PATH`;
- сборка updater-подписи не выполнялась: нет приватного minisign-ключа.

Исправление имён `externalBin` должно быть проверено полным CI и
закоммичено вместе с этой задачей.

## Результаты smoke

### Linux x64, 2026-12-06

Выполнено:

- исправление `externalBin` закоммичено (`acc5e80`); `npm run ci` проходит
  (lint, typecheck, 107 тестов, i18n, version, `assets:verify`, build);
- в собранных AppImage и `.deb` есть `usr/bin/meetingmemory-ffmpeg`,
  `usr/bin/meetingmemory-ffprobe`, обе базовые модели,
  `ort/libonnxruntime.so` и `ffmpeg-build-info.json`; обычных
  `usr/bin/ffmpeg`/`usr/bin/ffprobe` нет;
- бандленный ffmpeg статический (`ldd` показывает только `libc`/`libm`),
  собран из pinned tarball с отключёнными GPL/nonfree/network;
- импорт wav, mp3, m4a, mp4, mov и webm бандленной парой ffmpeg/ffprobe
  проверен: все шесть форматов дают mono 16 kHz `pcm_s16le`;
- найден и исправлен дефект: в `configuration`/datadir и
  `ffbuild/config.mak` попадал абсолютный путь build-каталога с именем
  пользователя. Сборка теперь использует `--prefix=/usr` и `DESTDIR`, а
  сборка и `assets:fetch --check` падают при утечке repo-пути. После
  пересборки `-version` печатает только `--prefix=/usr`, локальных путей в
  бинарниках нет;
- `npm run ffmpeg:relink` собирает
  `ffmpeg-<version>-<target>-relink.tar.gz` (static libraries, headers,
  fftools objects, точный config) без локальных путей; release workflow
  прикрепляет архивы к draft, `check-release --relink` требует все пять.

Не проверено на этой машине (нужны Windows/macOS/arm64, development-пакеты
Tauri и релизные секреты):

- `cargo fmt/clippy/check/test` не запускаются: нет `gtk+-3.0` и
  `webkit2gtk-4.1` development-пакетов и прав на их установку;
- пересборка `.deb`/`.rpm`/AppImage после исправления ffmpeg (cargo не может
  пересобрать приложение без этих пакетов); артефакты, собранные до
  исправления, содержат старый ffmpeg и должны быть пересобраны в CI;
- артефакты Windows/macOS/arm64, `latest.json` и подпись updater;
- запуск упакованного приложения без env и `codesign --verify --deep
  --strict`;
- загрузка CAM++/ERes2NetV2, отмена, повтор и SHA-256 mismatch;
- `winget validate/install/upgrade`, `brew audit/install/upgrade`.

Остаточные риски: кросс-платформенное размещение `externalBin` и ORT
(особенно macOS `Contents/Frameworks` и Windows NSIS), поведение Tauri при
записи `meetingmemory-ffmpeg.exe` рядом с executable, а также подпись
вложенных бинарников проверяются только в реальных сборках.

## Объём работ

### 1. Зафиксировать исправление `externalBin`

- Проверить `src-tauri/tauri.release.conf.json`,
  `scripts/lib/ffmpeg.mjs`, `AudioTools::discover*`, тесты и документацию.
- Убедиться, что `.deb`/`.rpm` больше не содержат `/usr/bin/ffmpeg` и
  `/usr/bin/ffprobe`, а содержат `meetingmemory-ffmpeg`/
  `meetingmemory-ffprobe`.
- Проверить AppImage: внутри `usr/bin/meetingmemory-ffmpeg`, поиск рядом с
  `current_exe` работает.
- Прогнать `npm run ci`, `cargo fmt/clippy/check/test`.
- Закоммитить с DCO sign-off.

### 2. Реальные сборки и проверка артефактов

- Собрать пять артефактов: Windows x64 NSIS, Linux x64/arm64
  AppImage/`.deb`/`.rpm`, macOS arm64/x64 `.dmg`/`.app.tar.gz`.
- Проверить, что в каждом артефакте есть:
  - `models/pyannote-segmentation-3.0.onnx`;
  - `models/wespeaker-resnet34-lm.onnx`;
  - ONNX Runtime (`ort/` или `Contents/Frameworks/libonnxruntime.dylib`);
  - `meetingmemory-ffmpeg`/`meetingmemory-ffprobe` (или `.exe`);
  - `ffmpeg-build-info.json` без абсолютных путей.
- Проверить `latest.json`: ровно пять платформ, непустые `url` и
  `signature`; `node scripts/check-release.mjs --release-dir <draft-assets>`.
- Проверить подпись updater: `.sig` для каждого updater-бандла.
- macOS: `codesign --verify --deep --strict`, отсутствие предупреждений о
  повреждённом dylib; ad-hoc и notarization ограничения — в документации.
- Windows: NSIS — основной установщик; `winget` и `latest.json` используют
  его, а не MSI.

### 3. Smoke упакованного приложения

На чистых VM/устройствах Windows x64, macOS arm64/x64, Linux x64/arm64:

- установить и запустить приложение;
- убедиться, что без env и без интернета находятся базовые модели и ORT;
- импортировать mp3/m4a/wav/mp4/mov/webm бандленным ffmpeg;
- запустить диаризацию офлайн;
- проверить, что `ORT_DYLIB_PATH` не требуется и абсолютные пути не видны в
  UI/логах;
- проверить, что отсутствие ORT/модели не мешает открытию приложения и даёт
  понятный локализованный статус.

### 4. Загрузка альтернативных моделей end-to-end

- Скачать CAM++ и ERes2NetV2 через UI: лицензия, подтверждение, прогресс.
- Проверить отмену, повтор, `model_download_in_progress`,
  `model_already_installed`.
- Проверить несовпадение SHA-256: `.part` удаляется, установка не
  происходит.
- Проверить, что скачанный файл не активируется автоматически; активация —
  только существующей миграцией `active_model`.
- Проверить отсутствие интернета: локализованная ошибка, приложение остаётся
  работоспособным с базовыми моделями.
- Проверить, что в `ModelsView`, логах и ошибках нет URL, путей и SHA-256.

### 5. winget и Homebrew

- Сгенерировать отчёт и манифесты из реальных draft-артефактов.
- `winget validate` для трёх YAML; `winget install` и `winget upgrade` на
  чистой Windows x64.
- `brew audit --cask --strict`; `brew install --cask` и
  `brew upgrade --cask` на macOS arm64 и x64.
- Проверить разные SHA-256 для arm64/x64 dmg.
- Первая публикация winget — ручной PR; cask — в
  `Spock5618/homebrew-tap`.
- Убедиться, что токены `WINGET_TOKEN`/`HOMEBREW_TAP_TOKEN` не попадают в
  git, логи и артефакты.

### 6. LGPL ffmpeg relink

- В релизном workflow собирать и прикреплять к draft не только исходники,
  но и object files/static libraries, достаточные для relink.
- Проверить, что `ffmpeg-build-info.json` и release notes содержат версию,
  configure-строку и source offer.
- Не включать GPL/nonfree и не логировать локальные пути.

### 7. Документация и завершение

- Обновить `docs/packaging.md` и `docs/releasing.md` по результатам smoke.
- При найденных изменениях — `CHANGELOG.md`, `PROJECT.md`, `AGENTS.md`.
- Записать в этот файл результаты, проверенные платформы и остаточные риски.
- Сделать осмысленный коммит с DCO sign-off.

## Вне объёма

- Новые пользовательские функции, изменение схемы SQLite, пайплайна,
  идентичности спикеров и формата экспорта.
- Windows arm64, macOS universal, Linux 32-bit/RISC-V.
- Flatpak, Snap, AUR, Docker.
- Статический ORT, GPU/CUDA/DirectML, новые ASR-провайдеры.
- Автозагрузка моделей, телеметрия, облачная обработка.
- Релиз `v0.1.0` — TASK-024.

## Definition of Done

- [ ] Исправление `externalBin` проверено полным CI и закоммичено.
      Коммит есть (`acc5e80`), frontend CI проходит; Rust-часть проверяется
      только на CI/машине с Tauri development-пакетами.
- [ ] Все пять артефактов собраны; внутри есть модели, ORT, ffmpeg/ffprobe и
      build info; абсолютных путей нет. Linux x64 проверен; остальные — нет.
- [ ] `latest.json` содержит пять платформ с непустыми `url`/`signature`;
      `check-release` проходит на реальных активах.
- [ ] Упакованное приложение находит ORT и модели без env и работает офлайн.
- [ ] Импорт mp3/m4a/wav/mp4/mov/webm бандленным ffmpeg проверен на каждой
      платформе. Linux x64 проверен; остальные — нет.
- [ ] CAM++ и ERes2NetV2 скачиваются, отменяются, повторяются и отклоняются
      при неверном SHA-256; автозагрузки нет.
- [ ] `winget validate`, `winget install/upgrade`, `brew audit --cask
      --strict`, `brew install/upgrade` проходят.
- [ ] macOS nested dylib/бинарники подписаны; `codesign --verify --deep
      --strict` проходит.
- [x] LGPL объектные файлы/static libraries доступны для relink:
      `npm run ffmpeg:relink` и публикация архивов в workflow реализованы;
      Linux-архив собран и проверен локально.
- [ ] В git нет моделей, бинарников, установщиков, аудио, PII, баз, ключей и
      абсолютных путей.
- [ ] Документация обновлена, коммит с DCO sign-off.

## Проверка

```bash
npm ci
npm run ci
npm run assets:verify
npm run assets:fetch -- --target x86_64-unknown-linux-gnu
npm run tauri build -- --config src-tauri/tauri.release.conf.json \
  --config src-tauri/tauri.release.linux.conf.json
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path src-tauri/Cargo.toml --all-targets
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
node scripts/check-release.mjs --release-dir <draft-assets>
git status --short
git diff --check
git grep --cached -nE '(ghp_|github_pat_|sk-|AKIA|BEGIN .*PRIVATE KEY|TAURI_SIGNING_PRIVATE_KEY|WINGET_TOKEN|HOMEBREW_TAP_TOKEN)'
git ls-files | grep -E '\.(wav|mp3|m4a|flac|ogg|mp4|mov|webm|onnx|sqlite|sqlite3|db|pem|key|p12|pfx|jks|dll|dylib|so|exe|dmg|AppImage|deb|rpm|zip|tar|bz2|xz|gz)$'
```

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md, docs/adr/0012-packaging-runtime-assets.md,
docs/packaging.md, docs/releasing.md, tasks/TASK-022-platform-builds-bundling.md
и tasks/TASK-022b-release-smoke.md. Выполни TASK-022b: заверши release smoke
TASK-022 и устрани найденные проблемы.

Контекст: TASK-022 реализована в коммите 87e0680. Уже проверено локально на
Linux x64: ffmpeg 7.1.1 собран как static LGPL, импорт wav/mp3/m4a/mp4/mov/webm
работает, AppImage/deb/rpm собраны. Найдена и исправлена проблема: externalBin
назывался ffmpeg/ffprobe и ставился в /usr/bin, конфликтуя с системным пакетом;
теперь используются meetingmemory-ffmpeg/meetingmemory-ffprobe, а поиск
сначала проверяет prefixed-имя рядом с executable, затем ffmpeg в PATH.
Незакоммиченное исправление находится в рабочем дереве — сначала проверь его
полным CI и закоммить с DCO.

Доведи до конца:
- пять реальных артефактов (Windows x64, Linux x64/arm64, macOS arm64/x64);
- latest.json на пять платформ и check-release на реальных активах;
- проверку ORT/моделей/ffmpeg внутри упакованного приложения без env;
- импорт всех форматов бандленным ffmpeg на каждой платформе;
- загрузку CAM++/ERes2NetV2, отмену, повтор и SHA-256 mismatch;
- macOS codesign --verify --deep --strict;
- winget validate/install/upgrade и brew audit/install/upgrade;
- публикацию object files/static libraries для LGPL relink;
- обновление документации и коммит с DCO.

Не добавляй новые функции, не меняй схему БД, пайплайн, формат экспорта,
не добавляй Windows arm64/macOS universal/Flatpak/Snap/AUR/GPU/телеметрию/
автозагрузку моделей. Реальные модели, бинарники, аудио, PII, ключи и
абсолютные пути в git не попадают.
```
