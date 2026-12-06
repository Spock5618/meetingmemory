# ASR engine spike (TASK-022c)

Одноразовый probe для выбора движка локального ASR. Не продуктовый код.
Решение и цифры — `docs/adr/0013-local-asr-engine.md`.

## Что делает

Загружает ggml-модель Whisper через `whisper-rs` 0.16.0, читает mono/16 kHz
WAV, печатает сегменты, слова с миллисекундными таймкодами, RTF и RSS-числа.

```bash
cargo build --release
./target/release/asr-engine-probe <model.bin> <audio.wav> <lang> [threads]
```

## Зависимости сборки

- Rust 1.88+;
- CMake и C++17 compiler (prerequisite `whisper-rs-sys`; в CI/на GitHub
  runners CMake уже есть);
- опционально libclang для bindgen; без него используется bundled
  `bindings.rs`.

## Синтетические данные

Реальные записи и голоса не используются. Речь генерируется `espeak-ng`,
нормализуется `ffmpeg` в mono/16 kHz/`pcm_s16le`. Модели скачиваются в
`/tmp` и в git не попадают.

```bash
espeak-ng -v en -w en.wav "This is a synthetic speech test..."
ffmpeg -i en.wav -ar 16000 -ac 1 -c:a pcm_s16le en16.wav
```

Контрольный пример с паузами: «alpha bravo charlie» + 2 с тишины +
«delta echo foxtrot»; вторая фраза должна начинаться на 3.98 с. На этом тесте
`whisper-rs` 0.16.0 (vendored whisper.cpp 1.8.3) сжимает таймлайн, а
whisper.cpp 1.9.6 — и CLI, и FFI — сохраняет абсолютные позиции. Причина
изолирована в ADR 0013.

## Проверка FFI против whisper.cpp 1.9.6

Это spike-only проверка; продуктовый форк не создаётся. `whisper-rs-sys`
0.15.0 вендорит 1.8.3, поэтому для теста нужна локальная копия крейта:

1. распаковать `whisper-rs-sys` 0.15.0 из crates.io;
2. заменить в ней `whisper.cpp/` на исходники whisper.cpp 1.9.6;
3. в `build.rs` вернуть `Some("1.9.6")` из `get_whisper_cpp_version` (в 1.9.6
   версия вынесена в `WHISPER_VERSION_*`);
4. добавить `[patch.crates-io] whisper-rs-sys = { path = "<локальная копия>" }`
   и собрать.

Путь к локальной копии в репозиторий не коммитится. Результат: сегменты
`0–200, 400–600` на `segtest` и слова второй фразы на 4.0 с — совпадает с
CLI 1.9.6.
