# TASK-022g — IMPL: ONNX Runtime 1.23 и согласование с крейтом `ort`

Status: DONE — влит вместе с TASK-022c, merge `0275e5d`.
Type: IMPL (упаковка runtime-ресурсов; схема БД, пайплайн диаризации/матчинга
и формат экспорта не меняются)
Dependencies: TASK-010 (диаризация), TASK-022 (runtime assets)
Priority: блокирует ручную проверку TASK-022c, затем TASK-022b, TASK-023,
TASK-024

## Цель

Согласовать версию ONNX Runtime с крейтом `ort` и вернуть рабочую локальную
диаризацию в собранном приложении.

## Причина

На ручной проверке TASK-022c диаризация падала:

```text
ModelLoad("graph_optimization_level is not valid")
```

Из этого состояния `runtime` выставляет `RuntimeIssue::ModelUnavailable`, и UI
показывает «Модель недоступна.» (`src/i18n/locales/ru.json`, `model_unavailable`).

Механизм: `ort = "2.0.0-rc.15"` маппит
`GraphOptimizationLevel::Level3` в `ORT_ENABLE_LAYOUT = 3`
(`ort-sys-2.0.0-rc.15/src/lib.rs:439`), а этот уровень появился только в ONNX
Runtime 1.23. Репозиторий запинен на ONNX Runtime **1.22.0** с feature
`api-22`, а `src-tauri/src/diarize/onnx.rs` явно просит `Level3`. ORT 1.22
отвергает значение 3.

Воспроизведено:

```text
# встроенный ORT 1.22 из src-tauri/resources
ModelLoad("graph_optimization_level is not valid")   -> FAILED

# системный ORT 1.23
duration_ms=22049 turns=4 clusters=2 dim=256 ...     -> ok
```

CI это не ловит: интеграционный тест диаризации помечен `#[ignore]`, остальные
тесты работают на моках, а `assets:verify` проверяет наличие файлов, не сессию.

Выбор пользователя: обновить пин ONNX Runtime до 1.23, а не менять код
диаризации и не понижать крейт.

## Объём

1. `packaging/runtime-assets.json`: `onnxruntime.version = "1.23.2"`,
   `apiVersion = 23`, обновить все пять targets.
   - Источник — официальные wheel'ы PyPI, как сейчас: `cp312`, `sha256`,
     `size`, `member`, `fileSha256`, `fileSize`, `dest`.
   - `x86_64-pc-windows-msvc` — `onnxruntime-1.23.2-cp312-cp312-win_amd64.whl`.
   - `x86_64-unknown-linux-gnu` —
     `onnxruntime-1.23.2-cp312-cp312-manylinux_2_27_x86_64.manylinux_2_28_x86_64.whl`.
   - `aarch64-unknown-linux-gnu` —
     `onnxruntime-1.23.2-cp312-cp312-manylinux_2_27_aarch64.manylinux_2_28_aarch64.whl`.
   - macOS: в 1.23 **нет universal2**, отдельные колёса —
     `...-macosx_13_0_arm64.whl` для `aarch64-apple-darwin` и
     `...-macosx_13_0_x86_64.whl` для `x86_64-apple-darwin`. Проверить, что
     `dest`/`member` дают `resources/ort/libonnxruntime.dylib` и что
     `resolve_ort_dylib` в `src-tauri/src/runtime.rs` его находит.
2. `src-tauri/Cargo.toml`: у `ort` заменить feature `api-22` на `api-23`
   (версия крейта не меняется).
3. `scripts/verify-runtime-assets.mjs`: добавить guard, который падает, если
   `manifest.onnxruntime.apiVersion` не совпадает с `api-XX` в
   `src-tauri/Cargo.toml`, и если `major.minor` версии ORT не равен
   `apiVersion` (конвенция ONNX: api 23 ↔ 1.23). Сообщение должно объяснять,
   что версия рантайма и feature крейта обязаны совпадать.
4. Документация: `docs/packaging.md` (версия ORT), `CHANGELOG.md`,
   `THIRD_PARTY_LICENSES.md`/`NOTICE`, если там указана версия 1.22.
5. Evidence: `npm run assets:fetch -- --only ort --target <host>`, затем
   `real_models_smoke` с **встроенным** ORT (без системного), со staged
   моделями и синтетическим wav. Привести вывод `turns/clusters/dim/время`.

## Вне объёма

- Изменение алгоритма диаризации, порогов, кластеризации, матчинга.
- GPU-провайдеры, другие execution providers.
- Изменение схемы БД, пайплайна и формата экспорта.
- Правки TASK-022c (ASR) — только если конфликт версий коснётся общих файлов.

## Definition of Done

- [ ] Встроенный ORT 1.23.2 грузится крейтом с `api-23`, реальный
      smoke диаризации проходит без системного ONNX Runtime.
- [ ] `npm run assets:verify` проверяет согласованность версии и feature и
      остаётся зелёным.
- [ ] `npm run ci`, `cargo fmt/clippy/check/test` зелёные; моделей, бинарников
      и абсолютных путей в git нет.
- [ ] Пины Windows/macOS обновлены; проверка их загрузки — TASK-023.
- [ ] DCO-коммит.

## Проверка

```bash
npm run ci
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo check --manifest-path src-tauri/Cargo.toml --all-targets
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
npm run assets:verify
npm run assets:fetch -- --only ort --target x86_64-unknown-linux-gnu
ORT_DYLIB_PATH=src-tauri/resources/ort/libonnxruntime.so \
MEETINGMEMORY_DIARIZATION_SEGMENTATION_MODEL=src-tauri/resources/models/pyannote-segmentation-3.0.onnx \
MEETINGMEMORY_DIARIZATION_EMBEDDING_MODEL=src-tauri/resources/models/wespeaker-resnet34-lm.onnx \
MEETINGMEMORY_DIARIZATION_WAV=<синтетический wav> \
cargo test --manifest-path src-tauri/Cargo.toml --lib real_models_smoke -- --ignored --nocapture
```

## Prompt для нового чата

```text
Прочитай AGENTS.md, PROJECT.md, tasks/TASK-022g-ort-1.23.md,
docs/packaging.md и docs/adr/0013-local-asr-engine.md. Выполни TASK-022g:
обнови запиненный ONNX Runtime до 1.23.2 и feature крейта ort до api-23,
обнови пины пяти targets (macOS без universal2 — отдельные arm64 и x86_64
колёса), добавь в assets:verify проверку согласованности apiVersion и feature,
обнови документацию. Докажи реальным smoke-тестом диаризации со встроенным
ORT, что модель грузится. Не меняй схему БД, пайплайн диаризации/матчинга и
формат экспорта. Платных функций нет.
```
