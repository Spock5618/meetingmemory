# TASK-024 — RELEASE: v0.1.0

Status: TODO
Type: RELEASE (публикация v0.1.0; без новых функций)
Dependencies: TASK-023 (smoke пройден), TASK-022b, TASK-021
Priority: последняя

## Цель

Опубликовать v0.1.0: финальная версия, `CHANGELOG.md`, тег, draft-релиз,
проверка артефактов, публикация, winget/Homebrew и проверка обновления.

## Исходное состояние

- Версия `0.1.0` уже стоит в `package.json`, `src-tauri/Cargo.toml` и
  `src-tauri/tauri.conf.json`. Проверить `npm run version:check`; менять
  только при расхождении.
- Релизный workflow создаёт draft и артефакты для пяти платформ.
- TASK-023 подтвердил продукт на чистых машинах.

## Объём

### 1. Версия и changelog

- [ ] `npm run version:check` показывает `0.1.0` и совпадение трёх файлов.
- [ ] `CHANGELOG.md`: `Unreleased` → `[0.1.0] - YYYY-MM-DD`; перечислены
      пользовательские изменения TASK-022c–022f, TASK-023 и исправления.
- [ ] README EN/RU: заменить «plans to include» на фактическое состояние
      v0.1.0 и ограничения.
- [ ] `PROJECT.md` и `AGENTS.md`: статусы задач и текущая задача.
- [ ] `npm run ci`, Rust-проверки, `assets:verify` и `version:check` зелёные.

### 2. Коммит и тег

- [ ] Коммит с DCO sign-off.
- [ ] Тег `v0.1.0` с сообщением; push тега только после подтверждения.
- [ ] Тег указывает на итоговый коммит, версия совпадает.

### 3. Release workflow

- [ ] `verify` и все `publish` jobs зелёные.
- [ ] В draft есть пять артефактов, `.sig`, `latest.json` и пять
      relink-архивов.
- [ ] `verify-release` и `check-release --relink` проходят.
- [ ] winget-манифесты и Homebrew cask сгенерированы из реальных артефактов.
- [ ] В активах нет секретов, ключей, аудио, БД и абсолютных путей.

### 4. Публикация

- [ ] Установить draft-артефакт на чистую машину, проверить версию и запуск.
- [ ] Опубликовать draft.
- [ ] `releases/latest/download/latest.json` доступен и указывает на `0.1.0`.
- [ ] `winget validate/install/upgrade` и `brew audit/install/upgrade` проходят.
- [ ] Обновление с предыдущей версии на Windows, macOS и Linux AppImage
      проверено.

### 5. После релиза

- [ ] Отметить задачи `DONE` в `tasks/ROADMAP-STATE.md`, `AGENTS.md` и
      `PROJECT.md`.
- [ ] Записать known issues и ссылку на релиз.
- [ ] При необходимости выпустить advisory или патч; не переиспользовать тег.

## Вне объёма

- Новые функции и платформы.
- Beta/nightly-каналы и staged rollout.
- Платные функции, аккаунты, биллинг, шлюзы и телеметрия.
- Изменение схемы БД, пайплайна и формата экспорта.

## Definition of Done

- [ ] v0.1.0 опубликован, артефакты и подписи на месте.
- [ ] `latest.json` доступен и корректен.
- [ ] Обновление с предыдущей версии работает на целевых платформах.
- [ ] winget и Homebrew опубликованы или PR подготовлены.
- [ ] Документация и `CHANGELOG.md` соответствуют релизу.
- [ ] В git и активах нет секретов, PII, аудио, БД, моделей и абсолютных
      путей.

## Проверка

```bash
npm run ci
npm run assets:verify
npm run version:check
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path src-tauri/Cargo.toml --all-targets
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
node scripts/check-release.mjs --release-dir <draft-assets> --relink
git status --short
git diff --check
```

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md, tasks/TASK-024-release-v0.1.0.md,
tasks/TASK-023-final-smoke.md и docs/releasing.md. Выполни TASK-024:
подготовь и опубликуй v0.1.0.

Проверь версию 0.1.0 в package.json, Cargo.toml и tauri.conf.json,
обнови CHANGELOG и README EN/RU, прогони полный CI и Rust-проверки.
Сделай DCO-коммит и тег v0.1.0; push тега и публикацию draft выполняй
только после явного подтверждения. Проверь пять артефактов, .sig,
latest.json, relink-архивы, winget/Homebrew и обновление с предыдущей
версии. Платных функций нет. Секреты, ключи, аудио, БД, модели и
абсолютные пути в git и релиз не попадают.
```
