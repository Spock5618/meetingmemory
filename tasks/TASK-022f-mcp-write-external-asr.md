# TASK-022f — IMPL: MCP write и внешний ASR

Status: TODO
Type: IMPL (агент импортирует аудио, запускает обработку и присылает
внешний транскрипт)
Dependencies: TASK-022e (MCP read-only), TASK-009 (ASR-адаптер),
TASK-013 (очередь), TASK-012 (alignment), TASK-019 (экспорт)
Priority: после TASK-022e; затем TASK-023, TASK-024

## Цель

Дать агенту пользователя полный путь: добавить запись, запустить обработку,
при желании распознать её своим инструментом и прислать слова с таймкодами,
получить готовый транскрипт и сохранить его. Диаризация, выравнивание и
сквозная идентичность спикеров остаются локальными.

## Внутренний API

Ввести `ingest_transcript(meeting_id, payload)` — единый вход для внешнего
ASR. MCP, Tauri-команда и будущий импорт из UI вызывают его.

- Миграция v4: `meeting_transcriptions(meeting_id, source, provider, model,
  language, words_json, segments_json, created_at, status)`.
- Job `type = external_transcript`: стадии `Diarizing → Matching → Aligning`,
  шаг `Transcribing` пропускается.
- Сырой транскрипт сохраняется до обработки; ретрай не вызывает ASR повторно.
- Аудио обязательно: диаризация работает по звуку. Если аудио нет — отказ.

## MCP-инструменты

- `import_audio(path)` → `meeting_id` (путь только локальный, лимиты).
- `start_processing(meeting_id)` → `job_id` (ASR приложения: локальный/API).
- `submit_transcript(meeting_id, {provider, model, language, words[],
  segments[]})` → `job_id`.
- `get_job(job_id)` → статус, стадия, прогресс, локализованная ошибка.
- `cancel_job(job_id)`.
- `export_transcript(meeting_id, dir, format)` → путь в разрешённой папке
  или содержимое, если агент сохраняет сам.

## Валидация

- `words[]`: непустой текст, `start_ms`/`end_ms` ≥ 0, `end_ms > start_ms`,
  порядок по времени, в пределах длительности с допуском, опциональная
  `confidence` 0..1.
- `segments[]`: fallback, если слов нет; иначе alignment использует слова.
- Лимиты на количество слов, размер JSON и длительность.
- Пустой результат (нет слов и сегментов) отклоняется.

## UI и безопасность

- Карточка встречи: статус «ожидает транскрипт», провенанс внешнего ASR.
- Импорт JSON из UI — тот же `ingest_transcript`.
- Write-инструменты MCP включаются в настройках; по умолчанию read-only.
- Пути импорта/экспорта ограничены разрешёнными каталогами; без абсолютных
  путей в логах и DTO.
- Платных функций нет.

## Вне объёма

- Внешняя диаризация и внешний matching.
- Операции со спикерами через MCP (assign/rename/merge/split).
- Удалённый MCP, аккаунты, биллинг, шлюзы.

## Definition of Done

- [ ] Агент импортирует аудио, запускает обработку и получает транскрипт.
- [ ] `submit_transcript` с валидными словами проходит диаризацию,
      выравнивание и матчинг; невалидные таймкоды отклоняются.
- [ ] Ретрай использует сохранённый транскрипт и не зовёт ASR повторно.
- [ ] `export_transcript` пишет только в разрешённую папку.
- [ ] Схема БД миграцией v4, старые данные не ломаются.
- [ ] `npm run ci`, Rust-тесты, документация, DCO-коммит.

## Проверка

```bash
npm run ci
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
# агент: import_audio -> submit_transcript -> get_job -> get_transcript
# проверить ретрай, неверные таймкоды, экспорт
```

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md, tasks/TASK-022f-mcp-write-external-asr.md,
tasks/TASK-022e-mcp-read-only.md, tasks/TASK-013-queue-jobs-retries.md и
tasks/TASK-019-export-json-markdown.md. Выполни TASK-022f: добавь MCP write
и внешний ASR через ingest_transcript.

Сделай миграцию v4, job external_transcript, валидацию слов и сегментов,
лимиты и безопасные пути. Write-инструменты MCP по умолчанию выключены.
Ретрай не должен повторно вызывать ASR. Не меняй диаризацию, matching и
формат экспорта. Платных функций нет.
```
