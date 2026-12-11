# TASK-022c — IMPL: локальный Whisper и менеджер моделей

Status: DONE — merge `0275e5d`, ручная проверка пройдена.
Type: IMPL (offline ASR; пайплайн диаризации, матчинга и экспорта не меняется)
Dependencies: TASK-008 (импорт/нормализация), TASK-009 (ASR-адаптер),
TASK-010 (диаризация), TASK-011 (матчинг), TASK-020 (настройки/модели),
TASK-022 (runtime assets)
Priority: следующий; затем TASK-022d, TASK-022e, TASK-022f, TASK-023,
TASK-024

## Цель

Дать офлайн-ASR по умолчанию: движок whisper.cpp входит в приложение, модели
скачиваются по выбору пользователя, проверяются по SHA-256 и активируются в
настройках. Внешний ASR и API остаются доступны, но локальный режим не требует
сервера и интернета после загрузки модели.

Пайплайн `transcribe -> diarize -> matching -> align` и формат экспорта не
меняются: локальный ASR — ещё одна реализация `PipelineExecutor::transcribe`.

## Решения

- Движок — whisper.cpp (MIT). **Выбор зафиксирован в ADR 0013:
  `externalBin` whisper-cli 1.9.6**, статическая сборка из pinned source по
  образцу ffmpeg. Причина: `whisper-rs` 0.16 вендорит whisper.cpp 1.8.3, где
  теряются паузы и таймкоды слов съезжают на 1–2 с; FFI с 1.9.6 работает
  только через форк sys-крейта (`docs/adr/0013-local-asr-engine.md`).
- CPU-only. GPU/Metal/Vulkan/CUDA — вне задачи.
- Word timestamps: token timestamps → words; проверить точность на русском
  и английском. Без word timestamps alignment деградирует до сегментов.
  Ведущая тишина компенсируется offset'ом первого не-тихого сэмпла до
  выравнивания.
- Модели — ggml q5/q8 из pinned URL с SHA-256 и лицензией MIT: tiny, base,
  small, medium, large-v3-turbo, large-v3. Рекомендуемая по умолчанию —
  `small` (~190 МБ q5). Модели **не бандлятся** и не скачиваются скрыто.
- Хранение — app data `models/asr/<id>.bin`; активная модель — в settings.
- Провенанс — `meetings.asr_provider = local-whisper`,
  `asr_model = <id>`; старые встречи не перезаписываются.

## Объём

1. Каталог ASR-моделей в `packaging/runtime-assets.json`: id, имя, URL,
   SHA-256, размер, лицензия, язык, ориентировочные RAM/скорость.
2. Rust: `LocalAsrClient` реализует `PipelineExecutor::transcribe`; модель
   загружается из app data, ошибки типизированы. Переиспользовать механизм
   загрузки моделей (`.part`, лимиты, редиректы, отмена, атомарное
   переименование), обобщив его при необходимости.
3. UI настроек/моделей: режим «Локальный Whisper», список моделей, размер,
   скачать/удалить, прогресс, отмена, активная модель, статус отсутствия.
4. Онбординг: предложить `small` или настройку API; пропуск не блокирует
   приложение, но обработка без модели даёт понятный статус.
5. Локализованные коды: `asr_model_missing`, `asr_model_corrupt`,
   `asr_model_download_*`, `asr_model_in_progress`. URL, пути и SHA-256 не
   уходят в WebView, логи и ошибки.
6. Тесты: синтетический wav, наличие слов и таймкодов, отсутствие модели,
   hash mismatch, отмена, повтор, интеграция с диаризацией и alignment.
7. Документация: `docs/packaging.md`, `docs/releasing.md`, README EN/RU,
   `CHANGELOG.md`, `THIRD_PARTY_LICENSES.md` (модели Whisper).

## Вне объёма

- GPU-ускорение и не-Whisper локальные движки (GigaAM, T-one, Vosk).
- Автоматическая загрузка моделей, бандлинг моделей в установщик.
- Платные функции, аккаунты, биллинг, шлюзы оплаты.
- Изменение схемы БД, пайплайна и формата экспорта.

## Definition of Done

- [x] Свежая установка: локальный режим, скачивание `small`, обработка
      встречи офлайн без внешнего сервера. Подтверждено пользователем:
      созвон распознан в живом приложении.
- [x] Слова с таймкодами попадают в alignment; диаризация и матчинг работают.
      Подтверждено пользователем на реальной записи (качество кластеров
      вынесено в UX-001).
- [x] Модель можно сменить и удалить; старые встречи сохраняют провенанс.
      Подтверждено скачиванием и активацией `small`.
- [x] Ошибки и статусы локализованы; URL/пути/SHA-256 не утекают.
      Подтверждено на живом приложении.
- [x] `npm run ci`, Rust-тесты, документация, DCO-коммит. Подтверждено:
      403 Rust-тестов, 118 frontend, `npm run ci` и `assets:verify` зелёные,
      документация и ADR обновлены, коммит `2c381f9` с DCO sign-off.

## Проверка

```bash
npm run ci
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
npm run assets:verify
npm run dev:local
# скачать small, импортировать синтетический wav, проверить слова и реплики
```

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md, tasks/TASK-022c-local-whisper.md,
tasks/TASK-009-asr-adapter.md, tasks/TASK-020-onboarding-settings-models.md
и docs/packaging.md. Выполни TASK-022c: добавь локальный Whisper с выбором и
загрузкой моделей. Не меняй схему БД, пайплайн диаризации/матчинга и формат
экспорта. Платных функций нет. Начни с прототипа whisper.cpp/whisper-rs на
синтетическом аудио и зафиксируй выбор движка до основной реализации.
```
