# spike/ — одноразовый PoC для TASK-001

Код здесь **не является продуктовым** и не переносится в приложение. Он нужен
только чтобы получить честные цифры для `docs/adr/0001-speaker-stack.md`.
Результаты — в ADR; машинные артефакты — в `spike/out/` (в git не попадают).

## Что сравнивается

| Стек | Сегментация | Эмбеддинги | Кластеризация |
|---|---|---|---|
| `pyannote` | pyannote/segmentation-3.0 (PyTorch) | WeSpeaker ResNet34-LM (PyTorch) | VBx + PLDA (внутри pyannote 4) |
| `onnx-wespeaker` | pyannote/segmentation-3.0 → ONNX | WeSpeaker ResNet34-LM → ONNX | AHC, cosine, average linkage |
| `onnx-campplus` | то же | 3D-Speaker CAM++ (en, VoxCeleb) → ONNX | то же |
| `onnx-eres2netv2` | то же | 3D-Speaker ERes2NetV2 (zh-cn) → ONNX | то же |
| `sherpa-wespeaker` | pyannote/segmentation-3.0 → ONNX | WeSpeaker ResNet34-LM → ONNX | встроенная в sherpa-onnx (C++ CLI) |

`pyannote` — только baseline качества: он требует Python в рантайме и по
умолчанию включает телеметрию (см. ADR).

## Данные

В репозиторий не попадают. Ожидаемая раскладка (всё в `data/`, игнорируется git):

```
data/audio/meeting-a.wav        16 kHz mono, ~59 мин
data/audio/meeting-b.wav        16 kHz mono, ~65 мин
data/ref/meeting-a.diarization.json   эталонные turn'ы старого пайплайна
data/ref/meeting-a.speakers.json      имена локальных кластеров
data/ref/meeting-b.*
data/ref/aliases.json                 ручное сведение дублей кластеров
```

Записи — два созвона одной команды с четырьмя общими участниками. Имена,
эмбеддинги и аудио в git не коммитятся.

## Установка

```bash
python3 -m venv .venv
.venv/bin/pip install -U pip
.venv/bin/pip install torch==2.10.0 torchaudio==2.10.0 \
    --index-url https://download.pytorch.org/whl/cpu
.venv/bin/pip install -r spike/requirements.txt
```

Модели (в `spike/models/`, игнорируется git):

```bash
cd spike/models
base=https://github.com/k2-fsa/sherpa-onnx/releases/download
curl -LO $base/speaker-segmentation-models/sherpa-onnx-pyannote-segmentation-3-0.tar.bz2
tar xjf sherpa-onnx-pyannote-segmentation-3-0.tar.bz2
curl -LO $base/speaker-recongition-models/wespeaker_en_voxceleb_resnet34_LM.onnx
curl -LO $base/speaker-recongition-models/3dspeaker_speech_campplus_sv_en_voxceleb_16k.onnx
curl -LO $base/speaker-recongition-models/3dspeaker_speech_eres2netv2_sv_zh-cn_16k-common.onnx
```

C++ CLI sherpa-onnx (для замера production-реализации, в `spike/bin/`):

```bash
cd spike/bin
curl -LO https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.3/sherpa-onnx-v2.0.3-linux-x64-shared.tar.bz2
tar xjf sherpa-onnx-v2.0.3-linux-x64-shared.tar.bz2
```

## Запуск

Все замеры — CPU, 4 потока. RTF замеряется без параллельной нагрузки.

```bash
# pyannote baseline (телеметрия выключена!)
PYANNOTE_METRICS_ENABLED=false .venv/bin/python spike/pyannote_run.py \
    --audio data/audio/meeting-a.wav --out spike/out/pyannote --threads 4

# собственный ONNX-пайплайн (сегментация + эмбеддинги + AHC)
.venv/bin/python spike/onnx_diarize.py \
    --audio data/audio/meeting-a.wav --out spike/out/onnx-wespeaker \
    --embedding spike/models/wespeaker_en_voxceleb_resnet34_LM.onnx \
    --threads 4 --cluster-threshold 0.5

# быстрый повтор с другим эмбеддингом: переиспользовать сегментацию
.venv/bin/python spike/onnx_diarize.py \
    --audio data/audio/meeting-a.wav --out spike/out/onnx-campplus \
    --embedding spike/models/3dspeaker_speech_campplus_sv_en_voxceleb_16k.onnx \
    --threads 4 --cluster-threshold 0.5 \
    --reuse-segments spike/out/onnx-wespeaker/meeting-a.segments.json

# sherpa-onnx CLI
.venv/bin/python spike/sherpa_cli.py \
    --audio data/audio/meeting-a.wav --out spike/out/sherpa-wespeaker \
    --threads 4 --threshold 0.5 --tag sherpa

# метрики: DER, контрольные отрезки, стабильность ID, ложные матчи
.venv/bin/python spike/evaluate.py

# нарезка 12 контрольных отрезков на запись + лист для ручной проверки
.venv/bin/python spike/export_control_clips.py   # data/control/annotation.csv
```

`evaluate.py` может читать реестр старого проекта (read-only) через
`--registry <path>` — только для проверки совместимости эмбеддингов. Это не
зависимость продукта, только тест; без флага проверка пропускается.

## Короткие фикстуры (TASK-001b)

Полные записи по 59–65 минут слишком дороги для итераций. `make_fixtures.py`
нарезает из них три короткие фикстуры по эталонной диаризации:

| Фикстура | Источник | Что проверяет |
|---|---|---|
| `fix-a` | meeting-a, 10 мин | галерея из трёх человек |
| `fix-b` | meeting-b, 5 мин | стабильность ID, другой микрофон |
| `fix-new` | meeting-b, 4 мин | новый человек против галереи |

```bash
.venv/bin/python spike/make_fixtures.py
for f in fix-a fix-b fix-new; do
  .venv/bin/python spike/onnx_diarize.py --audio data/audio/$f.wav \
      --out spike/out/fixtures/onnx-wespeaker --threads 4 --cluster-threshold 0.5
done
.venv/bin/python spike/evaluate_fixtures.py

# короткие клипы (3–5 с) для ручной разметки, по 3 на человека
.venv/bin/python spike/export_control_clips.py \
    --meetings fix-a,fix-b,fix-new --per-speaker 3 --max-len 5

# страница для прослушивания: плеер, выбор человека, подсказка из реестра
.venv/bin/python spike/annotate_server.py \
    --registry ~/projects/meeting-worker/data/speakers
# открыть http://127.0.0.1:8765

# только автопроверка меток по эмбеддингам реестра (без сервера)
.venv/bin/python spike/annotate_server.py \
    --registry ~/projects/meeting-worker/data/speakers --report
```

`annotate_server.py` отдаёт локальную страницу: клип играется в браузере,
рядом — эталон и top-3 подсказки из реестра, внизу — кнопки людей и заметка.
Enter — эталон верен, 1–4 — другой человек, S — пропуск, B — назад. Ответы
пишутся в `data/control/annotation.csv` после каждого клипа.
Подсказки кешируются в `data/control/hints.json` (вне git). `--report`
показывает таблицу «клип → top-1 реестра → эталон» без запуска сервера.
Реестр построен по ручным назначениям (`speakers assign`), поэтому это
содержательная автопроверка, но не замена прослушиванию.

`evaluate_fixtures.py` меряет DER/точность, стабильность ID, ложные матчи и
делает sweep порога/порога margin. Результаты — в `spike/RESULTS.md`.

## Ограничения

- Эталон — ручные назначения спикеров в `meeting-worker`: профили создаются
  командой `speakers assign` (человек слушает кластер и задаёт имя), встречи
  сопоставляются с реестром автоматически (`identify`). Имена спикеров —
  человеческое решение, границы реплик — pyannote. 24 коротких клипа в
  `data/control/` — выборочный spot-check, не блокер.
- Две записи, четыре общих участника, один домен (рабочие созвоны, русский).
- Нет проверки на Windows/macOS: зафиксирована только доступность сборок.
- `nemo_en_titanet_small.onnx` скачан для аудита размера/лицензии, в замеры
  не включён (другой фронтенд: mel-спектрограмма NeMo, не kaldi-fbank).
