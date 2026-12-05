# MeetingMemory

[![CI](https://github.com/Spock5618/meetingmemory/actions/workflows/ci.yml/badge.svg)](https://github.com/Spock5618/meetingmemory/actions/workflows/ci.yml)
[![License: AGPL-3.0-only](https://img.shields.io/badge/license-AGPL--3.0--only-blue.svg)](LICENSE)

**Локальные транскрипты встреч, которые помнят спикеров.**

[English version](README.md)

MeetingMemory — десктоп-приложение, которое превращает записи созвонов в
структурированные транскрипты, где один и тот же человек сохраняет один и
тот же ID спикера во всех записях. Транскрипция здесь — заменяемый
компонент, а ценность продукта — локальный реестр голосов и слой
сопоставления.

> **Статус: ранний pre-release.** Опубликованного релиза пока нет. В
> репозитории уже есть оболочка приложения, локальная SQLite-схема v1 с
> репозиториями, Rust-модуль импорта и нормализации аудио, ASR-адаптер к
> OpenAI-совместимому endpoint, локальная ONNX-диаризация, Rust-матчинг с
> реестром голосов, Rust-модуль выравнивания слов и записи реплик,
> persistent-очередь, retention аудио, первый UI встреч (импорт, список,
> карточка, транскрипт, проигрывание), фоновый воркер, проектирование
> идентичности спикеров и фундамент CI/документации. План — в
> [PROJECT.md](PROJECT.md), задачи — в [`tasks/`](tasks/).

## Идея: устойчивые личности спикеров

Обычные инструменты транскрипции размечают спикеров заново на каждой
встрече: `SPEAKER_00`, `speaker_0`, `A`. Эти метки не переносятся на
следующую запись и меняются при смене ASR-провайдера.

MeetingMemory проектируется вокруг другого контракта: у человека есть один
стабильный глобальный ID, например `spk_0007`, во всех встречах. Планируемый
локальный пайплайн:

```text
запись
  ├─ ASR (OpenAI-совместимый endpoint): текст + таймкоды слов
  └─ локальная диаризация: кто когда говорил
        └─ эмбеддинг голоса на каждый кластер спикера
              └─ локальный реестр голосов → spk_0007
                    └─ транскрипт, выровненный по репликам
                          └─ экспорт JSON / Markdown
```

Диаризация и эмбеддинги спикеров работают локально на уровне Rust-модуля.
Rust-модуль идентичности регистрирует кластеры диаризации в SQLite и
сопоставляет центроиды с локальным реестром голосов, выдавая стабильные
`spk_XXXX` одной транзакцией. Rust-модуль выравнивания назначает слова ASR
(или сегменты провайдера как fallback) turn'ам диаризации и заменяет
`segments` встречи одной транзакцией. Persistent-очередь держит один pipeline
job на встречу с прогрессом и ретраями, а Rust-модуль retention удаляет
просроченное нормализованное аудио (по умолчанию через 7 дней, `0` выключает
автоудаление), сохраняя транскрипт, сегменты и эмбеддинги. TASK-015 добавил
первые Tauri-команды и единственный фоновый поток-воркер: десктопный UI умеет
импортировать запись, запускать и отменять обработку, следить за прогрессом,
открывать карточку встречи, читать транскрипт и проигрывать нормализованное
аудио с перемоткой по клику. ASR-провайдер остаётся заменяемым, поэтому его
смена не уничтожает историю спикеров. Проектирование и измеренные
компромиссы — в
[`docs/adr/0001-speaker-stack.md`](docs/adr/0001-speaker-stack.md),
[`docs/adr/0002-identity-in-rust.md`](docs/adr/0002-identity-in-rust.md),
[`docs/adr/0003-word-alignment-in-rust.md`](docs/adr/0003-word-alignment-in-rust.md),
[`docs/adr/0004-queue-in-rust.md`](docs/adr/0004-queue-in-rust.md),
[`docs/adr/0005-audio-retention-in-rust.md`](docs/adr/0005-audio-retention-in-rust.md),
[`docs/adr/0006-ui-commands-and-worker.md`](docs/adr/0006-ui-commands-and-worker.md) и
[`docs/speaker-identity.md`](docs/speaker-identity.md).

## Что планируется в v0.1

- Импорт распространённых аудио- и видеозаписей.
- ASR через OpenAI-совместимый endpoint (основная цель — локальный endpoint).
- Локальная диаризация и эмбеддинги спикеров.
- Сопоставление с локальным реестром голосов и стабильные ID `spk_XXXX`.
- Экран проверки: прослушать вырезку, присвоить имя, слить или разделить
  кластеры.
- Экспорт транскрипта в JSON и Markdown как контракт для собственных агентов
  пользователя.

## Чего не будет в v0.1

- Встроенных саммари, решений и задач. Транскрипты экспортируются для
  агента пользователя; анализ внутри приложения — более поздняя
  опциональная функция.
- Облачного хранилища, аккаунтов и телеметрии.
- Заявления «лучший ASR». Провайдер ASR намеренно заменяем.
- Поиска, интеграций с Notion/Confluence, глоссария и hotwords — это
  возможные будущие версии, а не текущее поведение.

## Текущий скриншот

![Стартовый экран MeetingMemory](docs/assets/start-screen.png)

*На скриншоте — ранний каркас с переключением RU/EN. Текущая сборка добавляет
экран импорта, список встреч, карточку с транскриптом и плеером; реальных
данных встреч, имён и аудио в репозитории нет.*

## Технологии

- **Tauri 2** — оболочка, **React 19**, **TypeScript**, **Vite**.
- **Tailwind CSS 4** и компоненты **shadcn/ui**.
- **zustand** для состояния клиента и **react-i18next** для интерфейса
  RU/EN.
- **Rust** для тяжёлых локальных вычислений. Локальный слой **SQLite v1**
  реализован на `rusqlite` (bundled) и `rusqlite_migration`. Импорт
  аудио/видео использует системные **`ffmpeg`/`ffprobe`** и приводит запись к
  mono/16 kHz PCM WAV. **ASR-адаптер** обращается к OpenAI-совместимому
  endpoint через `reqwest` и `rustls`/ring и выключен без явной настройки.
  **ONNX Runtime** (`ort`, динамическая загрузка) выполняет сегментацию
  pyannote и эмбеддинги WeSpeaker; модели и сама библиотека пока поставляются
  локально и не бандлятся. **Rust-модуль идентичности** считает косинусное
  сходство с профилями в SQLite и одной транзакцией пишет кластеры, людей,
  профили и историю связей. **Rust-модуль выравнивания** назначает слова или
  fallback-сегменты провайдера turn'ам, собирает реплики и атомарно заменяет
  их в SQLite. **Rust-очередь** хранит pipeline job'ы с прогрессом, ретраями
  и восстановлением после рестарта. **Rust-модуль retention** удаляет
  просроченные WAV из app-data каталога `audio/` (по умолчанию 7 дней, `0`
  выключает) и очищает `audio_path`, не трогая транскрипт и эмбеддинги.
  TASK-015 добавил **слой Tauri-команд** с безопасными camelCase-DTO и
  стабильными кодами ошибок, единственный **фоновый поток-воркер** для
  очереди, системный выбор файла через `tauri-plugin-dialog`, ID встреч на
  `uuid` и **asset protocol** Tauri со scope `$APPDATA/audio/**` для
  проигрывания.
- Всё проектируется для локальной работы; облачных зависимостей в ядре нет.
  База и нормализованное аудио создаются в app-data каталоге платформы и не
  попадают в git или экспорт.

Подробнее: [PROJECT.md](PROJECT.md),
[docs/adr/0001-speaker-stack.md](docs/adr/0001-speaker-stack.md),
[docs/adr/0002-identity-in-rust.md](docs/adr/0002-identity-in-rust.md),
[docs/adr/0003-word-alignment-in-rust.md](docs/adr/0003-word-alignment-in-rust.md),
[docs/adr/0004-queue-in-rust.md](docs/adr/0004-queue-in-rust.md),
[docs/adr/0005-audio-retention-in-rust.md](docs/adr/0005-audio-retention-in-rust.md),
[docs/adr/0006-ui-commands-and-worker.md](docs/adr/0006-ui-commands-and-worker.md).

## Начало работы

### Требования

- **Node.js 24** (см. `.nvmrc`; `engines.node` требует `>=24`).
- **Rust stable** с `rustfmt` и `clippy` (см. `rust-toolchain.toml`).
- **`ffmpeg` и `ffprobe`** в `PATH` для импорта аудио/видео. Для
  распространения используйте LGPL-сборку; приложение пока не бандлит ffmpeg.
- **Опционально для локальной диаризации:** разделяемая библиотека ONNX
  Runtime и два ONNX-файла моделей (pyannote segmentation-3.0 и WeSpeaker
  ResNet34-LM). Они пока не бандлятся; см. раздел ниже.
- **Системные зависимости Tauri 2** для вашей платформы:
  <https://v2.tauri.app/start/prerequisites/>.

Для Debian/Ubuntu:

```bash
sudo apt update
sudo apt install libwebkit2gtk-4.1-dev build-essential curl wget file \
  libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev ffmpeg
```

Для Fedora и Arch установите эквивалентные пакеты разработки WebKitGTK 4.1,
GTK, OpenSSL, AppIndicator и ffmpeg для вашего релиза. Набор пакетов в Linux
зависит от дистрибутива; источник истины — страница предварительных
требований Tauri. На Windows и macOS установите ffmpeg через пакетный
менеджер (`winget`, `brew` или готовую сборку) и убедитесь, что `ffmpeg` и
`ffprobe` доступны в `PATH`.

### Запуск приложения

```bash
npm ci
npm run tauri dev
```

Откроется окно `MeetingMemory`. Основной экран — master-detail: импортируйте
запись кнопкой или перетащите файл в окно, следите за прогрессом обработки в
списке слева и открывайте карточку встречи со спикерами, транскриптом и
аудиоплеером. Без настройки ASR/диаризации список и импорт работают, а баннер
объясняет, почему обработка заблокирована.

Только frontend:

```bash
npm run dev
```

### Опциональный ASR-endpoint

Rust-адаптер ASR реализован. Он выключен, пока не задан
`MEETINGMEMORY_ASR_URL`; настройка пока только через переменные окружения —
экрана настроек нет. Пример для локального OpenAI-совместимого сервера:

```bash
export MEETINGMEMORY_ASR_URL=http://127.0.0.1:8000/v1
export MEETINGMEMORY_ASR_MODEL=whisper-1
# опционально: MEETINGMEMORY_ASR_LANGUAGE=ru
# опционально: MEETINGMEMORY_ASR_API_KEY=...  (только в памяти; не SQLite и не логи)
npm run tauri dev
```

Открытый `http` разрешён только для loopback; удалённые endpoint'ы должны
использовать `https`. Провайдер и endpoint по умолчанию не выбираются, и без
этой настройки аудио никуда не отправляется. Ключ пока не сохраняется —
хранилище в OS keychain будет отдельной задачей.

### Опциональная локальная диаризация

Rust-модуль диаризации реализован. Он настраивается только через переменные
окружения (экрана настроек пока нет) и выключен, пока не заданы оба пути к
моделям. ONNX Runtime загружается динамически из `ORT_DYLIB_PATH`, поэтому
сборка ничего не скачивает.

```bash
export ORT_DYLIB_PATH=/path/to/libonnxruntime.so        # .dylib на macOS, .dll на Windows
export MEETINGMEMORY_DIARIZATION_SEGMENTATION_MODEL=/path/to/pyannote-segmentation-3.0.onnx
export MEETINGMEMORY_DIARIZATION_EMBEDDING_MODEL=/path/to/wespeaker-resnet34-lm.onnx
# опционально: MEETINGMEMORY_DIARIZATION_THREADS=4
npm run tauri dev
```

Все пути к моделям локальные; ничего не скачивается. Модели и ONNX Runtime
пока не бандлятся, и модуль никуда не отправляет аудио. Результат —
типизированный `Diarization` (turn'ы, центроиды и `quality` кластеров).
Rust-модуль идентичности умеет регистрировать этот результат в SQLite и
сопоставлять с реестром голосов, а Rust-модуль выравнивания — превращать
`Transcription` и эти turn'ы в записанные `segments`. Rust-модуль `queue`
ведёт persistent-очередь пайплайна: прогресс по стадиям, ретраи с backoff,
cooperative-отмену и восстановление прерванных job'ов при старте. TASK-015
добавил фоновый воркер и кнопки запуска/отмены в карточке встречи, поэтому
настроенная установка может обработать запись end-to-end.

### Очередь и пайплайн

`queue` хранит один активный `pipeline` job на встречу, проводит его через
`preparing → transcribing → diarizing → matching → aligning → done` и
синхронизирует `meetings.status`. Упавший прогон повторяется дважды — всего не
больше трёх попыток — с экспоненциальной задержкой от 30 секунд; после этого
job и встреча получают `failed`. Job'ы, оставшиеся `running` после падения, возвращаются в очередь
при старте приложения. Пайплайн переиспользует уже зарегистрированные
кластеры спикеров, поэтому ретраи не создают дублей людей и профилей. Тесты
используют синтетические транскрипции и диаризации; для реального прогона
нужны настроенный ASR endpoint и ONNX-модели.

### Retention аудио

`retention` хранит настройку `audio_retention_days` (по умолчанию 7 дней,
`0` выключает автоудаление) и удаляет нормализованный WAV, когда
`audio_delete_after` встречи истёк, встреча находится в `ready` или
терминальном `failed`, а активного job нет. `imported` и `processing`
пропускаются: пайплайну ещё нужно аудио. После успешного удаления или
подтверждённого отсутствия файла `audio_path` очищается, но транскрипт,
сегменты, эмбеддинги, профили, люди и история остаются. Orphan-скан убирает
`audio/<id>.wav` без ссылки в БД и `.wav.part` старше 24 часов. Путь строится
из проверенного `meeting_id`, поэтому symlink, каталоги и внешние файлы не
затрагиваются. Cleanup выполняется при старте приложения best-effort;
Tauri-команд, UI и фонового таймера пока нет, а split после удаления аудио
недоступен до повторного импорта.

### Встречи, транскрипт и проигрывание

- Импорт одного файла через системный диалог или drag-and-drop. Исходный файл
  не меняется; нормализованный mono/16 kHz WAV пишется в app-data каталог
  `audio/`.
- Список показывает заголовок, дату, длительность, статус, прогресс, стадию и
  попытки. Он опрашивает БД раз в секунду только при активной обработке.
- После импорта обработка запускается автоматически, если настроены ASR и
  диаризация. Иначе встреча остаётся `imported` с кнопкой запуска и
  локализованным баннером.
- Карточка показывает метаданные, кластеры спикеров (имена или локальные
  метки), ASR-провайдера/модель, дедлайн retention аудио и транскрипт. Клик по
  реплике перематывает плеер и подсвечивает активную строку.
- Аудио отдаётся через asset protocol Tauri со scope `$APPDATA/audio/**`.
  После удаления WAV по retention плеер заменяется сообщением, а транскрипт
  остаётся доступен.
- Отмена останавливает job между стадиями; текущий ASR-запрос или ONNX-проход
  не прерывается.

### Проверки

Те же frontend-проверки запускаются локально и в CI:

```bash
npm run ci
```

Отдельные проверки:

```bash
npm run lint
npm run typecheck
npm run test
npm run i18n:check
npm run build
```

Проверки Rust:

```bash
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path src-tauri/Cargo.toml --all-targets
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
```

Rust-тесты используют in-memory SQLite и только синтетические данные
`Person A/B/C`. Тесты retention работают на временных каталогах с пустыми
файлами и синтетическими именами и не трогают реальные записи. Тесты импорта
генерируют короткий синтетический WAV и
требуют `ffmpeg`/`ffprobe`; без них интеграционные тесты пропускаются.
Тесты ASR используют локальный loopback HTTP-мок и не обращаются к внешним
сервисам.

Проверка сборки Linux без установочных пакетов:

```bash
npm run tauri build -- --no-bundle
```

## Структура репозитория

```text
src/                 React UI, компоненты, i18n, zustand store
src/core/            Граница чистого TypeScript (пока заглушки)
src-tauri/           Оболочка Tauri/Rust, SQLite, импорт аудио, ASR,
                     диаризация, identity/матчинг, выравнивание, очередь,
                     retention, команды, фоновый воркер
docs/                Спецификация идентичности, ADR, JSON Schema, ассеты
docs/assets/         Скриншоты для README
tasks/               Описания задач и результаты
scripts/             Служебные проверки (i18n)
spike/               Одноразовый spike-код; в продукт не импортируется
.github/             CI и шаблоны для контрибьюторов
```

## Документация

- [PROJECT.md](PROJECT.md) — план продукта, архитектура, приватность,
  roadmap.
- [docs/adr/0001-speaker-stack.md](docs/adr/0001-speaker-stack.md) — стек
  локальной диаризации и эмбеддингов, включая обзор лицензий.
- [docs/adr/0002-identity-in-rust.md](docs/adr/0002-identity-in-rust.md) —
  почему матчинг и регистрация реестра живут в Rust.
- [docs/adr/0003-word-alignment-in-rust.md](docs/adr/0003-word-alignment-in-rust.md) —
  почему выравнивание слов и запись реплик живут в Rust.
- [docs/adr/0004-queue-in-rust.md](docs/adr/0004-queue-in-rust.md) — почему
  persistent-очередь и пайплайн живут в Rust.
- [docs/adr/0005-audio-retention-in-rust.md](docs/adr/0005-audio-retention-in-rust.md) —
  почему retention аудио и cleanup живут в Rust и как файлы удаляются
  безопасно.
- [docs/adr/0006-ui-commands-and-worker.md](docs/adr/0006-ui-commands-and-worker.md) —
  почему мост команд и фоновый воркер живут в Rust, почему прогресс идёт
  polling'ом и как DTO и проигрывание не выдают пути.
- [docs/speaker-identity.md](docs/speaker-identity.md) — модель личности
  спикера, пороги, правила merge/split.
- [docs/core-identity.md](docs/core-identity.md) — языко-независимый контракт
  идентичности (реализован в Rust; `src/core/identity` — заглушка).
- [docs/schemas/README.md](docs/schemas/README.md) — JSON Schema транскрипта
  и реестра с синтетическими примерами.
- [tasks/](tasks/) — задачи реализации и их статус.

## Участие

Мы рады вкладу. Перед pull request прочитайте
[CONTRIBUTING.md](CONTRIBUTING.md). Проект использует
[Developer Certificate of Origin](https://developercertificate.org/) (DCO), а
не CLA: подписывайте коммиты через `git commit -s`.

Для сообщений об уязвимостях **не** открывайте публичный issue. Следуйте
[SECURITY.md](SECURITY.md) и используйте приватный канал GitHub Security
Advisories.

Правила поведения — [Contributor Covenant 2.1](CODE_OF_CONDUCT.md).

## Приватность

MeetingMemory проектируется так, чтобы записи, транскрипты и голосовые
эмбеддинги оставались на устройстве пользователя. Аккаунт, телеметрия и
облачный backend не входят в ядро. Текущая политика и правила работы с
данными — в [PROJECT.md §7](PROJECT.md#7-безопасность-и-приватность) и
[SECURITY.md](SECURITY.md).

## Лицензия

MeetingMemory распространяется под **GNU Affero General Public License
v3.0 only**. Канонический текст — [LICENSE](LICENSE). Атрибуция третьих
сторон — в [NOTICE](NOTICE) и
[THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).

Copyright (C) 2026 MeetingMemory contributors.
