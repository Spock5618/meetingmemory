# AGENTS.md — Rust-ядро (`src-tauri/`)

Локальные правила для Rust/Tauri. Корневые правила и карта проекта —
`../AGENTS.md` и `../docs/project-map.md`; ADR — `../docs/adr/`.

## Сборка и проверки

```bash
cargo fmt   --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path src-tauri/Cargo.toml --all-targets
cargo test  --manifest-path src-tauri/Cargo.toml --all-targets
```

- Rust stable, edition 2024 (`rust-toolchain.toml`), форматирование rustfmt.
- Часть audio-тестов требует `ffmpeg`/`ffprobe` в `PATH`.
- Тесты реальных ONNX/Whisper-моделей помечены `#[ignore]`; CI их не
  запускает, инструкция — `../tasks/ROADMAP-STATE.md`.
- Фикстуры — только синтетические: без реальных голосов, имён, email.

## Данные

- SQLite: одно соединение в `Mutex`, `foreign_keys = ON`, WAL, ISO 8601 UTC
  строки времени. Схема встроена в бинарник, версия — `PRAGMA user_version`
  (сейчас 6).
- **Миграции только добавляются**: применённый файл в `migrations/` не
  редактируется. Новая миграция — новое поведение, обратимая совместимость.
- Схема и репозитории не читают часы: время передаёт вызывающий код.
  Сравнение `next_retry_at` — лексикографическое, формат должен быть
  каноническим.
- `speaker_link_history` — append-only (UPDATE/DELETE запрещены триггерами).
  `superseded`-кластеры не используются для выравнивания и экспорта.

## Границы модулей

- `commands/` — тонкий слой: валидация входа, вызов `service`, DTO. Бизнес-
  логика в модулях (`audio`, `asr`, `diarize`, `identity`, `align`, `queue`,
  `retention`, `export`, `settings`, `db`).
- DTO и ошибки не должны раскрывать: абсолютные пути, `audio_path`,
  эмбеддинги, SQL, URL ASR, ключи, пути к моделям. Ошибки — только `{ code }`.
- Секреты — только OS keychain (`settings/secret.rs`); в SQLite, логи и
  `Debug` ключ не попадает.
- Внешние процессы (`ffmpeg`, `ffprobe`, `meetingmemory-whisper`) запускаются
  напрямую, без shell, с таймаутом и отменой.
- Tauri capabilities не расширять произвольно: asset protocol — только
  `$APPDATA/audio/**` и `$APPDATA/voices/**`.

## Зависимости и версии

- `ort` пинится точно (`=2.0.0-rc.15`) с `api-23` и требует ONNX Runtime
  **1.23.x**. Версия ORT дублируется в `packaging/runtime-assets.json`;
  менять их только вместе, `npm run assets:verify` сверяет ABI.
- Runtime-ресурсы (модели, ORT, ffmpeg, whisper) — не в git; staging
  проверяется `npm run assets:verify`.
- Новые крейты — только под задачу; без облачных клиентов в ядре, без
  телеметрии и платных гейтов.

## Пайплайн

- Изменения диаризации/матчинга/выравнивания/формата экспорта — только в
  рамках задачи и с опорой на ADR (`docs/adr/`) и
  `docs/speaker-identity.md`. Менять пороги «по вкусу» нельзя.
- Повторный прогон не должен плодить дубли: `register_diarization`
  идемпотентен, `persist_alignment` заменяет `segments` транзакцией.
- Экспорт — детерминированный: `transcript.json` v1 и `transcript.md` из
  одного снимка, без `exported_at`/`generator` в Markdown.

## Чего не делать

- Не трогать соседний проект `meeting-worker` (read-only эталон).
- Не запускать `git commit/push/merge/rebase/reset` — это делает оркестратор.
- Не использовать `git add -f` и не коммитить аудио, модели, БД, эмбеддинги,
  ключи и абсолютные пути.
