# TASK-023 — QA: финальный smoke на Windows/macOS/Linux

Status: TODO
Type: QA (финальная проверка продукта перед v0.1.0; без новых функций)
Dependencies: TASK-022b (упаковка и runtime), TASK-022c (локальный Whisper),
TASK-022d (ASR по API), TASK-022e (MCP read-only), TASK-022f (MCP write),
TASK-021 (автообновление)
Priority: после TASK-022b; затем TASK-024

## Цель

Подтвердить, что релизный кандидат v0.1.0 работает на чистых машинах всех
целевых платформ не только как упаковка (это TASK-022b), но и как продукт:
локальный Whisper, API ASR, MCP read/write, идентичность спикеров, экспорт,
retention и обновление.

## Платформы

- Windows x64 (NSIS);
- Linux x64 (AppImage, `.deb`, `.rpm`);
- Linux arm64 (AppImage, `.deb`, `.rpm`);
- macOS arm64 (`.dmg`);
- macOS x64 (`.dmg`).

## Объём

### 1. Установка и запуск

- [ ] Установить артефакт на чистую VM/устройство.
- [ ] Приложение запускается без env и без интернета после установки.
- [ ] Версия в UI совпадает с тегом кандидата.
- [ ] Онбординг проходится, RU/EN переключается.

### 2. Локальный ASR

- [ ] Скачать recommended `small` через UI: прогресс, отмена, повтор.
- [ ] Обработать синтетическую встречу офлайн; слова и таймкоды есть.
- [ ] Сменить модель, удалить модель, проверить понятные ошибки.
- [ ] URL, пути и SHA-256 не видны в UI, логах и ошибках.

### 3. API ASR

- [ ] Custom OpenAI-совместимый endpoint: check connection, выбор модели.
- [ ] Удалённый endpoint требует consent; отзыв отменяет активные задания.
- [ ] Ключ хранится в keychain; в WebView отдаётся только `apiKeySet`.
- [ ] Ошибки без URL, ключей и тела ответа.
- [ ] Переключение local/API не ломает старые встречи и провенанс.

### 4. MCP read-only

- [ ] `meetingmemory-mcp` подключается в Claude Code и Codex CLI по docs.
- [ ] Работают `list_meetings`, `get_transcript`, `search_transcripts`,
      `list_people`.
- [ ] SQLite открыт read-only; запись невозможна.
- [ ] Ответы без абсолютных путей, URL и ключей.

### 5. MCP write и внешний ASR

- [ ] Write-инструменты выключены по умолчанию.
- [ ] После включения: `import_audio` → `start_processing` → `get_job`.
- [ ] `submit_transcript` с валидными словами проходит diarize/match/align.
- [ ] Неверные таймкоды, пустой результат и превышение лимитов отклоняются.
- [ ] Ретрай не вызывает ASR повторно.
- [ ] `export_transcript` пишет только в разрешённую папку.

### 6. Идентичность и экспорт

- [ ] Импорт, диаризация, матчинг и `spk_XXXX` на нескольких встречах.
- [ ] Проверка спикеров, имя, merge/split, отмена матча.
- [ ] Люди, алиасы, объединение и дополнительный голосовой профиль.
- [ ] Экспорт JSON v1 и Markdown RU/EN; схема стабильна.
- [ ] Retention: preview/apply, cleanup, старые встречи не ломаются.

### 7. Обновление и упаковка

- [ ] Установить предыдущую версию и обновиться на кандидат.
- [ ] `latest.json` на пять платформ, `.sig` на месте.
- [ ] `winget install/upgrade` и `brew install/upgrade` на чистых машинах.
- [ ] macOS `codesign --verify --deep --strict`; Windows NSIS ставится.
- [ ] В git нет моделей, бинарников, аудио, БД, ключей и абсолютных путей.

## Вне объёма

- Новые функции и изменение схемы БД, пайплайна или формата экспорта.
- Windows arm64, macOS universal, Linux 32-bit, Flatpak, Snap, AUR.
- GPU, новые ASR-провайдеры, удалённый MCP.
- Платные функции, аккаунты, биллинг, шлюзы и телеметрия.

## Definition of Done

- [ ] Чеклист выше заполнен для всех пяти артефактов; версии, результаты и
      ссылки на артефакты записаны в этот файл.
- [ ] Найденные дефекты исправлены в рамках TASK-023 или явно вынесены в
      отдельные задачи с приоритетом.
- [ ] Ни один блокер не остаётся открытым для v0.1.0.
- [ ] Документация и `CHANGELOG.md` обновлены, коммит с DCO sign-off.
- [ ] `npm run ci` и Rust-проверки зелёные на итоговом коммите.

## Проверка

```bash
npm ci
npm run ci
npm run assets:verify
npm run version:check
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path src-tauri/Cargo.toml --all-targets
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
npm run tauri build -- --no-bundle
```

Ручной чеклист — по разделам выше на каждой платформе.

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md, tasks/TASK-023-final-smoke.md,
tasks/TASK-022b-release-smoke.md, docs/packaging.md и docs/releasing.md.
Выполни TASK-023: финальный smoke релизного кандидата v0.1.0 на Windows x64,
Linux x64/arm64 и macOS arm64/x64.

Проверь не только упаковку, но и продукт: локальный Whisper, API ASR,
MCP read-only и write, идентичность спикеров, экспорт, retention и
автообновление. Заполни чеклист в задаче, зафиксируй версии, артефакты и
найденные дефекты. Блокеры исправляй в рамках задачи или выноси в отдельные
задачи. Не добавляй новые функции, не меняй схему БД, пайплайн и формат
экспорта. Платных функций нет. Реальные аудио, имена, ключи и абсолютные
пути в git не попадают.
```
