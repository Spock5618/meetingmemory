# TASK-012 — IMPL: выравнивание слов по turn'ам

Status: DONE
Type: IMPL (слова/ASR-сегменты → реплики; без UI, команд и очереди)
Оценка: 2–3 дня
Зависимости: TASK-002 (§9 перекрывающейся речи), TASK-007 (`segments`),
TASK-009 (`Transcription`), TASK-010 (`Diarization`/`Turn`),
TASK-011 (зарегистрированные `local_label`)
Приоритет: следующий после TASK-011

## Цель

Добавить Rust-модуль `align`, который:

- назначает каждое слово ASR ровно одному turn'у диаризации по перекрытию
  времени (tie-break из `docs/speaker-identity.md` §9);
- собирает реплики (`AlignedSegment`) с `local_label`, текстом и словами,
  разбивая их по смене говорящего и паузе > 1500 мс;
- поддерживает fallback, когда ASR не вернул слова: тогда единицей
  выравнивания становится целый `AsrSegment` провайдера;
- пишет реплики в `segments` одной транзакцией и заменяет предыдущий
  результат встречи;
- возвращает статистику: сколько единиц назначено, сколько отброшено,
  сколько реплик получилось.

Задача не вызывает ASR и диаризацию, не делает матчинг, не меняет статус
встречи, не добавляет Tauri-команды, UI и очередь.

## Текущее состояние

- TASK-007 выполнен: таблица `segments`, `NewSegment`,
  `SegmentsRepo::replace_for_meeting` (DELETE + INSERT в одной транзакции)
  и `SegmentsRepo::list_by_meeting`; `meeting_speakers.local_label`
  уникален внутри встречи.
- TASK-009 выполнен: `Transcription` содержит `text`, `words`,
  `segments` (`AsrSegment`) и `word_timestamps`; при отсутствии слов
  провайдерские сегменты сохраняются как fallback, слова из них не
  синтезируются.
- TASK-010 выполнен: `Diarization` содержит `turns: Vec<Turn>` с
  каноническими метками (`SPK_00`, `SPK_01`, …, `SPK_UNKNOWN`); turn'ы
  могут перекрываться, `SPK_UNKNOWN` всегда присутствует в кластерах.
- TASK-011 выполнен: все кластеры `Diarization.clusters` записываются в
  `meeting_speakers`, поэтому после матчинга метки turn'ов уже
  зарегистрированы для встречи.
- `src-tauri/src/lib.rs` объявляет `asr`, `audio`, `db`, `diarize`,
  `identity`; модуля `align` и Tauri-команд для него нет.
- `src/core/align/` не существует; выравнивание в v1 идёт в Rust
  (см. решения).
- Реальных аудио, транскриптов, имён, PII и абсолютных путей в git нет.

Перед началом прочитать:

- `AGENTS.md` — правила, команды, безопасность;
- `PROJECT.md` §4–§9 — пайплайн, слои, схемы, roadmap;
- `docs/speaker-identity.md` §2, §6, §9 — сегменты, статусы,
  перекрывающаяся речь;
- `docs/core-identity.md` §8 — контракт `assignWordsToTurns`;
- `docs/schemas/README.md`, `docs/schemas/transcript.schema.json` —
  инварианты `segments` и `words`;
- `tasks/TASK-009-asr-adapter.md`, `tasks/TASK-010-diarization.md`,
  `tasks/TASK-011-embeddings-registry-matching.md`;
- `src-tauri/src/asr/mod.rs`, `src-tauri/src/diarize/mod.rs`,
  `src-tauri/src/db/segments.rs`, `src-tauri/src/db/meeting_speakers.rs`,
  `src-tauri/src/identity/`.

## Зафиксированные решения

- **Реализация — Rust `src-tauri/src/align/`.** Причины те же, что в
  ADR 0002: реплики пишутся в SQLite, выравнивание нужно фоновому
  пайплайну TASK-013, а не только UI. `docs/core-identity.md` §8
  остаётся языко-независимым контрактом; отклонение фиксируется в
  `docs/adr/0003-word-alignment-in-rust.md`. `src/core/align/` не
  создаётся.
- **Источник выбирается по данным, а не по флагу.** Если `words`
  непуст — используется путь слов, а `transcription.segments`
  игнорируются. Если слов нет, но есть `segments` — fallback на
  провайдерские сегменты, даже если `word_timestamps` случайно `true`.
  Если нет ни слов, ни сегментов, но есть текст — ошибка
  `NoTimedContent`: текст без таймингов выровнять нельзя. Пустой текст
  без таймингов даёт пустое выравнивание.
- **Перекрытие и tie-break.** Для слова и turn'а:
  `overlap = max(0, min(word.end, turn.end) - max(word.start, turn.start))`.
  Выбирается turn с максимальным `overlap`; при равенстве — более
  ранний `start_ms`; при полном равенстве — лексикографически меньший
  `local_label`; при полном совпадении — turn с меньшим индексом во
  входном массиве. Перекрывающиеся turn'ы допустимы и не считаются
  ошибкой.
- **Слова без перекрытия.** Если слово не пересекается ни с одним
  turn'ом, оно прикрепляется к ближайшему turn'у, если разрыв
  `gap = max(0, turn.start - word.end, word.start - turn.end)` не больше
  `WORD_SNAP_GAP_MS = 1000`. Это компенсирует расхождение границ ASR и
  VAD и не теряет слова на краях. Если ближайший turn дальше 1000 мс,
  слово отбрасывается и попадает в `stats.dropped_items`; текст в этом
  случае теряется осознанно. 1000 мс — стартовое значение v1, меняется
  только с тестами и отдельным решением.
- **Сборка реплик (путь слов).** Слова идут в порядке `start_ms`
  (вход обязан быть отсортирован). Новая реплика начинается при смене
  `local_label` или при паузе
  `next.start_ms - previous.end_ms > SEGMENT_PAUSE_MS = 1500`.
  Смена turn'а при той же метке реплику **не** разрывает: turn'ы
  диаризации уже склеены по паузе ≤ 0.5 с, а контракт §9 задаёт порог
  1500 мс; иначе правило паузы было бы избыточным. Границы реплики —
  по первому и последнему слову (`start` первого, максимум `end` среди
  слов), без искусственных границ turn'а.
- **Текст реплики** — `word.text.trim()`, склеенные одним пробелом.
  Слова сохраняются в `words` без изменений (включая `confidence`).
  Языко-специфичная склейка без пробелов (CJK) — вне v1.
- **Нулевая длительность.** Если у реплики получилось
  `end_ms <= start_ms` (например, одно слово нулевой длины), ставится
  `end_ms = start_ms + 1`, иначе `segments` нарушит `CHECK
  end_ms > start_ms`.
- **Fallback без слов.** Каждый `AsrSegment` — одна реплика: он
  целиком назначается turn'у по тем же правилам (максимальное
  перекрытие, tie-break, snap ≤ 1000 мс), текст сохраняется, `words =
  []`. Сегменты провайдера не дробятся и не склеиваются между собой.
  Если сегмент перекрывает смену говорящего, он целиком уходит turn'у
  с большим перекрытием — это грубее, но не выдумывает слова и
  тайминги.
- **Валидация входа.** Слова: `start_ms >= 0`, `end_ms >= start_ms`,
  непустой `text`, порядок по `start_ms` неубывающий. ASR-сегменты:
  те же ограничения на диапазон/текст и тот же порядок. Turn'ы:
  `start_ms >= 0`, `end_ms > start_ms`, непустая метка формата
  `[A-Za-z0-9_.:-]{1,32}`, порядок по `start_ms` неубывающий (инвариант
  `meeting_speakers.turns`; перекрытия при этом разрешены). Если во
  входе есть единицы, а turn'ов нет — `NoTurns`. Входные массивы не
  мутируются.
- **Запись в БД.** `persist_alignment(db, meeting_id, &alignment)`:
  1. встреча существует (`MeetingNotFound`);
  2. все различные `local_label` реплик зарегистрированы в
     `meeting_speakers` этой встречи (`UnregisteredLabel`) — порядок
     пайплайна «матчинг → выравнивание» гарантирует это, а проверка
     не даёт экспорту получить висячие ссылки;
  3. `SegmentsRepo::replace_for_meeting` заменяет все реплики встречи
     одной транзакцией; пустое выравнивание очищает старые реплики.
  Повторный вызов идемпотентен. Статус встречи, `jobs` и история не
  меняются — это TASK-013.
- **`Debug` и ошибки не содержат текста.** `AlignedSegment` печатает
  диапазон, метку, длину текста и число слов, но не сам текст;
  `Alignment` печатает статистику. Ошибки не содержат слов, текста,
  путей и PII.
- **Tauri-команды, state, capabilities и frontend не меняются.**
  `pub mod align;` в `lib.rs` достаточно для тестов и TASK-013.
- Новых зависимостей и изменений лицензий нет.

## Объём работ

### 1. Модуль и типы

```
src-tauri/src/align/
  mod.rs       константы, Alignment, AlignedSegment, AlignmentStats,
               AlignmentSource, dispatch align_transcription, redacted Debug
  assign.rs    overlap, tie-break, snap, assign_words_to_turns
  build.rs     слова/ASR-сегменты → AlignedSegment
  persist.rs   persist_alignment
  error.rs     AlignError
  tests.rs     unit/integration тесты
```

Публичный API:

```rust
pub const SEGMENT_PAUSE_MS: i64 = 1_500;
pub const WORD_SNAP_GAP_MS: i64 = 1_000;

pub enum AlignmentSource { Words, AsrSegments, Empty }

pub struct WordAssignment {
    pub word_index: usize,
    pub local_label: String,
}

pub struct AlignedSegment {
    pub start_ms: i64,
    pub end_ms: i64,
    pub local_label: String,
    pub text: String,
    pub words: Vec<Word>,
}

pub struct AlignmentStats {
    pub source: AlignmentSource,
    pub input_items: usize,
    pub assigned_items: usize,
    pub dropped_items: usize,
    pub segments: usize,
}

pub struct Alignment {
    pub segments: Vec<AlignedSegment>,
    pub stats: AlignmentStats,
}

pub fn assign_words_to_turns(
    words: &[Word],
    turns: &[Turn],
) -> AlignResult<Vec<WordAssignment>>;

pub fn align_words(words: &[Word], turns: &[Turn]) -> AlignResult<Alignment>;

pub fn align_asr_segments(
    segments: &[AsrSegment],
    turns: &[Turn],
) -> AlignResult<Alignment>;

pub fn align_transcription(
    transcription: &Transcription,
    diarization: &Diarization,
) -> AlignResult<Alignment>;

pub fn persist_alignment(
    db: &Database,
    meeting_id: &str,
    alignment: &Alignment,
) -> AlignResult<usize>;
```

`assign_words_to_turns` возвращает только назначенные слова (отброшенные
в результат не попадают, но видны в статистике `align_words`).
`align_transcription` использует только `diarization.turns`, кластеры и
эмбеддинги не читает.

Ошибки (`align/error.rs`, `thiserror`):

```rust
pub enum AlignError {
    Db(#[from] DbError),
    MeetingNotFound,
    NoTurns,
    NoTimedContent,
    WordsNotSorted,
    SegmentsNotSorted,
    TurnsNotSorted,
    InvalidWord(usize),
    InvalidSegment(usize),
    InvalidTurn(usize),
    UnregisteredLabel(String),
}
```

Сообщения содержат индекс/метку, но не текст слов, не транскрипт, не
эмбеддинги и не абсолютные пути.

### 2. Назначение слов

`align/assign.rs`:

- одна функция `assign_item(start, end, turns)` для слова и ASR-сегмента,
  чтобы fallback и слова вели себя одинаково;
- расчёт `overlap`, выбор максимума, tie-break, snap ≤ 1000 мс;
- проход по единицам с окном по отсортированным turn'ам: проверяются
  turn'ы, пересекающиеся с интервалом единицы, и ближайшие соседи для
  snap; полный перебор всех пар «единица × turn» не нужен. При
  перекрывающихся turn'ах окно расширяется, но типичный случай линеен;
- ошибки `WordsNotSorted`, `SegmentsNotSorted`, `TurnsNotSorted`,
  `InvalidWord(index)`, `InvalidSegment(index)`, `InvalidTurn(index)`;
- при пустом списке единиц — пустой результат; при непустом списке и
  пустых turn'ах — `NoTurns`.

### 3. Сборка реплик

`align/build.rs`:

- путь слов: последовательность `(word_index, label)`, новая реплика при
  смене `label` или паузе > 1500 мс; пауза считается между концом
  предыдущего назначенного слова и началом следующего, даже если между
  ними были отброшенные слова;
- `start_ms` — начало первого слова, `end_ms` — максимум концов слов
  реплики; при `end_ms <= start_ms` → `start_ms + 1`;
- `text` — слова через один пробел, `words` — исходные `Word`;
- fallback: каждый `AsrSegment` даёт отдельную реплику, `words = []`,
  `text` — trimmed текст сегмента, `end_ms` при необходимости
  `start_ms + 1`;
- статистика: `input_items`, `assigned_items`, `dropped_items`,
  `segments`, `source`;
- `align_words` с пустым входом → `AlignmentSource::Words` и нулевая
  статистика; `align_asr_segments` с пустым входом →
  `AlignmentSource::AsrSegments`;
- `align_transcription`: выбор источника по данным; текст без слов и
  сегментов → `NoTimedContent`; полностью пустой вход →
  `AlignmentSource::Empty`.

### 4. Запись в БД

`align/persist.rs` + `src-tauri/src/db/meeting_speakers.rs`:

- добавить `MeetingSpeakersRepo::list_labels(conn, meeting_id) ->
  DbResult<Vec<String>>` (`SELECT local_label ... ORDER BY local_label`);
- `persist_alignment` в `db.with_conn`:
  - `MeetingsRepo::get` → `MeetingNotFound`;
  - собрать множество меток из `alignment.segments`, сверить с
    `list_labels`; при отсутствии — `UnregisteredLabel(label)`;
  - преобразовать `AlignedSegment` в `NewSegment` и вызвать
    `SegmentsRepo::replace_for_meeting`;
  - вернуть число записанных реплик.
- транзакция репозитория уже гарантирует «всё или ничего»; при ошибке
  валидации до вызова репозитория старые реплики не трогаются;
- `Debug`, ошибки и `list_labels` не логируют текст реплик.

### 5. Интеграция

- `src-tauri/src/lib.rs`: `pub mod align;`;
- Tauri state, команды, capabilities и frontend не меняются;
- приложение запускается без новых env-переменных;
- ASR- и diarize-модули не меняются, кроме чтения их публичных типов.

### 6. Тесты

Чистое назначение (без БД):

- слово целиком внутри turn'а → этот turn;
- максимальное перекрытие важнее более раннего turn'а;
- равное перекрытие → ранний `start_ms`;
- равные `start_ms` → лексикографически меньший `local_label`;
- перекрывающиеся turn'ы не ломают выбор;
- слово в зазоре ≤ 1000 мс → ближайший turn, включая границу 1000;
- слово в зазоре > 1000 мс → отброшено, `dropped_items`;
- слово нулевой длины внутри turn'а;
- несортированные слова → `WordsNotSorted`; несортированные
  ASR-сегменты → `SegmentsNotSorted`; несортированные turn'ы →
  `TurnsNotSorted`;
- `end < start`, отрицательный `start`, пустой текст → `InvalidWord`;
- `end < start`, отрицательный `start`, пустой текст в ASR-сегменте →
  `InvalidSegment`;
- `end <= start`, пустой/битый `local_label` → `InvalidTurn`;
- слова есть, turn'ов нет → `NoTurns`;
- `assign_words_to_turns` не теряет `word_index`.

Сборка реплик:

- два слова одного говорящего с паузой 1500 → одна реплика; 1501 →
  две;
- смена говорящего разрывает реплику, даже если пауза 0;
- смена turn'а при той же метке не разрывает;
- три говорящих вперемешку → корректные границы и текст;
- текст склеивается одним пробелом, слова и `confidence` сохраняются;
- `end_ms` — максимум концов, нулевая длина → `+1`;
- входные массивы не мутируются.

Fallback:

- слова пусты, ASR-сегменты есть → каждый сегмент отдельная реплика,
  `words = []`, текст сохранён;
- сегмент на смене говорящего → turn с большим перекрытием;
- сегмент в зазоре ≤ 1000 / > 1000 мс;
- слова и сегменты одновременно → используются слова, сегменты
  игнорируются;
- нет слов и сегментов, но есть текст → `NoTimedContent`;
- полностью пустой вход → пустое выравнивание.

Запись (`Database::open_in_memory`):

- встреча и метки зарегистрированы → реплики записаны по порядку,
  `list_by_meeting` возвращает те же `start/end/label/text/words`;
- повторный `persist_alignment` заменяет старые реплики, дублей нет;
- пустое выравнивание очищает старые реплики;
- неизвестная встреча → `MeetingNotFound`, БД не меняется;
- метка не из `meeting_speakers` → `UnregisteredLabel`, старые реплики
  не удалены;
- ошибка вставки (например, битая метка) откатывает DELETE+INSERT
  целиком;
- `Debug` реплики и выравнивания не содержит текста; ошибки не
  содержат слов, путей и PII.

### 7. Документы

- `docs/adr/0003-word-alignment-in-rust.md` — почему выравнивание в
  Rust, а не в `src/core/align`;
- `docs/speaker-identity.md` §9 — реализация: snap 1000 мс, отброс
  дальних слов, fallback ASR-сегментов, склейка по метке/паузе, `+1`
  мс, статистика;
- `docs/core-identity.md` §8 — пометка о Rust-реализации
  `assign_words_to_turns` и соответствии tie-break;
- `PROJECT.md` §4 (align в Rust), §5 (кто пишет `segments`), §6
  (алгоритм выравнивания), §9 (статус) и журнал решений;
- README EN/RU — выравнивание на уровне Rust, команд и UI пока нет;
- `CHANGELOG.md` — запись в `Unreleased`;
- `AGENTS.md` — TASK-012 DONE, следующая TASK-013;
- `tasks/TASK-012-word-alignment.md` — результат задачи.

## Вне объёма

- Очередь, прогресс, ретраи, отмена, переходы `meetings.status` —
  TASK-013.
- Экспорт `transcript.json`/Markdown и рендер — TASK-019.
- UI, просмотр транскрипта, перемотка — TASK-015.
- Экран проверки спикеров, подпись голосов — TASK-016.
- Merge/split/unmatch и повторное выравнивание после них — TASK-018.
- Вызовы ASR, диаризация, матчинг, retention — TASK-009/010/011/014.
- Пунктуация, капитализация, нормализация чисел, склейка CJK без
  пробелов, диаризация перекрытий на уровне слов.
- Изменение `src/core/align` (он не создаётся) и генерация zod-схем.
- Реальные аудио, транскрипты, имена, PII и абсолютные пути.

## Definition of Done

- [x] `align_transcription` обрабатывает слова и fallback ASR-сегментов;
      каждая единица назначена или отброшена по документированному
      правилу, статистика совпадает с результатом.
- [x] Назначение слов воспроизводит tie-break `docs/speaker-identity.md`
      §9, включая перекрывающиеся turn'ы и snap ≤ 1000 мс.
- [x] Реплики собираются по смене говорящего и паузе > 1500 мс; текст и
      слова сохраняются; нулевая длина не нарушает схему БД.
- [x] Некорректный вход возвращает типизированную ошибку, входные
      массивы не мутируются.
- [x] `persist_alignment` пишет одной транзакцией, проверяет встречу и
      метки, заменяет старые реплики и идемпотентен.
- [x] `Debug` и ошибки не содержат текста реплик, путей и PII.
- [x] `npm run ci`, `cargo fmt --check`, `cargo clippy -D warnings`,
      `cargo check`, `cargo test`, `npm run tauri build -- --no-bundle`
      проходят.
- [x] `PROJECT.md`, README EN/RU, CHANGELOG, ADR 0003,
      `docs/speaker-identity.md`, `docs/core-identity.md`, `AGENTS.md`
      и результат задачи обновлены.
- [x] В git нет реальных аудио, транскриптов, моделей, эмбеддингов,
      PII, баз, ключей и абсолютных путей.
- [x] Сделан осмысленный коммит; CI зелёный.

## Проверка

```bash
npm ci
npm run ci
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path src-tauri/Cargo.toml --all-targets
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
npm run tauri build -- --no-bundle
git status --short
git diff --check
git grep --cached -nE '(ghp_|github_pat_|sk-|AKIA|BEGIN .*PRIVATE KEY)'
git ls-files | grep -E '\.(wav|mp3|m4a|flac|ogg|mp4|mov|webm|onnx|sqlite|sqlite3|db|pem|key|p12|pfx|jks)$'
```

ONNX Runtime, модели, ASR-endpoint и реальные записи для тестов TASK-012
не нужны: выравнивание проверяется на синтетических `Word`, `Turn` и
`AsrSegment`, запись — на `Database::open_in_memory`.

## Риски

| Риск | Митигация |
|---|---|
| Границы ASR и VAD не совпадают, слова теряются на краях | snap ≤ 1000 мс, `dropped_items` в статистике, тесты границы |
| Перекрывающиеся turn'ы дают недетерминированный выбор | явный tie-break, тесты на равные перекрытия/метки |
| Провайдер без word timestamps даёт грубое авторство | fallback на целые `AsrSegment`, документированное ограничение, без синтетических слов |
| Потеря текста при отбросе дальних слов | порог только для разрыва > 1000 мс, счётчик в статистике, возможность пересмотра константы |
| Расхождение с §9 из-за смены turn'а | решение: разрыв только по метке и паузе 1500 мс, тест «смена turn'а не разрывает» |
| Текст реплик попадает в логи/ошибки | redacted `Debug`, ошибки без текста, тесты |
| Висячие `local_label` в `segments` | проверка `meeting_speakers` до записи, порядок пайплайна «матчинг → выравнивание» |
| Дубли реплик при повторном прогоне | `replace_for_meeting` в транзакции, тест идемпотентности |

## Этапы выполнения

Работать одним чатом, но коммитить этапами; после каждого этапа
`cargo fmt/clippy/check/test` должны быть зелёными.

1. Типы, ошибки и `assign_words_to_turns` + unit-тесты.
2. Сборка реплик из слов + тесты.
3. Fallback ASR-сегментов, dispatch и статистика + тесты.
4. `MeetingSpeakersRepo::list_labels`, `persist_alignment` и
   интеграционные тесты.
5. Документы, ADR 0003, файл результата, полный CI.

Если контекст агента заканчивается, резать после этапа 2: это шов без
записи в БД. Перед завершением чата обновить блок «Результат/Состояние»
ниже: commit hash, что сделано, что осталось, принятые решения,
результаты проверок.

## Результат

TASK-012 выполнен 2026-12-05.

Сделано:

- Rust-модуль `src-tauri/src/align/`: `assign` (монотонное окно по turn'ам,
  overlap, tie-break §9, snap ≤ 1000 мс), `build` (слова и fallback
  `AsrSegment` → `AlignedSegment`, статистика), `persist`
  (`persist_alignment` одной транзакцией), `error` (типизированные ошибки без
  текста и путей), `mod` (типы и константы `SEGMENT_PAUSE_MS`/
  `WORD_SNAP_GAP_MS`).
- `align_transcription` выбирает источник по данным: слова важнее сегментов,
  без слов используется fallback на целые `AsrSegment`, текст без таймингов
  даёт `NoTimedContent`, полностью пустой вход — пустое выравнивание.
- Слова и ASR-сегменты валидируются по диапазону, непустому тексту и
  порядку; turn'ы — по диапазону, метке `[A-Za-z0-9_.:-]{1,32}` и порядку.
  Входные массивы не мутируются.
- Реплики разбиваются по смене `local_label` и паузе > 1500 мс; смена turn'а
  при той же метке не разрывает. Текст — trimmed слова через пробел, слова и
  `confidence` сохраняются; `end_ms <= start_ms` исправляется на `+1`.
- Fallback: каждый сегмент провайдера — отдельная реплика с `words = []`;
  перекрытия и snap работают так же, как для слов.
- `MeetingSpeakersRepo::list_labels` и `persist_alignment`: проверка встречи,
  проверка регистрации всех `local_label`, замена `segments` через
  `SegmentsRepo::replace_for_meeting`, идемпотентность и очистка пустым
  выравниванием.
- `Debug` реплики печатает `text_len` и число слов; `Alignment` — статистику;
  ошибки не содержат текста, путей и PII.
- `lib.rs`: только `pub mod align`; Tauri state, команды, capabilities и
  frontend не менялись.
- Документы: ADR 0003, §9.1 в `docs/speaker-identity.md`, пометка в
  `docs/core-identity.md` §8, PROJECT §4–§6/§9 и журнал, README EN/RU,
  CHANGELOG, AGENTS.

Проверки:

- `npm run ci` — зелёный.
- `cargo fmt --check`, `cargo clippy -D warnings`, `cargo check`,
  `cargo test` — зелёные; 156 тестов прошли, 1 ignored (реальные модели).
- `npm run tauri build -- --no-bundle` — собрано.
- `git diff --check` — без ошибок.
- В git нет аудио, моделей, эмбеддингов, PII, БД, ключей и абсолютных путей.

Commit: `46cacceb4ef3ed84aed94853a2d91fe0770dd50b`

## Состояние (handoff)

```text
Этап: 5 (документы, проверки, результат)
Коммит: 46cacceb4ef3ed84aed94853a2d91fe0770dd50b
Сделано: align/assign/build/persist/error, list_labels, тесты, ADR 0003 и
  обновлённые документы.
Проверено: npm run ci; cargo fmt/clippy/check/test; tauri build --no-bundle.
Осталось: TASK-013 (очередь, прогресс, ретраи); TASK-018 (merge/split/
  unmatch/merge people); TASK-019 (экспорт).
Следующий шаг: начать TASK-013.
```

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md §4–§9, docs/speaker-identity.md §2/§6/§9,
docs/core-identity.md §8, docs/schemas/README.md,
docs/schemas/transcript.schema.json, tasks/TASK-009-asr-adapter.md,
tasks/TASK-010-diarization.md, tasks/TASK-011-embeddings-registry-matching.md
и tasks/TASK-012-word-alignment.md.
Выполни TASK-012: добавь Rust-модуль align, который назначает слова ASR
turn'ам по перекрытию с tie-break §9, собирает реплики по смене говорящего
и паузе > 1500 мс, поддерживает fallback на целые AsrSegment без слов,
пишет результат в segments одной транзакцией и проверяет, что метки
зарегистрированы в meeting_speakers. Не вызывай ASR/диаризацию, не делай
матчинг, экспорт, UI, Tauri-команды, очередь и retention. Не создавай
src/core/align. Работай этапами 1–5 из файла задачи, после каждого этапа
обновляй «Состояние (handoff)» и коммить. Не добавляй реальные данные,
транскрипты, PII, секреты и облачные зависимости. Обнови PROJECT.md,
README EN/RU, CHANGELOG, ADR 0003, docs/speaker-identity.md,
docs/core-identity.md, AGENTS.md и результат задачи. Прогони npm run ci,
cargo fmt/clippy/check/test и npm run tauri build -- --no-bundle.
Проверь DoD, сделай коммит.
```
