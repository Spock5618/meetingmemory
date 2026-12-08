---
description: Обновить карту проекта docs/project-map.md по текущему коду
---

Проверь актуальность `docs/project-map.md` и, если что-то устарело, обнови
только расхождения — не переписывай документ целиком.

Порядок:

1. Прочитай `docs/project-map.md`, `AGENTS.md`, `src/AGENTS.md`,
   `src-tauri/AGENTS.md`, `tasks/ROADMAP-STATE.md`, `docs/adr/README.md`.
2. Сверь фактическое состояние с документом:
   - версии в `package.json`, `src-tauri/Cargo.toml`, `.nvmrc`,
     `rust-toolchain.toml`, `src-tauri/tauri.conf.json`;
   - список модулей `src-tauri/src/*` и каталогов `src/features/*`;
   - миграции `src-tauri/migrations/` и `PRAGMA user_version`;
   - команды в `package.json`, `.github/workflows/*.yml`;
   - новые/закрытые задачи в `tasks/`, ADR в `docs/adr/`;
   - таблицы и настройки по умолчанию в `src-tauri/src/db/models.rs`,
     `retention/`, `diarize/config.rs`.
3. Исправь только то, что реально разошлось: пути, имена, версии, статусы,
   наличие/отсутствие модулей. Не добавляй непроверенные факты.
4. Проверь, что в документе нет секретов, PII, аудио, эмбеддингов и
   абсолютных путей с именем пользователя.
5. В конце покажи короткий diff-отчёт: что изменено и почему.

Ничего не коммить и не создавай ветки: коммит делает пользователь или
оркестратор.
