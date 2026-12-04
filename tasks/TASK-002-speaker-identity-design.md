# TASK-002 — DESIGN: спецификация идентичности спикеров

Status: DONE (design)
Type: DESIGN (документы и схемы, не продуктовый код)
Оценка: 1–2 дня
Зависимости: TASK-001 (spike), TASK-001b (фикстуры)
Приоритет: следующий после TASK-001

## Цель

Превратить черновик `docs/speaker-identity.md` в спецификацию v1, по которой
можно писать код: однозначные правила матчинга, модель данных, формат
экспорта и контракт слоя `core/identity`.

Задача — только проектирование. Скаффолд, Rust-пайплайн, UI и ASR — не здесь.

## Вход

- `docs/speaker-identity.md` — черновик после spike.
- `docs/adr/0001-speaker-stack.md` — решение по стеку, лицензии, ограничения.
- `spike/RESULTS.md` — замеры, часть 2 — фикстуры.
- `tasks/TASK-001-speaker-identity-spike.md` — что уже проверено.
- `PROJECT.md` — продукт, схемы, roadmap.

## Уже решено (не пересматривать без причины)

- Стек: ONNX in-process (pyannote-segmentation-3.0 + WeSpeaker), Python
  sidecar — только fallback. Лицензии совместимы с AGPL при атрибуции.
- Порог матчинга: `score ≥ 0.80` и `margin ≥ 0.10` → auto.
- Авто-матч только для профилей с ≥ 120 с чистой речи; 30–120 с —
  `needs_review`; < 30 с профиль не создаётся.
- `spk_XXXX` — глобальный ID человека; профиль ≠ человек; история связей
  только дописывается.
- Экспорт v0.1: `transcript.json` + детерминированный `transcript.md`.
- Эталон идентичности — ручные назначения в `meeting-worker`; повторная
  разметка не требуется.

## Объём работ

### 1. Спецификация v1 (`docs/speaker-identity.md`)

- Закрыть открытые вопросы §11:
  - перекрывающаяся речь: как назначать текст, если говорят двое;
  - хранение сегментных эмбеддингов для пересчёта при смене модели;
  - поведение `needs_review` и top-3 в UI;
  - совместимость с `transcript.json` из `meeting-worker`;
  - оценка числа спикеров без oracle-K на 3–6 участниках.
- Полная таблица состояний `meeting_speakers.status`: что видит пользователь,
  что попадает в экспорт, как отменяется.
- Правила merge/split/unmatch/merge people с инвариантами и историей.
- Сценарий миграции при смене модели эмбеддингов, включая случай, когда
  аудио уже удалено retention'ом.

### 2. JSON Schema (`docs/schemas/`)

- `transcript.schema.json` — экспорт встречи v1.
- `registry.schema.json` — люди, профили, кластеры встреч, история связей.
- `meeting.schema.json` — только если появится отдельный артефакт встречи.
- Схемы должны быть пригодны для генерации zod-схем в `src/core/schemas/`.

### 3. Контракт `core/identity`

Чистые функции без Tauri и без БД — вход/выход на структурах из схем:

- `matchCluster(cluster, profiles, settings) -> MatchResult`
- `mergeClusters(clusters) -> Cluster`
- `splitCluster(cluster, ranges) -> Cluster[]`
- `unmatch(link) -> LinkPatch`
- `mergePeople(source, target) -> PeoplePatch`

Для каждой: сигнатура, инварианты, ошибки, что пишется в историю.

### 4. Документы проекта

- `PROJECT.md`: закрыть вопросы 12.2 (бандл моделей) и 12.4 (порог) —
  зафиксировать текущее состояние; 12.1 уже закрыт.
- `PROJECT.md`: при необходимости уточнить таблицу `transcript.json` под v1.
- `AGENTS.md`: обновить «Текущую задачу».

## Вне объёма

- Скаффолд Tauri/React, Rust-код, SQLite-миграции.
- ASR-провайдер и его настройки.
- Калибровка на новых встречах и Windows/macOS.
- Изменение spike-кода, кроме исправления фактических ошибок в документах.

## Definition of Done

- [x] `docs/speaker-identity.md` помечен как v1, открытых вопросов без
      решения не осталось (либо явно помечены как отложенные с условием).
- [x] JSON Schema в `docs/schemas/` валидируют обновлённые примеры
      (`docs/schemas/examples/transcript.example.json`,
      `docs/schemas/examples/registry.example.json`); пример из `spike/`
      остаётся историческим артефактом.
- [x] Контракт `core/identity` описан сигнатурами и инвариантами
      (`docs/core-identity.md`).
- [x] Состояния `status` и экспорт согласованы между спецификацией и схемами.
- [x] `PROJECT.md` и `AGENTS.md` обновлены.
- [x] Никакого продуктового кода и реальных данных в изменениях.

## Результат

Выполнено: 2026-12-04.

### Артефакты

- `docs/speaker-identity.md` — спецификация v1: сущности и ID, модель данных,
  допуск по речи/качеству, матрица матчинга, полная таблица статусов,
  merge/split/unmatch/merge people, миграция модели, перекрытия, число
  спикеров без oracle-K, UI `needs_review`, совместимость с `meeting-worker`,
  экспорт, приватность, отложенные вопросы.
- `docs/core-identity.md` — контракт `core/identity`: типы, сигнатуры,
  алгоритмы, инварианты, коды ошибок, правила истории, приёмка.
- `docs/schemas/transcript.schema.json`, `docs/schemas/registry.schema.json` —
  JSON Schema draft 2020-12. `meeting.schema.json` не создавался: отдельного
  артефакта встречи в v1 нет, метаданные живут в реестре и экспорте.
- `docs/schemas/examples/*.json` — синтетические примеры, проходят валидацию.
- `docs/schemas/README.md` — назначение схем, инварианты вне JSON Schema,
  команды проверки, генерация zod.
- `PROJECT.md`, `AGENTS.md` — решения и текущая задача.

### Ключевые решения

- Порог v1: `score ≥ 0.80`, `margin ≥ 0.10`; авто только для кластеров и
  профилей `≥ 120 с` и `quality ≥ 0.60`; `30–120 с` — `needs_review`;
  `< 30 с` профиль не создаётся.
- Статусы: `auto` / `confirmed` / `new` / `needs_review` / `unknown` /
  `rejected` / `superseded`; `link_source` отделяет машинные решения от
  пользовательских.
- Сегментные эмбеддинги не хранятся; split требует аудио. При смене модели
  профили `stale`, авто-новые люди блокируются до завершения миграции.
- Перекрытия: каждое слово — одному говорящему по максимальному пересечению;
  multi-speaker сегменты — v0.2.
- `transcript.json` v1 сохраняет `person_id` и `meeting.date` как устаревшие
  псевдонимы для совместимости с `meeting-worker`.

### Проверка

```bash
python3 -m jsonschema -i docs/schemas/examples/transcript.example.json \
  docs/schemas/transcript.schema.json
python3 -m jsonschema -i docs/schemas/examples/registry.example.json \
  docs/schemas/registry.schema.json
```
