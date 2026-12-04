# TASK-010 — IMPL: локальная диаризация (ONNX)

Status: DONE
Type: IMPL (сегментация + эмбеддинги + кластеризация; без identity, БД и UI)
Оценка: 4–6 дней
Зависимости: TASK-001/001b (spike, ADR 0001), TASK-007 (типы),
TASK-008 (нормализованный WAV)
Приоритет: следующий после TASK-009

## Цель

Добавить Rust-модуль `diarize`, который по нормализованному
mono/16 kHz/`pcm_s16le` WAV возвращает:

- turn'ы `[start_ms, end_ms, local_label]`;
- кластеры встречи с центроидом эмбеддинга, `dim`, `quality` и `speech_ms`;
- `unknown`-бакет для смешанной/слишком короткой речи;
- метаданные моделей для `generator` и будущего `active_model`.

Задача — только локальная диаризация. Матчинг с реестром, `spk_XXXX`,
запись в SQLite, выравнивание слов, UI, Tauri-команды, очередь и retention
остаются следующим задачам.

## Текущее состояние

- TASK-008 выполнен: `AudioImporter` пишет mono/16 kHz `pcm_s16le` WAV в
  app data `audio/`.
- TASK-009 выполнен: есть `AsrClient` и `Transcription`; ASR не пишет в БД.
- TASK-007 выполнен: есть `TimeRange`, `MeetingSpeaker`, `Segment`,
  `SpeakerStatus` и репозитории.
- В Rust нет ONNX Runtime, моделей, диаризации и Tauri-команд.
- `src-tauri/src/lib.rs` кладёт в state `Database`, `AudioImporter` и
  `Option<AsrClient>`.
- Реальных аудио, моделей, эмбеддингов, PII и абсолютных путей в git нет.

Перед началом прочитать:

- `AGENTS.md` — правила, команды, безопасность;
- `PROJECT.md` §4, §6, §7, §9 — пайплайн и roadmap;
- `docs/adr/0001-speaker-stack.md` — выбранный стек и параметры;
- `docs/speaker-identity.md` §2–§4 — кластер, центроид, quality, пороги;
- `tasks/TASK-001-speaker-identity-spike.md`,
  `tasks/TASK-001b-short-fixtures.md`, `spike/onnx_diarize.py`,
  `spike/lib/embed.py` — эталонный алгоритм;
- `src-tauri/src/asr/`, `src-tauri/src/audio/`, `src-tauri/src/db/models.rs`,
  `src-tauri/src/lib.rs`.

## Зафиксированные решения

- **ONNX Runtime:** крейт `ort` 2.0 rc с feature `load-dynamic` (точная
  версия в `Cargo.toml`). Сборка и тесты не требуют ORT и не скачивают его;
  в рантайме библиотека берётся из `ORT_DYLIB_PATH` (стандартное имя
  `ort`). Бандлинг ORT и моделей — TASK-022.
- **Модели:** только локальные пути, без скачивания и без git:
  `MEETINGMEMORY_DIARIZATION_SEGMENTATION_MODEL`,
  `MEETINGMEMORY_DIARIZATION_EMBEDDING_MODEL`,
  `MEETINGMEMORY_DIARIZATION_THREADS` (default 4). Обе переменные заданы →
  `Option<Diarizer>` создаётся в Tauri `setup`; ни одной → приложение
  стартует без диаризации. Неполная или битая конфигурация — явная ошибка.
- **Модели по умолчанию:** pyannote/segmentation-3.0 (ONNX, MIT) и
  WeSpeaker ResNet34-LM (ONNX, 256-мерный, CC-BY-4.0). Идентификаторы и
  версии попадают в результат как константы модуля.
- **Fbank:** чистый Rust `kaldi-fbank` 0.3 с параметрами spike: 80 mel,
  25/10 мс, Hamming, `dither=0`, `snip_edges=true`,
  `round_to_power_of_two=true`, waveform ×32768, затем CMN. Совместимость
  с torchaudio проверяется golden-тестом на синтетическом сигнале.
- **Алгоритм** повторяет `spike/onnx_diarize.py`: окно 10 с, шаг 1 с,
  powerset из 3 спикеров; голосование по 10-мс сетке; порог активности 0.5;
  склейка пауз ≤ 0.5 с; минимальный turn 0.3 с; `mixed` при перекрытии
  > 20 %; эмбеддинг — центр-кроп 10 с из эксклюзивных сегментов 0.8–10 с;
  AHC cosine + average linkage + distance threshold 0.5; fallback коротких
  и смешанных сегментов к ближайшему центроиду при cos ≥ 0.5, иначе
  `SPK_UNKNOWN`.
- **Эффективная кластеризация:** матрица расстояний O(n²) + heap с ленивым
  удалением и обновлением Lance–Williams; без наивного O(n³) по
  256-мерным векторам.
- **Метки:** основные кластеры сортируются по первому turn'у и получают
  `SPK_00`, `SPK_01`, …; `SPK_UNKNOWN` всегда последний. Это
  детерминированнее целых меток sklearn из spike.
- **`quality`** считается как mean cos эксклюзивных сегментов к центроиду;
  если эксклюзивных сегментов нет — `0.0`. Центроид `SPK_UNKNOWN`
  считается по fallback-сегментам, но `quality` остаётся `0.0`.
- **WAV:** только mono/16 kHz/16-bit PCM; иначе `UnsupportedAudio`.
  Сэмплы хранятся как `Vec<i16>`, в `f32` конвертируются окнами/отрезками.
- Модуль не пишет в SQLite, не создаёт `spk_XXXX`, не матчит профили и не
  выравнивает слова. Tauri-команд, UI и очереди нет.
- `Debug` кластеров и ошибки не содержат эмбеддингов и абсолютных путей.

## Объём работ

### 1. Зависимости

`src-tauri/Cargo.toml`:

- `ort` с `load-dynamic`, `std`, `ndarray`, `api-22`;
- `kaldi-fbank` 0.3;
- `hound` 3.

`Cargo.lock` обновлён. Сборка не скачивает ONNX Runtime и модели.

### 2. Rust-модуль `diarize`

```
src-tauri/src/diarize/
  mod.rs        Diarizer, Diarization, Turn, Cluster, DiarizationModel, stats
  config.rs     DiarizeConfig, from_env, валидация, пороги, redacted Debug
  error.rs      DiarizeError
  wav.rs        чтение и проверка WAV
  fbank.rs      kaldi-fbank + CMN
  embed.rs      OnnxEmbedder + trait Embedder
  segment.rs    ONNX-сегментация, голосование, turn'ы, trait Segmenter
  cluster.rs    AHC, центроиды, quality, fallback, метки
  tests.rs      unit/integration тесты
```

Публичный API:

```rust
pub struct Diarizer { /* config + ort environment + Mutex<sessions> */ }

impl Diarizer {
    pub fn new(config: DiarizeConfig) -> DiarizeResult<Self>;
    pub fn diarize(&self, wav: &Path) -> DiarizeResult<Diarization>;
}

pub struct Diarization {
    pub duration_ms: i64,
    pub turns: Vec<Turn>,
    pub clusters: Vec<Cluster>,
    pub model: DiarizationModel,
    pub stats: DiarizationStats,
}

pub struct Turn {
    pub start_ms: i64,
    pub end_ms: i64,
    pub local_label: String,
}

pub struct Cluster {
    pub local_label: String,
    pub turns: Vec<TimeRange>,
    pub speech_ms: i64,
    pub embedding: Vec<f32>,
    pub dim: usize,
    pub quality: f64,
}
```

### 3. Интеграция с Tauri

В `src-tauri/src/lib.rs`:

- `DiarizeConfig::from_env()?.map(Diarizer::new).transpose()?`;
- положить `Option<Diarizer>` в `app.manage(...)` рядом с `Database`,
  `AudioImporter` и `Option<AsrClient>`;
- не добавлять Tauri-команды, capabilities и frontend-вызовы;
- без env-конфигурации окно запускается как раньше.

### 4. Тесты

- WAV: валидный mono/16k/pcm16, стерео, 48k, float, пустой файл;
- конфигурация: env не задан → `None`, задана одна переменная → ошибка,
  несуществующий/пустой файл модели, редакция путей в ошибках;
- powerset, накопление голосов, границы окон, хвостовое окно;
- turn'ы: min gap/min length, `mixed`, перекрытия;
- AHC: две разделимые группы, порог, синглтоны, детерминизм, пустой вход;
- центроид, quality, fallback, `SPK_UNKNOWN`, `speech_ms`, склейка turns;
- fbank: 80 мел-бин, число кадров, детерминизм, CMN, golden-значения на
  синтетическом сигнале;
- `Debug` и ошибки не содержат эмбеддингов и абсолютных путей;
- `#[ignore]`-тест полного прогона на реальных моделях (env).

### 5. Документы

- `AGENTS.md`: TASK-010 DONE, следующая — TASK-011.
- `PROJECT.md` §4/§6/§9 и журнал решений: модуль диаризации, env
  конфигурация, ORT load-dynamic, отсутствие записи в БД.
- README EN/RU: диаризация на уровне Rust, env-переменные, ORT и модели
  не входят в бандл, UI ещё нет.
- `CHANGELOG.md`: запись в `Unreleased`.
- `THIRD_PARTY_LICENSES.md`/`NOTICE`: `ort`, `kaldi-fbank`, `hound`,
  `rustfft`/`realfft`; модели по-прежнему не распространяются.
- `tasks/TASK-010-diarization.md`: это задание и результат.

## Вне объёма

- Матчинг, реестр, `spk_XXXX`, `voice_profiles`, `meeting_speakers` в БД —
  TASK-011.
- Выравнивание слов ASR по turn'ам, `segments` в БД — TASK-012.
- Очередь, прогресс, ретраи, отмена — TASK-013.
- Retention, cleanup — TASK-014.
- UI, file dialog, Tauri-команды, настройки моделей — TASK-015/020.
- Бандлинг ORT/моделей, скачивание моделей, альтернативные модели,
  GPU — TASK-020/022.
- Python, PyTorch, облачная диаризация, телеметрия.
- Реальные аудио, эмбеддинги, имена, PII и абсолютные пути.

## Definition of Done

- [x] `Diarizer` возвращает turn'ы и кластеры с центроидами/quality на
      mono/16 kHz WAV.
- [x] Без env-конфигурации приложение стартует; тесты и сборка не требуют
      ORT и моделей.
- [x] Параметры и алгоритм соответствуют ADR 0001/TASK-001; короткие
      кластеры не сливаются автоматически.
- [x] Локальная сверка со spike на коротких фикстурах зафиксирована
      числами (без PII и эмбеддингов).
- [x] `npm run ci`, `cargo fmt --check`, `cargo clippy -D warnings`,
      `cargo check`, `cargo test` и `npm run tauri build -- --no-bundle`
      проходят.
- [x] `PROJECT.md`, README EN/RU, CHANGELOG, `THIRD_PARTY_LICENSES.md`,
      `NOTICE`, `AGENTS.md` и результат задачи обновлены.
- [x] В git нет реальных аудио, моделей, эмбеддингов, PII, баз, ключей и
      абсолютных путей.
- [x] Сделан осмысленный коммит; CI зелёный.

## Результат

Локальная диаризация реализована:

- `src-tauri/Cargo.toml`: `ort` 2.0.0-rc.15 (`load-dynamic`, `std`,
  `ndarray`, `api-22`), `kaldi-fbank` 0.3.0, `hound` 3.5.1.
- `src-tauri/src/diarize/`:
  - `DiarizeConfig` с env-загрузкой, валидацией путей/порогов и redacted
    `Debug`; при отсутствии обеих переменных `Option<Diarizer>` не
    создаётся;
  - `wav` читает только mono/16 kHz/16-bit PCM, хранит `Vec<i16>` и
    конвертирует окна в `f32`;
  - `fbank` — kaldi-fbank (80 mel, 25/10 мс, Hamming, `dither=0`,
    `snip_edges`, power-of-two FFT) + CMN, golden-тест против torchaudio
    (расхождение < 1e-3);
  - `segment` — ONNX-сегментация powerset, голосование по 10-мс сетке,
    склейка пауз, `mixed` при перекрытии > 20 %;
  - `embed` — WeSpeaker ResNet34-LM, L2-нормировка, проверка формы входа и
    выхода;
  - `cluster` — AHC (cosine, average linkage, O(n²)-память + lazy heap),
    центроиды, `quality`, fallback коротких/смешанных сегментов,
    `SPK_UNKNOWN`, детерминированные `SPK_00…`;
  - `onnx` — динамическая загрузка ONNX Runtime, CPU-only, 4 потока по
    умолчанию, телеметрия выключена, ошибки без путей.
- `src-tauri/src/lib.rs`: `Option<Diarizer>` в Tauri state; без env
  приложение стартует как раньше, команд и UI нет.
- Тесты: 85 Rust-тестов (84 обычных + 1 `#[ignore]` для реальных моделей).
  Покрыты WAV, конфигурация, powerset/окна, turn'ы, AHC, центроиды,
  quality, fallback, unknown-бакет, метки, redaction, fbank golden.
- Документы: `PROJECT.md`, `docs/adr/0001-speaker-stack.md`, README EN/RU,
  CHANGELOG, `THIRD_PARTY_LICENSES.md`, `NOTICE`, `AGENTS.md`, это задание.

Проверено локально на Linux x64 (данные вне git):

- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`,
  `cargo check --all-targets`, `cargo test --all-targets` — проходят;
- `npm run ci` и `npm run tauri build -- --no-bundle` — проходят;
- приложение запускается без env и с env (`ORT_DYLIB_PATH` + модели);
- на `fix-a`/`fix-b` число сегментов совпало со spike (106/76), основные
  кластеры — те же по количеству, совпадение кадров 99.8 %/99.7 %;
- debug-сборка на 10-минутной фикстуре: RTF 0.044, пик RSS ≈ 193 МиБ;
- проверки `git grep`/`git ls-files` не находят секретов, ключей, аудио,
  моделей, баз и абсолютных путей.

Матчинг, запись в БД, выравнивание, UI, Tauri-команды, очередь, retention,
бандлинг моделей/ORT и калибровка порогов в задачу не входили.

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

Дополнительно локально (Linux x64, данные вне git):

```bash
export ORT_DYLIB_PATH="$PWD/.venv/lib/python3.14/site-packages/onnxruntime/capi/libonnxruntime.so.1.32.0"
export MEETINGMEMORY_DIARIZATION_SEGMENTATION_MODEL="$PWD/spike/models/sherpa-onnx-pyannote-segmentation-3-0/model.onnx"
export MEETINGMEMORY_DIARIZATION_EMBEDDING_MODEL="$PWD/spike/models/wespeaker_en_voxceleb_resnet34_LM.onnx"
cargo test --manifest-path src-tauri/Cargo.toml --all-targets -- --ignored
```

- прогнать `data/audio/fix-a.wav` и `data/audio/fix-b.wav`, сверить число
  основных кластеров, разбиение и косинус центроидов с
  `spike/out/fixtures/onnx-wespeaker/`;
- замерить RTF и пиковый RSS на Linux x64;
- запустить приложение без env и с env, убедиться, что окно открывается.

## Риски

| Риск | Митигация |
|---|---|
| `ort` rc + `load-dynamic` нестабилен | smoke в первый день; fallback на `download-binaries` или `sherpa-onnx` shared |
| Fbank не совпадает с torchaudio | golden-тест, fallback на `knf-rs`/C API sherpa-onnx |
| AHC медленный на длинных записях | O(n²)-память, heap + Lance–Williams, перф-тест |
| Модели/ORT не найдены | приложение стартует без диаризации; ошибка только при неполной конфигурации |
| Утечка эмбеддингов/путей в логи | redacted `Debug`, санитайзер ошибок, тесты |
| Over-cluster (40–90 кластеров) | ожидаемое поведение; скрытие/статусы — TASK-011 |

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md §4–§9, docs/adr/0001-speaker-stack.md,
docs/speaker-identity.md §2–§4, tasks/TASK-001-speaker-identity-spike.md,
tasks/TASK-001b-short-fixtures.md и tasks/TASK-010-diarization.md.
Выполни TASK-010: добавь Rust-модуль diarize с ONNX Runtime (ort,
load-dynamic), pyannote segmentation-3.0, WeSpeaker ResNet34-LM,
kaldi-fbank, over-cluster AHC и детерминированными локальными метками.
Верни turn'ы и кластеры с центроидами/quality; не пиши в БД, не делай
матчинг, выравнивание, UI, команды и очередь. Подключи Option<Diarizer> в
Tauri setup только при заданных env-переменных. Не добавляй реальные
данные, модели, эмбеддинги, PII, секреты и облачные зависимости. Обнови
PROJECT.md, README EN/RU, CHANGELOG, THIRD_PARTY_LICENSES.md, NOTICE,
AGENTS.md и результат задачи. Прогони npm run ci, cargo
fmt/clippy/check/test и npm run tauri build -- --no-bundle. Проверь DoD,
сделай коммит.
```
