# ADR 0013 — движок локального ASR (whisper.cpp: FFI или externalBin)

- **Статус:** принято в TASK-022c
- **Дата:** 2026-12-06
- **Контекст:** TASK-009, TASK-012, TASK-013, TASK-020, TASK-020b, TASK-022
- **Связанные документы:** `PROJECT.md` §4–§7, §9, ADR 0003, 0004, 0011,
  0012, `docs/packaging.md`, `tasks/TASK-022c-local-whisper.md`
- **Spike:** `spike/asr-engine/`

## 1. Контекст

TASK-022c добавляет офлайн-ASR по умолчанию. Движок — whisper.cpp (MIT),
CPU-only, модели скачиваются отдельно и активируются пользователем. Локальный
ASR — ещё одна реализация `PipelineExecutor::transcribe`; схема БД, пайплайн
`transcribe → diarize → matching → align` и формат экспорта не меняются.

Ключевое требование — **word timestamps**. `align::align_transcription`
раскладывает слова по turn'ам диаризации по перекрытию времени; без слов
выравнивание деградирует до целых `AsrSegment`. Значит, таймкоды слов должны
быть абсолютными относительно нормализованного WAV, иначе реплики получат
чужих спикеров.

Задача требует выбрать между:

1. **FFI через `whisper-rs`** — whisper.cpp статически линкуется в бинарник
   приложения;
2. **`externalBin` whisper.cpp CLI** — отдельный бинарник по образцу
   `ffmpeg`/`ffprobe` (ADR 0012).

Выбор фиксируется до основной реализации. Этап 1b дополнительно изолирует
причину расхождения FFI и CLI, чтобы не зафиксировать ошибочный вывод.

## 2. Что проверялось

### 2.1. Окружение

| Компонент | Версия |
|---|---|
| Linux | x86_64, 12 CPU |
| Rust / Cargo | 1.100.1 |
| GCC / g++ | 15.2.0 |
| CMake | 3.31.6 (в системе отсутствует, скачан отдельно для spike) |
| libclang | 21 (bindgen использует; без него `whisper-rs-sys` откатывается на bundled bindings) |
| ffmpeg / ffprobe | 7.1.1 (системные) |
| espeak-ng | 1.52.0 (синтетическая речь) |
| `whisper-rs` | 0.16.0 |
| `whisper-rs-sys` | 0.15.0 (vendored whisper.cpp **1.8.3**) |
| whisper.cpp CLI | 1.8.3 и 1.9.6, собраны из исходников |
| Модели | `ggml-tiny.bin`, `ggml-small-q5_1.bin` (в `/tmp`, не в git) |

### 2.2. Синтетические данные

Реальные голоса, имена, email и телефоны не использовались. Речь
синтезирована `espeak-ng`, приведена к mono/16 kHz/`pcm_s16le` через `ffmpeg`.

- `en16.wav` — одна английская фраза, 3.4 с;
- `ru16.wav` — одна русская фраза, 4.1 с;
- `segtest.wav` — «alpha bravo charlie» + пауза + «delta echo foxtrot»,
  6.007 с; `silencedetect` даёт паузу **1.498–3.998 с**, вторая фраза реально
  начинается на **3.998 с**;
- `conv.wav` — четыре английские фразы разными синтетическими голосами,
  15.365 с; `silencedetect` даёт паузы **2.280–3.689**, **6.199–7.624**,
  **10.488–11.897 с**; реальные начала фраз — **3.689 / 7.624 / 11.897 с**;
- `silphrase.wav` — 2 с цифровой тишины + одна фраза; первый не-тихий сэмпл
  на **2014 мс**;
- `long-en16.wav` — 51.3 с связного английского текста для замера RTF/RSS.

### 2.3. Команды

Сборка FFI-варианта (в `spike/asr-engine`, CMake добавлен в `PATH`):

```bash
cargo build --release
./target/release/asr-engine-probe <model> <wav> <lang> 4 [flags]
```

Probe печатает spec/число сэмплов/offset первого не-тихого сэмпла, сырые
границы сегментов в центах, слова в миллисекундах и список параметров.

Сборка CLI:

```bash
cmake -S whisper.cpp-<version> -B build \
  -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF \
  -DWHISPER_BUILD_TESTS=OFF -DWHISPER_BUILD_EXAMPLES=ON
cmake --build build -j12
./build/bin/whisper-cli -m <model> -f <wav> -l en -t 4 -ojf -of -
```

`-of -` печатает JSON в stdout — временный файл с транскриптом не нужен.

## 3. Результаты

### 3.1. Сборка и размер

| Вариант | Холодная сборка | Пик RSS сборки | Итоговый размер | Примечание |
|---|---|---|---|---|
| `whisper-rs` 0.16.0 | **30.9 с** (12 CPU) | 503 МБ | probe 1.9 МБ; статические `libwhisper.a` + `libggml*.a` ≈ 3.5 МБ | нужны CMake и C++17 |
| whisper.cpp 1.9.6 CLI, static | **50.6 с** (12 CPU) | 581 МБ | `whisper-cli` **3.3 МБ** | динамические зависимости: libstdc++, libgomp, libm, libc |
| prebuilt CLI `b5907` | — | — | каталог **37 МБ** с `libwhisper.so` и `libggml*.so` | не годится как один `externalBin` без статической сборки |

`whisper-rs` добавляет CMake/C++ в каждую сборку Rust (включая `cargo
check`/`clippy`/`test`), но результат кэшируется. CLI собирается только в
release-пайплайне, как ffmpeg.

### 3.2. Скорость и память

Модель `small` q5_1, 4 потока, синтетический `long-en16.wav` 51.3 с:

| Движок | Загрузка модели | Инференс | RTF | RSS |
|---|---|---|---|---|
| `whisper-rs` (tiny) | 66 мс | 1.76 с | 0.034 | 250 МБ |
| `whisper-rs` (small q5_1) | 125 мс | 10.26 с | 0.200 | 519 МБ |
| `whisper-rs` (small q5_1, 8 потоков) | 135 мс | 7.47 с | 0.146 | 519 МБ |
| CLI 1.9.6 (small q5_1) | ~0.1 с на процесс | ~11.2 с всего | ≈0.21 | 504 МБ |

CLI загружает модель на каждый job (~0.1 с) и не держит её между встречами;
`whisper-rs` может держать `WhisperContext` в runtime. Для очереди с одним
активным job разница несущественна.

Размеры моделей: tiny — 77 691 713 Б; small q5_1 — 190 085 487 Б. Модели в git
не добавлялись.

### 3.3. Проверка пути подачи аудио (этап 1b)

Проверено, что FFI-путь не обрезает и не ресемплирует аудио:

```text
segtest.wav: channels=1 rate=16000 bits=16 format=Int samples=96117 audio_ms=6007
conv.wav:    samples=245850 audio_ms=15365
```

- `samples * 1000 / 16000` совпадает с длительностью `ffprobe` для обоих
  файлов;
- первые не-тихие сэмплы: `segtest` — 0 мс, `conv` — 13–16 мс при порогах
  0.001/0.01. Значит, наблюдаемый сдвиг **1.37–2.0 с не равен offset
  ведущей тишины**: в `segtest` сдвиг 1.998 с при ведущей тишине 0 мс, в
  `conv` — 1.33–1.40 с при ведущей тишине 13–16 мс. Сдвиг совпадает с
  длительностью **внутренних пауз**, а не с началом записи;
- независимая конвертация `ffmpeg -f f32le` и ручная конвертация i16/32768
  дают одинаковый SHA-256 (`3be2a4a0…b72d6` для `segtest`), то есть буфер
  совпадает с эталонным;
- прямой вызов `whisper_full` из C-API (флаг `--raw-ffi`, минуя обёртки
  `whisper-rs`) даёт те же сжатые границы, что и обёртка. Значит, проблема не
  в `hound`, не в обрезке/ресемплинге и не в Rust-обёртке.

### 3.4. Проверка параметров (этап 1b)

На `segtest.wav` с FFI 1.8.3 проверены варианты и получены одинаковые
сегменты `0–200, 200–600` центов:

| Вариант | Результат |
|---|---|
| по умолчанию (`token_timestamps=true`, `offset_ms=0`) | 0–200, 200–600 |
| `--no-token-timestamps` | 0–200, 200–600 |
| `--no-context=0` | 0–200, 200–600 |
| `--audio-ctx=1500` | 0–200, 200–600 |
| `--suppress-blank=0` | 0–200, 200–600 |
| `--single-segment=0` | 0–200, 200–600 |
| `--temp-inc=0` | 0–200, 200–600 |
| `--flash-attn --use-gpu` | 0–200, 200–600 |
| `--offset-ms=0` | 0–200, 200–600 |

`token_timestamps` не влияет на **границы сегментов**: они неверны и с
выключенными token timestamps. Параметры `offset_ms`, `no_context`,
`audio_ctx`, `suppress_blank`, `single_segment`, `temperature_inc`,
`flash_attn`, `use_gpu` и OpenMP-сборка картину не меняют.

### 3.5. Изоляция версии движка (этап 1b)

| Фикстура | CLI 1.8.3 | FFI 1.8.3 (`whisper-rs` 0.16.0) | CLI 1.9.6 | FFI 1.9.6 (локальный `[patch]`) |
|---|---|---|---|---|
| `segtest`, сегменты | 0–200, 200–600 | 0–200, 200–600 | **0–164, 402–552** | **0–200, 400–600** |
| `segtest`, начало 2-й фразы | 2000 мс | 2000 мс | **4020 мс** | **4000 мс** |
| `conv`, сегменты | 0–364, 364–764, 764–1186, 1186–1486 | 0–232, 232–628, 628–1050, 1050–1500 | **0–364, 364–762, 762–1188, 1188–1476** | **0–232, 366–628, 760–1050, 1188–1500** |
| `conv`, начало 2/3/4-го сегмента, мс | 3640/7640/11860 | 2320/6280/10500 | **3640/7620/11880** | **3660/7600/11880** |

Вывод: **версия whisper.cpp — решающий фактор.** FFI, собранный против
1.9.6, даёт корректные абсолютные позиции слов; FFI на 1.8.3 — нет. CLI 1.8.3
на двух фикстурах повёл себя по-разному: на `conv` совпал с 1.9.6, на
`segtest` — нет; 1.9.6 корректен на обеих. Это объясняет «постоянный сдвиг ≈1.37 с» в
`conv`: паузы там примерно одинаковые (1.409/1.424/1.410 с), а 1.8.3 начинает
следующий сегмент в конце предыдущего, «съедая» паузу. В `segtest` пауза
2.5 с, поэтому сдвиг ≈2.0 с.

FFI на 1.9.6 проверен так: скопирован `whisper-rs-sys` 0.15.0, его
`whisper.cpp` заменён на 1.9.6, в `build.rs` поправлен парсер версии (в 1.9.6
версия вынесена в `WHISPER_VERSION_*`), добавлен локальный
`[patch.crates-io]`. Сборка и запуск прошли; продуктовый форк не делался.

### 3.6. Ведущая тишина (этап 1b)

`silphrase.wav`: первый не-тихий сэмпл — **2014 мс**. И FFI 1.9.6, и CLI
1.9.6 начинают первое слово с **0 мс**:

```text
CLI 1.9.6: segment 0–3660; token ' Hello' 0–390
FFI 1.9.6: segment 0–200;  word Hello 0–380
```

Это общее поведение whisper.cpp: ведущая тишина не попадает в сегменты, а
таймкоды считаются от начала речи. Значит, компенсация нужна для **обоих**
вариантов. Для Этапа 2 подтверждено: `LocalAsrClient` измеряет offset первого
не-тихого сэмпла и прибавляет его ко всем словам до выравнивания. Это не
меняет БД, пайплайн и экспорт.

### 3.7. Кросс-платформенность и упаковка

- Релизные сборки идут на нативных раннерах: Windows x64, Linux x64,
  Linux arm64, macOS arm64, macOS x64. Кросс-компиляции нет.
- GitHub runners содержат CMake и C++ toolchain; локальная машина без CMake
  собрать `whisper-rs` не смогла, пока CMake не был добавлен в `PATH`.
- У upstream whisper.cpp **нет стабильных CLI-артефактов**: релиз v1.9.6 не
  содержит бинарников; в `b5907` есть Ubuntu x64/arm64 и Windows, но для
  macOS — только xcframework. Поэтому оба варианта требуют собственной сборки
  под пять targets; для `externalBin` это тот же класс задачи, что сборка
  ffmpeg.
- Лицензии: whisper.cpp — MIT; модели Whisper (ggml-конверсии) — MIT;
  `whisper-rs` — Unlicense. Все совместимы с AGPL-3.0.

## 4. Причина расхождения

Причина — **поведение whisper.cpp 1.8.3**, а не путь подачи аудио:

- буфер и его длина корректны, прямое C-API ведёт себя так же, как обёртка;
- параметры декодера не влияют;
- 1.9.6 исправляет границы сегментов и token timestamps и в CLI, и в FFI;
- 1.8.3 в FFI-сборке стабильно «съедает» паузы, начиная следующий сегмент в
  конце предыдущего; из-за одинаковых пауз в `conv` это выглядит как
  постоянный сдвиг.

Остаётся неизвестным точное изменение в 1.8.3 → 1.9.6, отвечающее за это
(в 1.8.3 CLI и FFI ещё и расходятся между собой на `conv`, то есть кроме
версии есть чувствительность к сборке). Для выбора движка это не критично:
нам нужен движок, который проходит оба теста, — это 1.9.6.

## 5. Решение

**Принято:** `externalBin` — статический `whisper-cli` 1.9.6, собранный из
закреплённого исходника под каждый target, по образцу ffmpeg.

`LocalAsrClient` запускает бинарник без shell:

```text
meetingmemory-whisper -m <app_data>/models/asr/<id>.bin \
  -f <app_data>/audio/<meeting_id>.wav -l <language> -t <threads> \
  -ojf -of -
```

- stdout — JSON `transcription[].tokens[]` с offsets; парсер собирает слова по
  ведущему пробелу, использует offsets JSON уже в миллисекундах и заполняет
  `Word { text, start_ms, end_ms, confidence }`;
- stderr вычитывается и **не сохраняется** (discard, не байтовый лимит); он
  не попадает в UI/логи с путями;
- отмена и таймаут: на Unix клиент запускает процесс в отдельной группе и
  убивает группу, на Windows — только прямой дочерний процесс (`child.kill`);
  whisper-cli не создаёт дочерних процессов, поэтому этого достаточно;
- временный файл с транскриптом не создаётся (`-of -`);
- компенсация ведущей тишины **принята**: перед выравниванием ко всем словам
  прибавляется offset первого не-тихого сэмпла (см. §3.6); БД, пайплайн и
  формат экспорта не меняются;
- путь к модели строится только из каталога и app data, не из ввода WebView;
- провенанс: `meetings.asr_provider = "local-whisper"`, `asr_model = <id>`;
- модель загружается на каждый job (~0.1 с), это приемлемо для очереди с одним
  активным job.

Движок упаковывается как runtime-ресурс (source URL + SHA-256 + build flags в
`packaging/runtime-assets.json`), модели — отдельно, только по явному действию
пользователя. Это сохраняет правило «модели не бандлятся».

### 5.1. Почему не FFI сейчас

FFI технически работает, если собрать `whisper-rs-sys` против whisper.cpp
1.9.6. В spike это подтверждено, но для продукта потребуется один из вариантов:

1. форк/локальная копия `whisper-rs-sys` с 47 МБ исходников whisper.cpp
   (или их урезанной частью) и правкой `build.rs`;
2. git-зависимость от форка/PR с закреплённым rev;
3. собственная sys-обёртка с загрузкой и сборкой whisper.cpp 1.9.6.

Все три добавляют vendored C++ fork, отдельный цикл обновлений и риск
рассинхронизации с upstream. Задача прямо не предполагает продуктовый форк;
`externalBin` даёт тот же 1.9.6 без форка. Плюсы FFI (нет процесса, тёплый
контекст, abort/progress callbacks) не перевешивают стоимость поддержки форка
в v0.1.

FFI стоит пересмотреть, когда `whisper-rs` обновит vendored whisper.cpp до
1.9.x: тогда `LocalAsrClient` можно переключить с процесса на библиотеку без
изменения каталога моделей, DTO и настроек.

### 5.2. Почему не `whisper-rs` 0.16.0 как есть

- В spike 0.16.0/1.8.3 теряет паузы и сдвигает слова на 1.3–2.0 с — это
  ломает выравнивание по turn'ам, то есть главный сценарий продукта.
- `whisper-rs` отстаёт от upstream: вендорит 1.8.3, тогда как 1.9.6 даёт
  корректные позиции.
- CMake и C++ toolchain становятся обязательными для любой Rust-сборки, а не
  только для релиза.

### 5.3. Реализация в TASK-022c

- `packaging/runtime-assets.json` содержит `whisper` (1.9.6, source URL/SHA,
  static build flags) и `asrModels` (шесть моделей);
- `scripts/lib/whisper.mjs` собирает `meetingmemory-whisper-<target>` и
  проверяет, что бинарник не содержит локальный build path;
- `src-tauri/src/asr/catalog.rs` — каталог, безопасные пути
  `models/asr/<id>.bin` и SHA-256-проверка при активации с маркером
  `<id>.verified` (size+mtime), чтобы не хешировать на каждый `settings_view`;
- `src-tauri/src/asr/local.rs` — `LocalAsrClient`, runner процесса, лимиты,
  отмена, timeout, толерантный JSON-парсер и компенсация ведущей тишины;
- `src-tauri/src/settings/` — режим `local-whisper`, валидация, загрузка
  моделей и ошибки; `models_download` обобщён на ASR-каталог;
- `src-tauri/src/runtime.rs`, `queue/pipeline.rs`, `worker` — локальный
  backend в существующем пайплайне; БД, диаризация, матчинг, alignment и
  экспорт не менялись;
- Settings/Onboarding показывают режим, список моделей, размер/лицензию/RAM,
  скачивание, отмену, удаление и активную модель на RU/EN.

## 6. Последствия

- В release-пайплайн добавляется сборка whisper.cpp для пяти targets; её нужно
  кэшировать и проверять SHA-256 исходника. Это ~1 минута на target и ~3.3 МБ
  на артефакт.
- CI, `cargo test` и `tauri dev` не требуют бинарника: тесты используют
  внедряемый runner/фикстуры JSON. Смоук реального бинарника — release/TASK-023.
- Нужны `MEETINGMEMORY_WHISPER` (dev override), поиск рядом с executable и в
  `PATH` — та же схема, что у ffmpeg.
- Ошибки типизированы и не содержат URL, путей и SHA-256:
  `asr_model_missing`, `asr_model_corrupt`, `asr_model_download_*`,
  `asr_model_in_progress`, плюс ошибки процесса (`asr_engine_missing`,
  `asr_engine_failed`, `asr_timeout`).
- Формат JSON CLI — внешний контракт; парсер должен быть толерантным и
  покрытым фикстурами, как `asr/wire.rs` в TASK-009. Отдельно учесть
  zero-length первые токены (в FFI 1.9.6 `Audio` может иметь `t0 == t1`);
  при сборке слов длительность добирается до следующего токена/слова.

## 7. Риски и митигация

| Риск | Митигация |
|---|---|
| Сборка whisper.cpp под какой-то target сломается | собрать в TASK-023 на всех пяти раннерах; при провале — вернуться к ADR |
| CLI-парсер сломается при обновлении | pin source SHA, фикстуры JSON, smoke-тест на релизе |
| Процесс не завершится / зависнет | timeout на job; Unix — kill process group, Windows — kill direct child; stderr вычитывается и отбрасывается |
| Модель или аудио путь утечёт в ошибку | аргументы не логируются; ошибки — только коды; путь строится из проверенного id |
| Потеря ведущей тишины искажает таймкоды | подтверждено: измерять offset первого не-тихого сэмпла и прибавлять до выравнивания; тест на `silphrase.wav` |
| Память ~520 МБ на small | один активный job; модель не держится между встречами; в UI показать ориентировочные RAM |
| Модели большие и качаются с HF | pinned URL + SHA-256 + размер + лицензия; явное действие; `.part`, отмена, атомарное переименование (переиспользовать TASK-022) |
| Нет GPU | CPU-only по условию задачи; RTF ~0.2 для small на 12 CPU, на слабом ноутбуке будет медленнее — предупредить в UI |
| Linux/Windows CLI линкует libgomp/vcomp | собрать с `-DGGML_OPENMP=OFF` для релиза либо включить runtime в зависимости пакета; проверить в TASK-023 |
| Будущий апгрейд whisper.cpp меняет JSON/timestamps | держать фикстуры и smoke на `segtest`/`conv`; обновлять ADR при смене версии |

## 8. Открытые вопросы

1. Точный список моделей и URL/SHA-256 (tiny, base, small, medium,
   large-v3-turbo, large-v3) — этап 2, с проверкой лицензий и размеров.
2. Нужен ли прогрев/кэш модели между job'ами (сейчас загрузка ~0.1 с, не
   критично).
3. Поведение на длинных записях (>30 мин): CLI сам режет на 30-секундные
   окна; проверить RTF и таймауты на TASK-023.
4. Windows: статический CRT (`/MT`) или системный vcruntime; проверить в
   TASK-023.
5. Точное изменение 1.8.3 → 1.9.6, исправившее границы сегментов; не влияет
   на выбор, но полезно для будущего апгрейда.
6. Когда `whisper-rs` обновит vendored whisper.cpp до 1.9.x — пересмотреть
   FFI как замену процессу.

## 9. Evidence

Синтетика:

```text
espeak-ng -v en -w en.wav "This is a synthetic speech test..."
ffmpeg -i en.wav -ar 16000 -ac 1 -c:a pcm_s16le en16.wav

# segtest: 0–1.498 с речь, 1.498–3.998 с тишина, 3.998–6.007 с речь
# conv: паузы 2.280–3.689, 6.199–7.624, 10.488–11.897 с
```

Silencedetect:

```text
segtest: silence_start 1.498063, silence_end 3.997937
conv:    silence_start 2.280063, silence_end 3.689437
         silence_start 6.199250, silence_end 7.623500
         silence_start 10.487563, silence_end 11.897250
```

Путь аудио:

```text
segtest: samples=96117 audio_ms=6007 first_non_silent_ms=Some(0)
conv:    samples=245850 audio_ms=15365 first_non_silent_ms=Some(13)
f32 SHA-256 (hound-подобная конвертация и ffmpeg): 3be2a4a0…b72d6
```

CLI 1.9.6, `segtest.wav`:

```text
0–1640   Alfa Bravo, Charlie.
4020–5520 Veltoreco Foxtrot.
```

FFI 1.8.3 (`whisper-rs` 0.16.0), `segtest.wav`:

```text
0–2000   Alpha Bravo Charlie
2000–6000 Delta Echo Fox Trot
```

FFI 1.9.6 (локальный patch), `segtest.wav`:

```text
0–2000   Alpha Bravo Charlie
4000–6000 Delta Echo Fox Trot
```

CLI 1.9.6, `conv.wav`:

```text
0–3640    The project meeting starts at time.
3640–7620 Audio normalization is ready for review.
7620–11880 Speaker normalization runs on the local machine.
11880–14760 Word time stamps must match the speaker turns.
```

FFI 1.8.3, `conv.wav`:

```text
0–2320    The project meeting starts at time.
2320–6280 Audio normalization is ready for review.
6280–10500 Speaker normalization runs on the local machine.
10500–15000 Word time stamps must match the speaker turns.
```

FFI 1.9.6, `conv.wav`:

```text
0–2320    The project meeting starts at time.
3660–6280 Audio normalization is ready for review.
7600–10500 Speaker normalization runs on the local machine.
11880–15000 Word time stamps must match the speaker turns.
```

Ведущая тишина:

```text
silphrase.wav: first_non_silent_ms=2014
CLI 1.9.6: segment 0–3660, token ' Hello' 0–390
FFI 1.9.6: segment 0–200,  word Hello 0–380
```

Русский (синтетика `ru16.wav`; эталонных границ слов нет, проверялось
наличие и монотонность таймкодов, а не WER):

```text
FFI/CLI 1.9.6, сегмент 0–3840, токены с offsets:
 30–110 ' Пр', 120–240 'ом', ... 3210–3800 'Георг.'
```

Текст espeak-на-русском распознаётся плохо (ожидаемо для синтетического TTS),
но token timestamps присутствуют, монотонны и покрывают всю реплику. Отдельного
эталона word-level для русского в spike не было; это честно ограничивает
evidence. Английские `segtest`/`conv` выше имеют известные границы фраз.

Сборка:

```text
whisper-rs: Finished `release` profile [optimized] in 30.92s
            wall_s=30.95 maxrss_kb=503032
CLI 1.9.6:  wall_s=50.62 maxrss_kb=581420
            build/bin/whisper-cli 3.3M
```

RTF/RSS (small q5_1, 51.3 с, 4 потока):

```text
whisper-rs: model_load_ms=125 inference_ms=10260 rtf=0.2001 rss_kb=531172
CLI 1.9.6:  total time = 11234.38 ms wall_s=11.29 rss_kb=516060
```

SHA-256 закреплённого исходника whisper.cpp 1.9.6:

```text
7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445  v1.9.6.tar.gz
```

Модели и аудио в git не добавлены; spike-код лежит в `spike/asr-engine/`.
