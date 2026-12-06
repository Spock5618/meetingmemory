# TASK-022e — IMPL: MCP read-only

Status: TODO
Type: IMPL (доступ агента пользователя к данным приложения)
Dependencies: TASK-019 (экспорт и схема), TASK-022c/022d (рабочий ASR),
TASK-022f (write-путь, следующий шаг)
Priority: после TASK-022d; затем TASK-022f, TASK-023, TASK-024

## Цель

Дать Codex CLI, Claude Code и другим MCP-клиентам **только чтение** данных
MeetingMemory: встречи, транскрипты, спикеры, поиск. Пользовательская
подписка на агента остаётся внешней; приложение ничего не продаёт и не
проксирует.

## Транспорт

- MVP — stdio-сервер `meetingmemory-mcp`, который открывает SQLite в режиме
  `readonly` и проверяет версию схемы. Приложение может быть запущено или
  закрыто; запись в БД запрещена на уровне соединения.
- Если для конкретного клиента удобнее HTTP — отдельный localhost-транспорт
  с токеном, но не в этом MVP.
- Конфигурация: примеры для `claude mcp add` и `~/.codex/config.toml`.

## Инструменты

- `list_meetings` — фильтры по дате/статусу, пагинация.
- `search_meetings` — поиск по названию, людям, тексту.
- `get_meeting` — метаданные, статус, провенанс ASR/диаризации.
- `get_transcript` — JSON или Markdown, без абсолютных путей.
- `list_people` / `get_person` — имена, алиасы, профили без эмбеддингов.
- `search_transcripts` — поиск по репликам с meeting_id и временем.
- Ресурсы: `meeting://<id>/transcript.json` и `.../transcript.md`.

## Безопасность

- Только локальный stdio, без сетевых слушателей.
- Read-only SQLite; никаких мутаций и запуска заданий.
- Ответы без абсолютных путей, URL и ключей; содержимое не логируется.
- Пользователь явно настраивает MCP-клиент; в документации — предупреждение,
  что агент увидит транскрипты и имена.

## Вне объёма

- Write-инструменты, импорт аудио, запуск обработки, `submit_transcript`.
- Операции со спикерами, merge/split/unmatch.
- Удалённый MCP, OAuth, аккаунты, биллинг, платные функции.

## Definition of Done

- [ ] `meetingmemory-mcp` собирается и запускается как stdio MCP-сервер.
- [ ] Codex CLI и Claude Code подключаются по документации и читают встречи.
- [ ] Поиск, транскрипт JSON/MD и люди работают без запущенного UI.
- [ ] SQLite открыт read-only; запись и произвольные пути невозможны.
- [ ] `npm run ci`, Rust-тесты, документация, DCO-коммит.

## Проверка

```bash
npm run ci
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
cargo build --manifest-path src-tauri/Cargo.toml --bin meetingmemory-mcp
# подключить сервер в Claude Code/Codex CLI и выполнить list_meetings,
# get_transcript, search_transcripts
```

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md, tasks/TASK-022e-mcp-read-only.md,
tasks/TASK-019-export-json-markdown.md и src-tauri/src/db. Сделай read-only
MCP-сервер meetingmemory-mcp (stdio) для встреч, транскриптов и людей.
Не добавляй write-инструменты, не меняй схему БД и пайплайн. Платных функций
нет.
```
