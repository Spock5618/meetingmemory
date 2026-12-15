# UX-023 — подтверждения действий через модальное окно

Status: DONE — реализовано 2026-12-15, автопроверки зелёные; влито в `main` по
команде пользователя (merge `2a9d0f9`), отдельная ручная проверка не
проводилась.
Type: UX/IMPL (UI, i18n, тесты, документация; Rust-команды, DTO, схема БД и
формат экспорта не меняются)
Оценка: 0.5–1 день
Приоритет: P2
Зависимости: нет
Связано: UX-009/UX-016 (удаление встречи), UX-002 (применение имени),
UX-012 (пересчёт retention), UX-018 (Справочник голосов), UX-022 (тосты —
сообщения о результате уже отделены от подтверждений)

## Проблема / Цель

Подтверждения опасных действий в приложении сделаны разнобойно:

- часть — модальные overlay-диалоги (`fixed inset-0 z-50 ...` +
  `role="dialog"`): `DeleteMeetingDialog`, `ReprocessMeetingDialog`,
  `MergeSpeakersDialog`, `SplitSpeakerDialog`, `UnmatchSpeakerDialog`,
  `ApplyNameDialog`, `RecalculateRetentionDialog`; каждый со своей вёрсткой
  backdrop'а и панели;
- часть — inline-блоки прямо на странице: удаление человека
  (`src/features/people/DeletePersonDialog.tsx:20-35`, текст `people.deleteHint`
  в `src/i18n/locales/ru.json:178-179`), слияние людей
  (`src/features/people/MergePersonDialog.tsx:43-110` — `role="dialog"` есть,
  но overlay нет, рендерится inline в `src/features/people/PersonDetail.tsx:317-326`),
  миграция модели эмбеддингов
  (`src/features/settings/ModelsSection.tsx:447-489`, `preview && confirming`,
  чекбокс `archiveMissingAudio`), лицензия перед скачиванием модели
  (`ModelsSection.tsx:198-235`, `download.phase === "confirm"`), скачивание
  локальной ASR-модели (`src/features/settings/LocalWhisperSection.tsx:215-242`),
  удаление ASR-модели (`LocalWhisperSection.tsx:400-424`, кнопки «Удалить
  файл?» / отмена вместо кнопки удаления), установка обновления при активной
  работе (`src/features/updates/UpdateBanner.tsx:123-150`, `role="alert"` +
  `confirming`) и то же в настройках
  (`src/features/updates/UpdaterSection.tsx:116-140`);
- удаление API-ключа вообще без подтверждения: кнопка «Удалить ключ»
  (`src/features/settings/AsrForm.tsx:490-498`, `clearKey` → `clearApiKey`)
  сразу вызывает `clearAsrApiKey`.

Нативных `window.confirm`/`alert` в `src/` нет (`ModelsSection.tsx:477` —
локальная функция `confirm`, не нативная), так что проблема — не в нативных
диалогах, а в несогласованном inline-подтверждении и одном действии без
подтверждения.

Цель: единый модальный примитив подтверждения для всех опасных действий —
одинаковое поведение (backdrop, Escape, busy), единый визуальный стиль,
подтверждение удаления ключа там, где его не было.

## Зафиксированные решения

Зафиксировано 2026-12-15 при оформлении задачи по запросу пользователя:

- **Общий примитив.** Новый React-компонент `src/components/ui/modal.tsx` без
  новых зависимостей: тёмный backdrop `fixed inset-0 z-50 ... bg-black/40`,
  центрированная панель `max-w-lg rounded-xl border bg-background p-5
  shadow-xl`, `role="dialog"`, `aria-modal="true"`,
  `aria-labelledby`/`aria-label`. Закрытие по Escape **только когда `!busy`**;
  по клику на backdrop окно НЕ закрывается. Существующий визуальный стиль
  overlay-диалогов сохранить — примитив повторяет его, не изобретает новый.
- **Все диалоги подтверждения переводятся на примитив**: уже overlay-ные
  `DeleteMeetingDialog`, `ReprocessMeetingDialog`, `MergeSpeakersDialog`,
  `SplitSpeakerDialog`, `UnmatchSpeakerDialog`, `ApplyNameDialog`,
  `RecalculateRetentionDialog` и оба диалога «Справочника голосов»
  (`DeletePersonDialog`, `MergePersonDialog`), плюс новые модальные
  подтверждения (ниже). У `ApplyNameDialog` и `RecalculateRetentionDialog`
  сценарии и тексты не пересматриваются — только переезд вёрстки на примитив
  ради единого поведения. `Onboarding` — не подтверждение, вне объёма.
- **Все 8 мест с inline-подтверждением заменяются модальными окнами**,
  inline-блоки удаляются полностью:
  1. `DeletePersonDialog.tsx:20-35` — удаление человека;
  2. `MergePersonDialog.tsx:43-110` — слияние людей;
  3. `ModelsSection.tsx:447-489` — миграция модели эмбеддингов (чекбокс
     `archiveMissingAudio` остаётся внутри модалки);
  4. `ModelsSection.tsx:198-235` — лицензия перед скачиванием модели
     (`download.phase === "confirm"`);
  5. `LocalWhisperSection.tsx:215-242` — скачивание локальной ASR-модели
     (`download.phase === "confirm"`);
  6. `LocalWhisperSection.tsx:400-424` — удаление ASR-модели;
  7. `UpdateBanner.tsx:123-150` — установка обновления при активной работе;
  8. `UpdaterSection.tsx:116-140` — то же в настройках.
  Тексты/ключи существующих подтверждений **не менять**; логика действий,
  busy-состояния и закрытие только при успехе (где было) сохраняются.
- **`AsrForm` — добавить модальное подтверждение удаления ключа**: новые ключи
  RU/EN (`settings.asr.clearKeyTitle`, `clearKeyHint`, `clearKeyConfirm`,
  переиспользовать `actions.cancel`); по подтверждению вызывается
  `clearAsrApiKey`.
- **Границы:** Rust, команды, DTO, БД, формат экспорта не меняются; без новых
  npm-зависимостей; без нативных confirm/alert; `meeting-worker` не трогать;
  фикстуры только синтетические; платных функций нет.
- **Объём задачи:** `tasks/UX-023-confirm-modal.md`, приоритет P2, статус
  `NEW`, строка в `tasks/UX-000-feedback-log.md` и `tasks/ROADMAP-STATE.md`.

## Объём работ

- **Примитив:** `src/components/ui/modal.tsx` — backdrop + панель, роли
  `dialog`/`aria-modal`, `aria-labelledby`, Escape при `!busy`, без закрытия
  по backdrop'у; без новых зависимостей.
- **Встречи и Справочник голосов:** перевести `DeleteMeetingDialog`,
  `ReprocessMeetingDialog`, `MergeSpeakersDialog`, `SplitSpeakerDialog`,
  `UnmatchSpeakerDialog`, `ApplyNameDialog`, `RecalculateRetentionDialog` на
  примитив; `DeletePersonDialog` и `MergePersonDialog` сделать модальными
  (inline-рендер в `PersonDetail.tsx:317-326` убрать).
- **Настройки:** `ModelsSection.tsx` (миграция эмбеддингов, лицензия при
  скачивании), `LocalWhisperSection.tsx` (скачивание и удаление ASR-модели),
  `AsrForm.tsx` (новое подтверждение удаления ключа) — inline-блоки удалить,
  подтверждения показать модалками.
- **Обновления:** `UpdateBanner.tsx` и `UpdaterSection.tsx` — подтверждение
  установки при активной работе перенести в модалку, `role="alert"`-inline
  убрать.
- **i18n:** новые ключи `settings.asr.clearKeyTitle`, `clearKeyHint`,
  `clearKeyConfirm` в `ru.json`/`en.json`; проверить синхронность
  (`npm run i18n:check`).
- **Тесты (Vitest + Testing Library, `invoke` мокается):** на каждое модальное
  подтверждение — открытие, подтверждение вызывает действие, отмена/Escape не
  вызывает, busy блокирует закрытие; тесты People/Meetings/Settings/Updates,
  где сейчас ищутся inline-элементы, поправить.
- **Документация:** `docs/project-map.md` (новый примитив), `CHANGELOG.md`
  (`Unreleased`), при необходимости `src/AGENTS.md` — не переписывать
  исторические задачи/ADR.
- Схема БД, команды, DTO, формат экспорта и Rust не меняются.

## Вне объёма

- Тосты и статусные сообщения (это UX-022, отдельная тема).
- Подтверждение отмены скачивания.
- Сброс формы настроек без сохранения (подтверждение не добавляется).
- Экспорт.
- Перевод `Onboarding.tsx` на новый примитив: это не подтверждение действия.
- Изменения Rust, `meeting-worker`, миграций, команд, DTO и формата экспорта.
- Новые npm-зависимости и focus-trap-библиотеки.
- Платные функции.

## Definition of Done

- [x] `src/components/ui/modal.tsx` без новых зависимостей: backdrop
  `bg-black/40`, панель `max-w-lg rounded-xl border bg-background p-5
  shadow-xl`, `role="dialog"`, `aria-modal="true"`, `aria-labelledby`,
  Escape только при `!busy`, backdrop не закрывает.
- [x] Все 8 мест с inline-подтверждением заменены модальными окнами,
  inline-блоки удалены; тексты/ключи и логика действий/busy сохранены.
- [x] Все существующие overlay-диалоги подтверждения переведены на примитив.
- [x] Удаление API-ключа в `AsrForm` показывается модальным подтверждением;
  по подтверждению вызывается `clearAsrApiKey`; новые ключи RU/EN синхронны,
  `npm run i18n:check` зелёный.
- [x] Тесты на каждое модальное подтверждение зелёные (открытие, подтверждение
  вызывает действие, отмена/Escape не вызывает, busy блокирует).
- [x] `npm run ci` зелёный; Rust-набор без изменений зелёный.
- [x] Документация (`docs/project-map.md`, `CHANGELOG.md`) обновлена.
- [x] Ручная проверка — не проводилась отдельно: влито по команде пользователя
      (merge `2a9d0f9`).
- [x] DCO-коммит (`git commit -s`).

## Проверка

```bash
npm run ci
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
```

Ручная проверка (`npm run dev:local`):

1. Встречи: удалить встречу и переобработать — диалоги выглядят как раньше
   (тот же стиль), backdrop затемняет, Escape закрывает, клик по backdrop —
   нет; во время busy Escape не закрывает.
2. Карточка встречи: MergeSpeakers / SplitSpeaker / UnmatchSpeaker — диалоги
   на новом примитиве, поведение прежнее.
3. Справочник голосов: удалить Человека и слить людей — подтверждение больше
   не inline-карточка, а модальное окно; отмена и Escape не вызывают действие;
   при открытой карточке окно закрывается только при успехе.
4. Применить имя (ApplyNameDialog) и пересчёт retention — окно на примитиве,
   поведение прежнее.
5. Настройки → модели: смена активной модели эмбеддингов с
   `archiveMissingAudio` — чекбокс внутри модалки, подтверждение/отмена
   работают; скачивание модели — лицензия в модалке перед скачиванием.
6. Настройки → Whisper: скачивание и удаление ASR-модели — подтверждение в
   модалке; кнопка «Удалить файл?» не заменяет кнопку удаления inline.
7. Настройки → ASR: «Удалить ключ» открывает модальное подтверждение;
   «Отмена»/Escape ключ не стирают; подтверждение вызывает `clearAsrApiKey`.
8. Обновления: при активной работе установка показывает подтверждение в
   модалке и в баннере, и в настройках; отмена не запускает установку.
9. Светлая/тёмная тема, RU/EN: панель и backdrop читаемы в обеих темах.

## Риски

- **Регрессия поведения диалогов:** у существующих overlay-диалогов свои
  детали (закрытие при успехе, error-состояния в `PersonDetail`) — при
  переезде на примитив легко потерять «закрытие только при успехе» и
  busy-блокировку; проверить тестами и вручную по каждому месту.
- **Многофазные состояния** (`preview && confirming`,
  `download.phase === "confirm"`): модалка должна открываться по той же фазе
  и не ломать переходы скачивания/миграции.
- **Тесты экранов:** тесты People/Meetings/Settings/Updates ищут inline-тексты и
  кнопки; после перевода на модалку селекторы устареют — обновить в этой же
  задаче.
- **Доступность:** один `role="dialog"` на окно, не дублировать `aria-modal`;
  Escape при busy должен быть действительно заблокирован.
- Откат: revert коммита; Rust, схема и формат экспорта не затронуты.

## Prompt для нового чата

```text
Прочитай AGENTS.md, src/AGENTS.md, docs/project-map.md, GLOSSARY.md,
tasks/UX-023-confirm-modal.md, tasks/ROADMAP-STATE.md,
src/features/people/{PersonDetail.tsx,DeletePersonDialog.tsx,MergePersonDialog.tsx},
src/features/meetings/{DeleteMeetingDialog.tsx,ReprocessMeetingDialog.tsx},
src/features/settings/{ModelsSection.tsx,LocalWhisperSection.tsx,AsrForm.tsx},
src/features/updates/{UpdateBanner.tsx,UpdaterSection.tsx},
src/i18n/locales/{ru,en}.json.
Сделай общий React-примитив src/components/ui/modal.tsx без новых зависимостей
(backdrop fixed inset-0 z-50 bg-black/40, панель max-w-lg rounded-xl border
bg-background p-5 shadow-xl, role="dialog", aria-modal="true",
aria-labelledby, Escape только при !busy, backdrop не закрывает) и переведи на
него все диалоги подтверждения: существующие overlay-диалоги
(DeleteMeetingDialog, ReprocessMeetingDialog, MergeSpeakersDialog,
SplitSpeakerDialog, UnmatchSpeakerDialog, ApplyNameDialog,
RecalculateRetentionDialog), DeletePersonDialog и MergePersonDialog (убрать
inline-рендер), а также 8 inline-подтверждений (миграция эмбеддингов и
лицензия в ModelsSection, скачивание и удаление ASR-модели в
LocalWhisperSection, установка обновления при активной работе в UpdateBanner
и UpdaterSection); тексты/ключи существующих подтверждений не менять, логику
действий и busy-состояния сохранить. Для AsrForm добавь модальное подтверждение
удаления ключа с новыми ключами settings.asr.clearKeyTitle/clearKeyHint/
clearKeyConfirm (RU/EN), переиспользуя actions.cancel. Не менять Rust, команды,
DTO, схему БД и формат экспорта, meeting-worker не трогать, без новых
зависимостей, без нативных confirm/alert и платных функций, фикстуры только
синтетические. Проверки: npm run ci и Rust-набор.
```

## Handoff

Заполняется, если чат переполняется или работа передаётся другому агенту:

- сделано и чем подтверждено;
- где остановились (файл:строка, ветка, коммит);
- следующий конкретный шаг;
- известные красные проверки и их причина.