# JSON Schema — идентичность спикеров v2

Схемы описывают два внешних контракта MeetingMemory:

| Файл | Что описывает | Кто использует |
|---|---|---|
| `transcript.schema.json` | экспорт одной встречи (`transcript.json`) | агенты пользователя, внешние инструменты, Markdown-рендер |
| `registry.schema.json` | локальный реестр: люди, профили, кластеры встреч, история связей | Rust-модуль `src-tauri/src/identity/`, SQLite-репозитории, backup/export, UI |

`meeting.schema.json` в v1 **не нужен**: отдельного артефакта встречи нет.
Метаданные встречи живут в `registry.meetings` и в `transcript.meeting`, а
сегменты — только в `transcript.segments`. Если появится отдельный
промежуточный артефакт (например, `diarization.json`), схема будет добавлена
отдельной задачей.

## Примеры

- `examples/transcript.example.json` — вымышленная встреча, все основные
  статусы (`auto`, `needs_review`, `unknown`).
- `examples/registry.example.json` — синтетический реестр: несколько человек,
  новые и отклонённые профили, `stale`-профиль, `confirmed`, `new`,
  `rejected`, `superseded`, история слияния людей и миграции модели.

`spike/examples/identity-example.json` — исторический формат spike; схема v1
его не валидирует и не импортирует. Актуальные примеры — только в
`docs/schemas/examples/`.

**Важно:** векторы в примерах усечены до 8 чисел, чтобы файл читался глазами.
В реальном реестре `dim` равен 192/256/512 (в зависимости от модели), а длина
`embedding` совпадает с `dim`. Схема проверяет форму, но не биометрическую
корректность и не конкретную размерность модели.

## Проверка

Схемы — JSON Schema draft 2020-12. Проверка примеров:

```bash
python3 -m jsonschema \
  -i docs/schemas/examples/transcript.example.json \
  docs/schemas/transcript.schema.json

python3 -m jsonschema \
  -i docs/schemas/examples/registry.example.json \
  docs/schemas/registry.schema.json
```

`python3 -m jsonschema` выводит deprecation warning; вместо него удобнее
`check-jsonschema`. CI сейчас схемы не валидирует — это ручная проверка:

```bash
pip install check-jsonschema
check-jsonschema --schemafile docs/schemas/transcript.schema.json \
  docs/schemas/examples/transcript.example.json
check-jsonschema --schemafile docs/schemas/registry.schema.json \
  docs/schemas/examples/registry.example.json
```

## Инварианты вне JSON Schema

JSON Schema не умеет сравнивать поля между собой и проверять ссылочную
целостность. Эти правила обязательны и проверяются в Rust-модуле
`src-tauri/src/identity/` и репозиториях `src-tauri/src/db/` (а для
`transcript.json` — в тестах экспорта):

1. `transcript.speakers[].local_label` уникален внутри файла.
2. `transcript.segments[].speakers[]` содержит только активных спикеров
   интервала; `overlap = speakers.length > 1`.
3. `segments[].speakers[]` содержит назначенного Человека (`suggested =
   false`) или лучшего кандидата (`suggested = true`). `similarity` — косинус,
   не вероятность. Если сходство ниже `score_review`, ставится
   `below_threshold = true`, а Markdown/UI добавляют «ниже порога, может быть
   ошибочно». `Не определён` остаётся только когда кандидата нет совсем.
4. `status = "unintelligible"` только при пустом `text`; Markdown тогда не
   печатает текст.
5. `segment.end_ms > segment.start_ms`; слова лежат внутри сегмента.
6. `embedding.length == dim`; вектор L2-нормализован; значения конечны.
7. `registry.profiles[].person_id` и `registry.meetings[].local_speakers[].person_id`
   ссылаются на существующего человека; `profile_id`, `candidates[]`,
   `superseded_by[]` — на существующие профили/кластеры.
8. `active_model` задаёт модель и версию, с которой работают новые встречи.
   Активный профиль обязан совпадать с ней по `model`/`model_version`/`dim`;
   профили других версий имеют `status = "stale"`.
9. Все ID в реестре уникальны; `counters.next_*` больше максимального
   использованного номера; ID не переиспользуются.
10. `history[].id` уникальны и возрастают; история только дописывается,
   записи не изменяются и не удаляются.
11. `people[].merged_into` не образует циклов; у слитого человека не остаётся
    профилей, его кластеры переназначены целевому человеку.
12. У человека не больше `settings.max_profiles_per_person` активных профилей.
13. `registry.meetings[].local_speakers[].meeting_id` совпадает с `id` встречи;
    `local_label` уникален внутри встречи.
14. `quality` — средняя косинусная согласованность сегментов с центроидом;
    это всегда число `[0, 1]` и у профиля, и у кластера.
15. `confidence`, `runner_up`, `margin` — косинусы; `margin = confidence -
    runner_up`, если второй человек есть, иначе `null`.
16. Статусы и экспорт согласованы: `auto`/`confirmed`/`new` имеют `id`,
    `needs_review`/`unknown`/`rejected` — `id = null`; `superseded` не
    попадает в экспорт.

Пункты 1–5 и 16 для `transcript.json` проверяются Rust-тестами модуля
`src-tauri/src/export/` (`cargo test`): `id = person_id`, уникальность и
формат `local_label`, существование метки реплики в `speakers[]`, границы
слов и отсутствие `superseded`. Схема проверяет форму; ссылочная целостность —
эти тесты.

## Генерация zod-схем — не реализована

Исходный план TASK-004 предполагал перенести схемы в `src/core/schemas/`
через `json-schema-to-zod` (или `json-schema-to-typescript` для типов) и
добавить `superRefine` для пунктов 1–15. По ADR 0002 идентичность живёт в
Rust, поэтому `src/core/` остаётся зарезервированным каталогом без кода:
источник истины — JSON Schema здесь и Rust-типы/тесты, а не zod.

Если генерация понадобится (например, для внешних TypeScript-потребителей
экспорта), её нужно оформить отдельной задачей и не превращать `src/core` во
вторую реализацию инвариантов. Схемы намеренно не используют внешние `$ref`,
чтобы генератор не тянул сеть и дополнительные файлы.
