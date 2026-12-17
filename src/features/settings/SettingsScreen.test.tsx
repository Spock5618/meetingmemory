import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import i18n from "@/i18n";

import { LocalWhisperSection } from "./LocalWhisperSection";
import { Onboarding } from "./Onboarding";
import { SettingsScreen } from "./SettingsScreen";
import * as api from "./api";
import type { SettingsView } from "./types";
import { useSettingsStore } from "./useSettingsStore";

vi.mock("./api", () => ({
  getSettings: vi.fn(),
  probeAsrModels: vi.fn(),
  saveAsrSettings: vi.fn(),
  clearAsrApiKey: vi.fn(),
  saveAudioRetention: vi.fn(),
  previewRetentionChange: vi.fn(),
  applyRetentionToExisting: vi.fn(),
  saveIdentitySettings: vi.fn(),
  setOnboardingCompleted: vi.fn(),
  getModelMigrationPreview: vi.fn(),
  migrateEmbeddingModel: vi.fn(),
  downloadModel: vi.fn(),
  cancelModelDownload: vi.fn(),
  downloadAsrModel: vi.fn(),
  cancelAsrModelDownload: vi.fn(),
  deleteAsrModel: vi.fn(),
  chooseExportDirectory: vi.fn(),
  saveExportSettings: vi.fn(),
  exportAllReady: vi.fn(),
  chooseImportDirectory: vi.fn(),
  saveImportFolder: vi.fn(),
  scanImportFolder: vi.fn(),
}));

const getSettingsMock = api.getSettings as unknown as ReturnType<typeof vi.fn>;
const setOnboardingMock = api.setOnboardingCompleted as unknown as ReturnType<
  typeof vi.fn
>;
const probeModelsMock = api.probeAsrModels as unknown as ReturnType<
  typeof vi.fn
>;
const saveAsrMock = api.saveAsrSettings as unknown as ReturnType<typeof vi.fn>;
const clearKeyMock = api.clearAsrApiKey as unknown as ReturnType<typeof vi.fn>;
const previewRetentionMock = api.previewRetentionChange as unknown as ReturnType<
  typeof vi.fn
>;
const applyRetentionMock = api.applyRetentionToExisting as unknown as ReturnType<
  typeof vi.fn
>;
const downloadModelMock = api.downloadModel as unknown as ReturnType<typeof vi.fn>;
const downloadAsrMock = api.downloadAsrModel as unknown as ReturnType<typeof vi.fn>;
const cancelDownloadMock = api.cancelModelDownload as unknown as ReturnType<
  typeof vi.fn
>;
const deleteAsrMock = api.deleteAsrModel as unknown as ReturnType<typeof vi.fn>;
const previewMigrationMock = api.getModelMigrationPreview as unknown as ReturnType<
  typeof vi.fn
>;
const migrateModelMock = api.migrateEmbeddingModel as unknown as ReturnType<
  typeof vi.fn
>;
const chooseExportDirMock = api.chooseExportDirectory as unknown as ReturnType<
  typeof vi.fn
>;
const saveExportMock = api.saveExportSettings as unknown as ReturnType<
  typeof vi.fn
>;
const exportAllMock = api.exportAllReady as unknown as ReturnType<
  typeof vi.fn
>;
const chooseImportDirMock = api.chooseImportDirectory as unknown as ReturnType<
  typeof vi.fn
>;
const saveImportMock = api.saveImportFolder as unknown as ReturnType<
  typeof vi.fn
>;
const scanImportMock = api.scanImportFolder as unknown as ReturnType<
  typeof vi.fn
>;

function fixture(overrides: Partial<SettingsView> = {}): SettingsView {
  return {
    onboardingCompleted: true,
    asr: {
      provider: "openai-compatible",
      baseUrl: null,
      model: null,
      language: null,
      apiKeySet: false,
      source: "none",
      mode: "not_configured",
      consentGiven: false,
      consentRequired: false,
      error: null,
    },
    retention: { mode: "days", days: 7, maxDays: 3650 },
    export: {
      dir: null,
      auto: false,
      locale: "ru",
      readyCount: 0,
      dirAvailable: false,
      dirError: null,
    },
    importFolder: {
      dir: null,
      dirAvailable: false,
      dirError: null,
      newCount: 0,
      extensions: ["mp3", "m4a", "wav", "ogg", "flac", "mp4", "mov", "webm"],
    },
    identity: {
      scoreAuto: 0.8,
      marginAuto: 0.1,
      scoreReview: 0.7,
      minSpeechAutoMs: 120000,
      minSpeechProfileMs: 30000,
      minSpeechMatchMs: 10000,
      qualityProfileMin: 0.55,
      qualityAutoMin: 0.6,
      maxProfilesPerPerson: 8,
      topCandidates: 3,
    },
    models: {
      active: "wespeaker-resnet34-lm",
      segmentation: {
        id: "pyannote-segmentation-3.0",
        label: "Pyannote segmentation 3.0",
        version: "1",
        dim: 0,
        license: "MIT",
        licenseUrl: "https://example.test/mit",
        installed: true,
        compatible: true,
        active: true,
        sizeBytes: 100,
        bundled: true,
        downloadable: false,
        downloadSizeBytes: null,
      },
      embedding: [
        {
          id: "wespeaker-resnet34-lm",
          label: "WeSpeaker ResNet34-LM",
          version: "1",
          dim: 256,
          license: "CC-BY-4.0",
          licenseUrl: "https://example.test/cc-by",
          installed: true,
          compatible: true,
          active: true,
          sizeBytes: 1000,
          bundled: true,
          downloadable: false,
          downloadSizeBytes: null,
        },
      ],
      diarizerError: null,
    },
    asrModels: {
      engineVersion: "1.9.6",
      engineAvailable: true,
      active: null,
      models: [
        {
          id: "whisper-small",
          label: "Whisper Small (recommended)",
          version: "q5_1",
          sizeBytes: 190085487,
          license: "MIT",
          languages: ["multilingual"],
          ramMb: 1200,
          speedRtf: 0.2,
          installed: false,
          corrupt: false,
          active: false,
          downloadable: true,
          bundled: false,
        },
      ],
    },
    diagnostics: {
      appVersion: "0.1.0",
      schemaVersion: 3,
      staleProfiles: 0,
      activeJobs: 0,
    },
    ...overrides,
  };
}

function asrFixture(
  overrides: Partial<SettingsView["asr"]> = {},
): SettingsView {
  return fixture({
    asr: {
      provider: "openai-compatible",
      baseUrl: "http://127.0.0.1:8000/v1",
      model: null,
      language: null,
      apiKeySet: false,
      source: "database",
      mode: "local",
      consentGiven: false,
      consentRequired: false,
      error: null,
      ...overrides,
    },
  });
}

function asrForm(): HTMLElement {
  const heading = screen.getByRole("heading", { name: "ASR" });
  return heading.closest("section") as HTMLElement;
}

function exportSection(): HTMLElement {
  const heading = screen.getByRole("heading", { name: "Экспорт в папку" });
  return heading.closest("section") as HTMLElement;
}

function lastAsrInput(): Record<string, unknown> {
  const call = saveAsrMock.mock.calls.at(-1);
  return (call?.[0] ?? {}) as Record<string, unknown>;
}

function resetStore(settings: SettingsView | null) {
  useSettingsStore.setState({
    settings,
    loading: false,
    busy: false,
    error: null,
    migrationPreview: null,
    migrationReport: null,
    retentionPreview: null,
    retentionReport: null,
    scanResult: null,
  });
}

describe("settings", () => {
  beforeEach(async () => {
    vi.clearAllMocks();
    localStorage.clear();
    document.documentElement.classList.remove("dark");
    document.documentElement.style.colorScheme = "";
    await i18n.changeLanguage("ru");
    resetStore(fixture());
  });

  it("shows the onboarding gate and persists skip", async () => {
    const user = userEvent.setup();
    const initial = fixture({ onboardingCompleted: false });
    const completed = fixture({ onboardingCompleted: true });
    resetStore(initial);
    setOnboardingMock.mockResolvedValue(completed);
    getSettingsMock.mockResolvedValue(completed);

    render(<Onboarding />);

    expect(
      screen.getByRole("heading", { name: "Первый запуск" }),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Пропустить" }));

    expect(setOnboardingMock).toHaveBeenCalledWith(true);
    expect(useSettingsStore.getState().settings?.onboardingCompleted).toBe(true);
  });

  it("warns about remote ASR, hides the key and clears it", async () => {
    const user = userEvent.setup();
    resetStore(
      fixture({
        asr: {
          provider: "openai-compatible",
          baseUrl: "https://asr.example.test/v1",
          model: "whisper-1",
          language: "en",
          apiKeySet: true,
          source: "database",
          mode: "remote",
          consentGiven: false,
          consentRequired: true,
          error: null,
        },
      }),
    );
    clearKeyMock.mockResolvedValue(fixture());

    render(<SettingsScreen />);

    expect(
      screen.getByText(/Аудио будет отправлено на этот endpoint/),
    ).toBeInTheDocument();
    expect(screen.getByText("Ключ сохранён")).toBeInTheDocument();
    expect(
      screen.getByRole("checkbox", {
        name: /Разрешить отправку нормализованного аудио/,
      }),
    ).not.toBeChecked();

    await user.click(screen.getByRole("button", { name: "Удалить ключ" }));
    let dialog = screen.getByRole("dialog", { name: "Удалить API-ключ?" });
    expect(clearKeyMock).not.toHaveBeenCalled();
    await user.click(within(dialog).getByRole("button", { name: "Отмена" }));
    expect(
      screen.queryByRole("dialog", { name: "Удалить API-ключ?" }),
    ).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Удалить ключ" }));
    await user.keyboard("{Escape}");
    expect(
      screen.queryByRole("dialog", { name: "Удалить API-ключ?" }),
    ).not.toBeInTheDocument();
    expect(clearKeyMock).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "Удалить ключ" }));
    dialog = screen.getByRole("dialog", { name: "Удалить API-ключ?" });
    await user.click(within(dialog).getByRole("button", { name: "Удалить ключ" }));
    await waitFor(() => expect(clearKeyMock).toHaveBeenCalledTimes(1));
  });

  it("blocks closing the clear-key modal while busy", async () => {
    const user = userEvent.setup();
    resetStore(
      asrFixture({
        baseUrl: "https://asr.example.test/v1",
        mode: "remote",
        apiKeySet: true,
        consentRequired: true,
      }),
    );
    render(<SettingsScreen />);

    await user.click(screen.getByRole("button", { name: "Удалить ключ" }));
    const dialog = screen.getByRole("dialog", { name: "Удалить API-ключ?" });
    act(() => useSettingsStore.setState({ busy: true }));
    await user.keyboard("{Escape}");

    expect(
      screen.getByRole("dialog", { name: "Удалить API-ключ?" }),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByRole("button", { name: "Удалить ключ" }),
    ).toBeDisabled();
    expect(within(dialog).getByRole("button", { name: "Отмена" })).toBeDisabled();
    expect(clearKeyMock).not.toHaveBeenCalled();
  });

  it("switches between the three retention modes and hides days outside days mode", async () => {
    const user = userEvent.setup();
    resetStore(
      fixture({
        retention: { mode: "keep", days: 7, maxDays: 3650 },
      }),
    );

    render(<SettingsScreen />);

    const select = screen.getByRole("combobox", { name: "Режим хранения" });
    expect(select).toHaveValue("keep");
    expect(screen.queryByLabelText("Дней хранения")).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /Пересчитать существующие/ }),
    ).not.toBeInTheDocument();

    await user.selectOptions(select, "after_processing");
    expect(
      screen.getByText(/Полное аудио новых и переобработанных встреч/),
    ).toBeInTheDocument();

    await user.selectOptions(select, "days");
    const input = screen.getByLabelText("Дней хранения");
    expect(input).toHaveAttribute("min", "1");
    expect(
      screen.getByRole("button", { name: /Пересчитать существующие/ }),
    ).toBeInTheDocument();
  });

  it("previews and applies a retention change", async () => {
    const user = userEvent.setup();
    resetStore(fixture());
    previewRetentionMock.mockResolvedValue({
      days: 3,
      affected: 2,
      expired: 1,
      skippedBusy: 0,
    });
    applyRetentionMock.mockResolvedValue({
      days: 3,
      updated: 2,
      expired: 1,
      skippedBusy: 0,
      cleanup: {
        due: 1,
        deleted: 1,
        missing: 0,
        skipped: 0,
        failed: 0,
        orphansRemoved: 0,
        partialsRemoved: 0,
      },
    });

    render(<SettingsScreen />);

    const input = screen.getByLabelText("Дней хранения");
    await user.clear(input);
    await user.type(input, "3");
    await user.click(
      screen.getByRole("button", { name: /Пересчитать существующие/ }),
    );

    const dialog = await screen.findByRole("dialog");
    expect(
      within(dialog).getByText("Затронуто встреч").closest("div"),
    ).toHaveTextContent("2");
    await user.click(
      within(dialog).getByRole("button", {
        name: "Пересчитать и удалить истёкшее",
      }),
    );

    await waitFor(() => expect(applyRetentionMock).toHaveBeenCalledWith(3));
    expect(
      within(await screen.findByRole("dialog")).getByText("Обновлено встреч").closest("div"),
    ).toHaveTextContent("2");
  });

  it("disables model migration while jobs are active", async () => {
    resetStore(
      fixture({
        diagnostics: {
          appVersion: "0.1.0",
          schemaVersion: 3,
          staleProfiles: 0,
          activeJobs: 1,
        },
      }),
    );

    render(<SettingsScreen />);

    expect(
      screen.getByRole("button", { name: "Сменить модель" }),
    ).toBeDisabled();
    expect(
      screen.getByText("Смена модели недоступна, пока идёт обработка."),
    ).toBeInTheDocument();
  });

  it("confirms embedding migration in a modal with cancel, escape and busy lock", async () => {
    const user = userEvent.setup();
    const initial = fixture();
    initial.models.embedding = [
      ...initial.models.embedding,
      {
        id: "campplus-en-voxceleb",
        label: "CAM++ English",
        version: "1",
        dim: 512,
        license: "Apache-2.0",
        licenseUrl: "https://www.apache.org/licenses/LICENSE-2.0",
        installed: true,
        compatible: true,
        active: false,
        sizeBytes: 2_000_000,
        bundled: false,
        downloadable: false,
        downloadSizeBytes: null,
      },
    ];
    resetStore(initial);
    previewMigrationMock.mockResolvedValue({
      from: "wespeaker-resnet34-lm",
      to: "campplus-en-voxceleb",
      stale: 2,
      reembeddable: 1,
      withoutAudio: 1,
      activeJobs: 0,
    });
    migrateModelMock.mockResolvedValue({
      from: "wespeaker-resnet34-lm",
      to: "campplus-en-voxceleb",
      stale: 2,
      reembedded: 1,
      archived: 1,
      skipped: 0,
      failed: 0,
    });
    getSettingsMock.mockResolvedValue(initial);

    render(<SettingsScreen />);
    await user.click(screen.getByRole("radio", { name: /CAM\+\+ English/ }));
    await user.click(screen.getByRole("button", { name: "Сменить модель" }));

    let dialog = await screen.findByRole("dialog", {
      name: "Предпросмотр миграции",
    });
    expect(within(dialog).getByRole("checkbox")).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(
      screen.queryByRole("dialog", { name: "Предпросмотр миграции" }),
    ).not.toBeInTheDocument();
    expect(migrateModelMock).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "Сменить модель" }));
    dialog = await screen.findByRole("dialog", {
      name: "Предпросмотр миграции",
    });
    await user.click(
      within(dialog).getByRole("button", { name: "Отменить обработку" }),
    );
    expect(
      screen.queryByRole("dialog", { name: "Предпросмотр миграции" }),
    ).not.toBeInTheDocument();
    expect(migrateModelMock).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "Сменить модель" }));
    dialog = await screen.findByRole("dialog", {
      name: "Предпросмотр миграции",
    });
    act(() => useSettingsStore.setState({ busy: true }));
    await user.keyboard("{Escape}");
    expect(
      screen.getByRole("dialog", { name: "Предпросмотр миграции" }),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByRole("button", { name: "Миграция…" }),
    ).toBeDisabled();
    expect(
      within(dialog).getByRole("button", { name: "Отменить обработку" }),
    ).toBeDisabled();
    act(() => useSettingsStore.setState({ busy: false }));

    await user.click(within(dialog).getByRole("checkbox"));
    await user.click(
      within(dialog).getByRole("button", { name: "Выполнить миграцию" }),
    );
    await waitFor(() =>
      expect(migrateModelMock).toHaveBeenCalledWith(
        "campplus-en-voxceleb",
        true,
      ),
    );
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: "Предпросмотр миграции" }),
      ).not.toBeInTheDocument(),
    );
  });

  it("confirms the license and shows download progress", async () => {
    const user = userEvent.setup();
    const initial = fixture();
    initial.models.embedding = [
      ...initial.models.embedding,
      {
        id: "campplus-en-voxceleb",
        label: "CAM++ English",
        version: "1",
        dim: 512,
        license: "Apache-2.0",
        licenseUrl: "https://www.apache.org/licenses/LICENSE-2.0",
        installed: false,
        compatible: false,
        active: false,
        sizeBytes: 0,
        bundled: false,
        downloadable: true,
        downloadSizeBytes: 2_000_000,
      },
    ];
    resetStore(initial);
    const installed = fixture();
    installed.models.embedding = [
      ...installed.models.embedding,
      {
        ...initial.models.embedding[1]!,
        installed: true,
        compatible: true,
        sizeBytes: 2_000_000,
      },
    ];
    getSettingsMock.mockResolvedValue(installed);
    downloadModelMock.mockImplementation(async (_id, onEvent) => {
      onEvent({ event: "started", total: 2_000_000 });
      onEvent({ event: "progress", downloaded: 1_000_000, total: 2_000_000 });
      onEvent({ event: "finished", size: 2_000_000 });
    });

    render(<SettingsScreen />);
    await user.click(screen.getByRole("button", { name: "Скачать" }));
    await user.keyboard("{Escape}");
    expect(
      screen.queryByRole("dialog", { name: "Скачать CAM++ English?" }),
    ).not.toBeInTheDocument();
    expect(downloadModelMock).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "Скачать" }));
    const cancelDialog = screen.getByRole("dialog", {
      name: "Скачать CAM++ English?",
    });
    await user.click(
      within(cancelDialog).getByRole("button", { name: "Отменить обработку" }),
    );
    expect(
      screen.queryByRole("dialog", { name: "Скачать CAM++ English?" }),
    ).not.toBeInTheDocument();
    expect(downloadModelMock).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "Скачать" }));
    const dialog = screen.getByRole("dialog", {
      name: "Скачать CAM++ English?",
    });
    act(() => useSettingsStore.setState({ busy: true }));
    await user.keyboard("{Escape}");
    expect(
      screen.getByRole("dialog", { name: "Скачать CAM++ English?" }),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByRole("button", { name: "Скачать модель" }),
    ).toBeDisabled();
    expect(
      within(dialog).getByRole("button", { name: "Отменить обработку" }),
    ).toBeDisabled();
    act(() => useSettingsStore.setState({ busy: false }));

    expect(
      within(dialog).getByText(/Скачать CAM\+\+ English\?/),
    ).toBeInTheDocument();
    expect(within(dialog).getByText(/Лицензия: Apache-2.0/)).toBeInTheDocument();
    expect(
      within(dialog).getByText(
        /Аудио, транскрипты, идентификаторы встреч и телеметрия/,
      ),
    ).toBeInTheDocument();

    await user.click(
      within(dialog).getByRole("button", { name: "Скачать модель" }),
    );

    expect(downloadModelMock).toHaveBeenCalledWith(
      "campplus-en-voxceleb",
      expect.any(Function),
    );
    expect(
      await screen.findByText("CAM++ English установлена."),
    ).toBeInTheDocument();
  });

  it("cancels an active model download", async () => {
    const user = userEvent.setup();
    const initial = fixture();
    initial.models.embedding = [
      ...initial.models.embedding,
      {
        id: "campplus-en-voxceleb",
        label: "CAM++ English",
        version: "1",
        dim: 512,
        license: "Apache-2.0",
        licenseUrl: "https://www.apache.org/licenses/LICENSE-2.0",
        installed: false,
        compatible: false,
        active: false,
        sizeBytes: 0,
        bundled: false,
        downloadable: true,
        downloadSizeBytes: 2_000_000,
      },
    ];
    resetStore(initial);
    let rejectDownload: (reason: unknown) => void = () => {};
    downloadModelMock.mockImplementation(
      (_id, onEvent) =>
        new Promise((_resolve, reject) => {
          onEvent({ event: "started", total: 2_000_000 });
          rejectDownload = reject;
        }),
    );
    cancelDownloadMock.mockResolvedValue(true);

    render(<SettingsScreen />);
    await user.click(screen.getByRole("button", { name: "Скачать" }));
    await user.click(screen.getByRole("button", { name: "Скачать модель" }));

    const progress = await screen.findByRole("progressbar");
    expect(progress).toHaveAttribute("aria-valuenow", "0");
    await user.click(
      await screen.findByRole("button", { name: "Отменить скачивание" }),
    );
    await waitFor(() =>
      expect(cancelDownloadMock).toHaveBeenCalledWith("campplus-en-voxceleb"),
    );
    rejectDownload({ code: "model_download_cancelled" });

    expect(
      await screen.findByText(/Скачивание отменено/),
    ).toBeInTheDocument();
  });

  it("shows the server model list after a successful probe", async () => {
    const user = userEvent.setup();
    resetStore(asrFixture());
    probeModelsMock.mockResolvedValue(["large-v3", "whisper-1"]);

    render(<SettingsScreen />);

    await user.click(
      screen.getByRole("button", { name: "Проверить подключение" }),
    );

    expect(probeModelsMock).toHaveBeenCalledWith({
      baseUrl: "http://127.0.0.1:8000/v1",
      apiKey: null,
    });
    const select = await screen.findByLabelText("Модель");
    expect(select).toHaveValue("large-v3");
    expect(
      screen.getByRole("option", { name: "whisper-1" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent(
      "Подключение работает. Моделей: 2.",
    );
  });

  it("keeps the saved model selected when the server lists it", async () => {
    const user = userEvent.setup();
    resetStore(asrFixture({ model: "whisper-1" }));
    probeModelsMock.mockResolvedValue(["large-v3", "whisper-1"]);

    render(<SettingsScreen />);
    await user.click(
      screen.getByRole("button", { name: "Проверить подключение" }),
    );

    expect(await screen.findByLabelText("Модель")).toHaveValue("whisper-1");
  });

  it("keeps a saved model that is missing from the server list", async () => {
    const user = userEvent.setup();
    resetStore(asrFixture({ model: "custom-model" }));
    probeModelsMock.mockResolvedValue(["whisper-1"]);

    render(<SettingsScreen />);
    await user.click(
      screen.getByRole("button", { name: "Проверить подключение" }),
    );

    expect(await screen.findByLabelText("Модель")).toHaveValue("custom-model");
    expect(
      screen.getByRole("option", {
        name: "custom-model (нет в списке сервера)",
      }),
    ).toBeInTheDocument();
    expect(
      screen.getByText(/Сохранённая модель «custom-model»/),
    ).toBeInTheDocument();
  });

  it("keeps a manually entered model that is missing from the list", async () => {
    const user = userEvent.setup();
    resetStore(asrFixture());
    probeModelsMock.mockResolvedValue(["whisper-1"]);

    render(<SettingsScreen />);
    await user.type(screen.getByLabelText("Имя модели"), "custom-model");
    await user.click(
      screen.getByRole("button", { name: "Проверить подключение" }),
    );

    expect(await screen.findByLabelText("Модель")).toHaveValue(
      "custom-model",
    );
    expect(
      screen.getByText(/Модель «custom-model» отсутствует/),
    ).toBeInTheDocument();
  });

  it("falls back to manual model input when the server has no list", async () => {
    const user = userEvent.setup();
    resetStore(asrFixture());
    probeModelsMock.mockRejectedValue({ code: "asr_probe_unsupported" });

    render(<SettingsScreen />);
    await user.click(
      screen.getByRole("button", { name: "Проверить подключение" }),
    );

    expect(
      await screen.findByRole("alert"),
    ).toHaveTextContent(/не поддерживает \/models/);
    expect(screen.getByLabelText("Имя модели")).toBeInTheDocument();
    expect(screen.queryByLabelText("Модель")).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Повторить проверку" }),
    ).toBeInTheDocument();
  });

  it("shows a localized error and instructions for an unauthorized probe", async () => {
    const user = userEvent.setup();
    resetStore(asrFixture());
    probeModelsMock.mockRejectedValue({ code: "asr_probe_unauthorized" });

    render(<SettingsScreen />);
    await user.click(
      screen.getByRole("button", { name: "Проверить подключение" }),
    );

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Сервер отклонил API-ключ.");
    expect(alert).toHaveTextContent(
      "Сервер отклонил API-ключ. Проверьте ключ и повторите проверку.",
    );
    await user.click(
      screen.getByRole("button", { name: "Как это исправить" }),
    );
    expect(screen.getByText(/Запустите локальный/)).toBeInTheDocument();
  });

  it("retries the probe and recovers", async () => {
    const user = userEvent.setup();
    resetStore(asrFixture());
    probeModelsMock
      .mockRejectedValueOnce({ code: "asr_probe_failed" })
      .mockResolvedValueOnce(["whisper-1"]);

    render(<SettingsScreen />);
    await user.click(
      screen.getByRole("button", { name: "Проверить подключение" }),
    );
    expect(await screen.findByRole("alert")).toBeInTheDocument();

    await user.click(
      screen.getByRole("button", { name: "Повторить проверку" }),
    );

    expect(await screen.findByLabelText("Модель")).toHaveValue("whisper-1");
    expect(probeModelsMock).toHaveBeenCalledTimes(2);
  });

  it("saves auto detection without a language override", async () => {
    const user = userEvent.setup();
    resetStore(asrFixture({ model: "whisper-1" }));
    saveAsrMock.mockResolvedValue(asrFixture({ model: "whisper-1" }));

    render(<SettingsScreen />);
    await user.click(within(asrForm()).getByRole("button", { name: "Сохранить" }));

    expect(lastAsrInput().language).toBeNull();
    expect(probeModelsMock).not.toHaveBeenCalled();
  });

  it("saves a language selected from the list", async () => {
    const user = userEvent.setup();
    resetStore(asrFixture({ model: "whisper-1" }));
    saveAsrMock.mockResolvedValue(asrFixture({ model: "whisper-1" }));

    render(<SettingsScreen />);
    await user.selectOptions(screen.getByLabelText("Язык"), "ru");
    await user.click(within(asrForm()).getByRole("button", { name: "Сохранить" }));

    expect(lastAsrInput().language).toBe("ru");
  });

  it("saves a custom language from the other field", async () => {
    const user = userEvent.setup();
    resetStore(asrFixture({ model: "whisper-1" }));
    saveAsrMock.mockResolvedValue(asrFixture({ model: "whisper-1" }));

    render(<SettingsScreen />);
    await user.selectOptions(screen.getByLabelText("Язык"), "__other__");
    await user.type(screen.getByLabelText("Код языка"), "xx");
    await user.click(within(asrForm()).getByRole("button", { name: "Сохранить" }));

    expect(lastAsrInput().language).toBe("xx");
  });

  it("allows probing a remote endpoint without audio consent", async () => {
    const user = userEvent.setup();
    resetStore(
      asrFixture({
        baseUrl: "https://asr.example.test/v1",
        mode: "remote",
        consentGiven: false,
        consentRequired: true,
      }),
    );
    probeModelsMock.mockResolvedValue(["whisper-1"]);

    render(<SettingsScreen />);

    expect(
      screen.getByText(/не отправляет аудио/),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("checkbox", { name: /Разрешить отправку/ }),
    ).not.toBeChecked();
    await user.click(
      screen.getByRole("button", { name: "Проверить подключение" }),
    );

    expect(await screen.findByLabelText("Модель")).toHaveValue("whisper-1");
    expect(
      screen.getByRole("checkbox", { name: /Разрешить отправку/ }),
    ).not.toBeChecked();
  });

  it("saves a manually entered model without a probe", async () => {
    const user = userEvent.setup();
    resetStore(asrFixture());
    saveAsrMock.mockResolvedValue(asrFixture({ model: "whisper-1" }));

    render(<SettingsScreen />);
    await user.type(screen.getByLabelText("Имя модели"), "whisper-1");
    await user.click(within(asrForm()).getByRole("button", { name: "Сохранить" }));

    expect(lastAsrInput().model).toBe("whisper-1");
    expect(probeModelsMock).not.toHaveBeenCalled();
  });

  it("renders the new ASR strings in English", async () => {
    const user = userEvent.setup();
    await i18n.changeLanguage("en");
    resetStore(asrFixture());

    render(<SettingsScreen />);

    expect(
      screen.getByRole("button", { name: "Check connection" }),
    ).toBeInTheDocument();
    expect(screen.getByLabelText("Model name")).toBeInTheDocument();
    expect(
      screen.getByText(/Checking the model list does not send audio/),
    ).toBeInTheDocument();
    await user.selectOptions(screen.getByLabelText("Language"), "en");
  });

  it("shows local Whisper models and starts an explicit download", async () => {
    const user = userEvent.setup();
    const local = fixture({
      asr: {
        provider: "local-whisper",
        baseUrl: null,
        model: null,
        language: "ru",
        apiKeySet: false,
        source: "database",
        mode: "local",
        consentGiven: false,
        consentRequired: false,
        error: null,
      },
      asrModels: {
        engineVersion: "1.9.6",
        engineAvailable: true,
        active: null,
        models: [
          {
            id: "whisper-small",
            label: "Whisper Small",
            version: "q5_1",
            sizeBytes: 190085487,
            license: "MIT",
            languages: ["multilingual"],
            ramMb: 1200,
            speedRtf: 0.2,
            installed: false,
            corrupt: false,
            active: false,
            downloadable: true,
            bundled: false,
          },
        ],
      },
    });
    resetStore(local);
    downloadAsrMock.mockResolvedValue(undefined);
    getSettingsMock.mockResolvedValue(local);

    render(<SettingsScreen />);

    expect(screen.getByText(/Whisper Small/)).toBeInTheDocument();
    expect(screen.getByText("Не скачана")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Скачать" }));
    expect(screen.getByText(/Скачать Whisper Small/)).toBeInTheDocument();
    await user.click(screen.getAllByRole("button", { name: "Скачать" }).at(-1)!);
    await waitFor(() =>
      expect(downloadAsrMock).toHaveBeenCalledWith(
        "whisper-small",
        expect.any(Function),
      ),
    );
  });

  it("shows a clear status when the local engine is missing", () => {
    resetStore(
      fixture({
        asr: {
          provider: "local-whisper",
          baseUrl: null,
          model: "whisper-small",
          language: null,
          apiKeySet: false,
          source: "database",
          mode: "local",
          consentGiven: false,
          consentRequired: false,
          error: "asr_engine_missing",
        },
        asrModels: {
          engineVersion: "1.9.6",
          engineAvailable: false,
          active: "whisper-small",
          models: [],
        },
      }),
    );

    render(<SettingsScreen />);
    expect(
      screen.getAllByText(/Локальный движок Whisper не найден/).length,
    ).toBeGreaterThan(0);
  });


  it("keeps a custom API provider when saving the form", async () => {
    const user = userEvent.setup();
    const custom = asrFixture({
      provider: "lmstudio",
      baseUrl: "http://127.0.0.1:1234/v1",
      model: "whisper-1",
    });
    resetStore(custom);
    saveAsrMock.mockResolvedValue(custom);

    render(<SettingsScreen />);
    await user.click(within(asrForm()).getByRole("button", { name: "Сохранить" }));

    expect(lastAsrInput().provider).toBe("lmstudio");
  });

  it("opens the local Whisper form for the default local provider", () => {
    const local = fixture({
      asr: {
        provider: "local-whisper",
        baseUrl: null,
        model: "whisper-small",
        language: null,
        apiKeySet: false,
        source: "database",
        mode: "local",
        consentGiven: false,
        consentRequired: false,
        error: "asr_model_missing",
      },
      asrModels: {
        engineVersion: "1.9.6",
        engineAvailable: true,
        active: "whisper-small",
        models: [
          {
            id: "whisper-small",
            label: "Whisper Small",
            version: "q5_1",
            sizeBytes: 190085487,
            license: "MIT",
            languages: ["multilingual"],
            ramMb: 1200,
            speedRtf: 0.2,
            installed: false,
            corrupt: false,
            active: true,
            downloadable: true,
            bundled: false,
          },
        ],
      },
    });
    resetStore(local);

    render(<SettingsScreen />);

    expect(screen.getByLabelText("Режим распознавания")).toHaveValue(
      "local-whisper",
    );
    expect(screen.getByText(/Whisper Small/)).toBeInTheDocument();
  });


  it("does not replace a configured API endpoint when downloading a model", async () => {
    const user = userEvent.setup();
    const api = asrFixture({
      provider: "openai-compatible",
      baseUrl: "https://asr.example.test/v1",
      model: "whisper-1",
      mode: "remote",
    });
    api.asrModels = {
      engineVersion: "1.9.6",
      engineAvailable: true,
      active: null,
      models: [
        {
          id: "whisper-small",
          label: "Whisper Small",
          version: "q5_1",
          sizeBytes: 100,
          license: "MIT",
          languages: ["multilingual"],
          ramMb: 1200,
          speedRtf: 0.2,
          installed: false,
          corrupt: false,
          active: false,
          downloadable: true,
          bundled: false,
        },
      ],
    };
    resetStore(api);
    downloadAsrMock.mockResolvedValue(undefined);
    getSettingsMock.mockResolvedValue(api);

    render(<LocalWhisperSection settings={api} activateLocal />);
    await user.click(screen.getByRole("button", { name: "Скачать" }));
    await user.click(screen.getAllByRole("button", { name: "Скачать" }).at(-1)!);
    await waitFor(() => expect(downloadAsrMock).toHaveBeenCalled());

    expect(saveAsrMock).not.toHaveBeenCalled();
  });

  it("activates local mode after downloading on a fresh local setup", async () => {
    const user = userEvent.setup();
    const local = fixture({
      asr: {
        provider: "local-whisper",
        baseUrl: null,
        model: null,
        language: null,
        apiKeySet: false,
        source: "database",
        mode: "local",
        consentGiven: false,
        consentRequired: false,
        error: null,
      },
      asrModels: {
        engineVersion: "1.9.6",
        engineAvailable: true,
        active: null,
        models: [
          {
            id: "whisper-small",
            label: "Whisper Small",
            version: "q5_1",
            sizeBytes: 100,
            license: "MIT",
            languages: ["multilingual"],
            ramMb: 1200,
            speedRtf: 0.2,
            installed: false,
            corrupt: false,
            active: false,
            downloadable: true,
            bundled: false,
          },
        ],
      },
    });
    resetStore(local);
    saveAsrMock.mockResolvedValue(local);
    getSettingsMock.mockResolvedValue(local);
    downloadAsrMock.mockResolvedValue(undefined);

    render(<LocalWhisperSection settings={local} activateLocal />);
    await user.click(screen.getByRole("button", { name: "Скачать" }));
    await user.click(screen.getAllByRole("button", { name: "Скачать" }).at(-1)!);
    await waitFor(() =>
      expect(saveAsrMock).toHaveBeenCalledWith(
        expect.objectContaining({
          provider: "local-whisper",
          model: "whisper-small",
        }),
      ),
    );
  });

  it("cancels, escapes and blocks the ASR download confirmation while busy", async () => {
    const user = userEvent.setup();
    const local = fixture({
      asrModels: {
        engineVersion: "1.9.6",
        engineAvailable: true,
        active: null,
        models: [
          {
            id: "whisper-small",
            label: "Whisper Small",
            version: "q5_1",
            sizeBytes: 100,
            license: "MIT",
            languages: ["multilingual"],
            ramMb: 1200,
            speedRtf: 0.2,
            installed: false,
            corrupt: false,
            active: false,
            downloadable: true,
            bundled: false,
          },
        ],
      },
    });
    resetStore(local);
    downloadAsrMock.mockResolvedValue(undefined);
    render(<LocalWhisperSection settings={local} />);

    await user.click(screen.getByRole("button", { name: "Скачать" }));
    await user.keyboard("{Escape}");
    expect(
      screen.queryByRole("dialog", { name: "Скачать Whisper Small?" }),
    ).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Скачать" }));
    let dialog = screen.getByRole("dialog", {
      name: "Скачать Whisper Small?",
    });
    await user.click(
      within(dialog).getByRole("button", { name: "Не скачивать" }),
    );
    expect(
      screen.queryByRole("dialog", { name: "Скачать Whisper Small?" }),
    ).not.toBeInTheDocument();
    expect(downloadAsrMock).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "Скачать" }));
    dialog = screen.getByRole("dialog", { name: "Скачать Whisper Small?" });
    act(() => useSettingsStore.setState({ busy: true }));
    await user.keyboard("{Escape}");
    expect(
      screen.getByRole("dialog", { name: "Скачать Whisper Small?" }),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByRole("button", { name: "Скачать" }),
    ).toBeDisabled();
    expect(
      within(dialog).getByRole("button", { name: "Не скачивать" }),
    ).toBeDisabled();
  });

  it("confirms ASR model deletion in a modal with cancel, escape and busy lock", async () => {
    const user = userEvent.setup();
    const local = fixture({
      asrModels: {
        engineVersion: "1.9.6",
        engineAvailable: true,
        active: "whisper-small",
        models: [
          {
            id: "whisper-small",
            label: "Whisper Small",
            version: "q5_1",
            sizeBytes: 100,
            license: "MIT",
            languages: ["multilingual"],
            ramMb: 1200,
            speedRtf: 0.2,
            installed: true,
            corrupt: false,
            active: true,
            downloadable: false,
            bundled: false,
          },
        ],
      },
    });
    resetStore(local);
    deleteAsrMock.mockResolvedValue(undefined);
    getSettingsMock.mockResolvedValue(local);
    render(<LocalWhisperSection settings={local} />);

    await user.click(screen.getByRole("button", { name: "Удалить" }));
    let dialog = screen.getByRole("dialog", { name: "Удалить" });
    expect(within(dialog).getByText(/Whisper Small/)).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(
      screen.queryByRole("dialog", { name: "Удалить" }),
    ).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Удалить" }));
    dialog = screen.getByRole("dialog", { name: "Удалить" });
    await user.click(
      within(dialog).getByRole("button", { name: "Не удалять" }),
    );
    expect(
      screen.queryByRole("dialog", { name: "Удалить" }),
    ).not.toBeInTheDocument();
    expect(deleteAsrMock).not.toHaveBeenCalled();

    await user.click(screen.getByRole("button", { name: "Удалить" }));
    dialog = screen.getByRole("dialog", { name: "Удалить" });
    act(() => useSettingsStore.setState({ busy: true }));
    await user.keyboard("{Escape}");
    expect(
      screen.getByRole("dialog", { name: "Удалить" }),
    ).toBeInTheDocument();
    expect(
      within(dialog).getByRole("button", { name: "Удалить файл?" }),
    ).toBeDisabled();
    expect(
      within(dialog).getByRole("button", { name: "Не удалять" }),
    ).toBeDisabled();
    act(() => useSettingsStore.setState({ busy: false }));

    await user.click(
      within(dialog).getByRole("button", { name: "Удалить файл?" }),
    );
    await waitFor(() =>
      expect(deleteAsrMock).toHaveBeenCalledWith("whisper-small"),
    );
    await waitFor(() =>
      expect(
        screen.queryByRole("dialog", { name: "Удалить" }),
      ).not.toBeInTheDocument(),
    );
  });

  it("chooses an export folder and saves it", async () => {
    const user = userEvent.setup();
    const initial = fixture({
      export: {
        dir: null,
        auto: false,
        locale: "ru",
        readyCount: 2,
        dirAvailable: false,
        dirError: null,
      },
    });
    const saved = fixture({
      export: {
        dir: "/tmp/synthetic-export-vault",
        auto: false,
        locale: "ru",
        readyCount: 2,
        dirAvailable: true,
        dirError: null,
      },
    });
    resetStore(initial);
    chooseExportDirMock.mockResolvedValue("/tmp/synthetic-export-vault");
    saveExportMock.mockResolvedValue(saved);

    render(<SettingsScreen />);
    expect(
      screen.getByRole("checkbox", {
        name: "Сохранять готовые транскрипты автоматически",
      }),
    ).toBeDisabled();

    await user.click(within(exportSection()).getByRole("button", { name: "Выбрать папку" }));

    await waitFor(() =>
      expect(saveExportMock).toHaveBeenCalledWith({
        dir: "/tmp/synthetic-export-vault",
        auto: false,
        locale: "ru",
      }),
    );
    expect(screen.getByText("/tmp/synthetic-export-vault")).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent("Сохранено.");
  });

  it("toggles automatic export and clears the export folder", async () => {
    const user = userEvent.setup();
    const withDir = fixture({
      export: {
        dir: "/tmp/synthetic-export-vault",
        auto: false,
        locale: "ru",
        readyCount: 1,
        dirAvailable: true,
        dirError: null,
      },
    });
    resetStore(withDir);
    saveExportMock.mockResolvedValue(
      fixture({
        export: { ...withDir.export, auto: true },
      }),
    );

    render(<SettingsScreen />);
    await user.click(
      screen.getByRole("checkbox", {
        name: "Сохранять готовые транскрипты автоматически",
      }),
    );
    await waitFor(() =>
      expect(saveExportMock).toHaveBeenCalledWith({
        dir: "/tmp/synthetic-export-vault",
        auto: true,
        locale: "ru",
      }),
    );

    saveExportMock.mockResolvedValue(
      fixture({
        export: {
          dir: null,
          auto: false,
          locale: "ru",
          readyCount: 1,
          dirAvailable: false,
          dirError: null,
        },
      }),
    );
    await user.click(within(exportSection()).getByRole("button", { name: "Убрать папку" }));
    await waitFor(() =>
      expect(saveExportMock).toHaveBeenLastCalledWith({
        dir: null,
        auto: false,
        locale: "ru",
      }),
    );
  });

  it("exports all ready meetings and shows the summary", async () => {
    const user = userEvent.setup();
    const withDir = fixture({
      export: {
        dir: "/tmp/synthetic-export-vault",
        auto: true,
        locale: "ru",
        readyCount: 2,
        dirAvailable: true,
        dirError: null,
      },
    });
    resetStore(withDir);
    exportAllMock.mockResolvedValue({ exported: 2, failed: 0, error: null });
    getSettingsMock.mockResolvedValue(withDir);

    render(<SettingsScreen />);
    await user.click(
      screen.getByRole("button", {
        name: "Экспортировать все готовые встречи (2)",
      }),
    );

    await waitFor(() =>
      expect(exportAllMock).toHaveBeenCalledWith(
        "/tmp/synthetic-export-vault",
        "ru",
      ),
    );
    expect(
      await screen.findByText("Экспортировано: 2, ошибок: 0."),
    ).toBeInTheDocument();
  });

  it("shows a safe warning for an unavailable folder and a failed bulk export", async () => {
    const user = userEvent.setup();
    const unavailable = fixture({
      export: {
        dir: "/tmp/synthetic-export-vault",
        auto: true,
        locale: "ru",
        readyCount: 2,
        dirAvailable: false,
        dirError: "export_dir_missing",
      },
    });
    resetStore(unavailable);
    const first = render(<SettingsScreen />);
    const warning = screen.getByRole("note");
    expect(warning).toHaveTextContent(
      "Папка экспорта не найдена. Выберите папку заново в настройках.",
    );
    expect(warning).not.toHaveTextContent("/tmp/synthetic-export-vault");
    expect(
      within(exportSection()).getByRole("button", { name: "Выбрать папку заново" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", {
        name: "Экспортировать все готовые встречи (2)",
      }),
    ).toBeDisabled();

    chooseExportDirMock.mockResolvedValue("/tmp/synthetic-export-vault-2");
    saveExportMock.mockResolvedValue(unavailable);
    await user.click(
      within(exportSection()).getByRole("button", { name: "Выбрать папку заново" }),
    );
    await waitFor(() =>
      expect(saveExportMock).toHaveBeenCalledWith({
        dir: "/tmp/synthetic-export-vault-2",
        auto: true,
        locale: "ru",
      }),
    );

    first.unmount();
    const available = fixture({
      export: { ...unavailable.export, dirAvailable: true, dirError: null },
    });
    resetStore(available);
    exportAllMock.mockResolvedValue({
      exported: 1,
      failed: 1,
      error: "export_dir_unwritable",
    });
    getSettingsMock.mockResolvedValue(available);
    render(<SettingsScreen />);
    await user.click(
      screen.getByRole("button", {
        name: "Экспортировать все готовые встречи (2)",
      }),
    );
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(
      "В папку экспорта нельзя записать файлы. Выберите другую папку.",
    );
    expect(alert).not.toHaveTextContent("/tmp/synthetic-export-vault");
  });

  it("saves the incoming recordings folder and shows its status", async () => {
    const user = userEvent.setup();
    const current = fixture();
    const chosen = "/tmp/synthetic-incoming-recordings";
    getSettingsMock.mockResolvedValue(current);
    resetStore(current);
    chooseImportDirMock.mockResolvedValue(chosen);
    const saved = fixture({
      importFolder: {
        ...current.importFolder,
        dir: chosen,
        dirAvailable: true,
        newCount: 2,
      },
    });
    saveImportMock.mockResolvedValue(saved);
    scanImportMock.mockResolvedValue({
      candidates: [],
      newCount: 0,
      dirAvailable: true,
      dirError: null,
    });

    const { unmount } = render(<SettingsScreen />);
    let importSection = screen
      .getByRole("heading", { name: "Папка с записями" })
      .closest("section") as HTMLElement;
    await user.click(within(importSection).getByRole("button", { name: "Выбрать папку" }));

    expect(chooseImportDirMock).toHaveBeenCalled();
    await waitFor(() => expect(saveImportMock).toHaveBeenCalledWith(chosen));
    expect(await screen.findByText("Сохранено.")).toBeInTheDocument();
    unmount();

    resetStore(saved);
    getSettingsMock.mockResolvedValue(saved);
    render(<SettingsScreen />);
    importSection = screen
      .getByRole("heading", { name: "Папка с записями" })
      .closest("section") as HTMLElement;
    expect(screen.getByText(chosen)).toBeInTheDocument();
    expect(screen.getByText("Новые записи: 2")).toBeInTheDocument();
    expect(
      screen.getByText(
        "Поддерживаемые расширения: mp3, m4a, wav, ogg, flac, mp4, mov, webm.",
      ),
    ).toBeInTheDocument();

    await user.click(
      within(importSection).getByRole("button", { name: "Проверить сейчас" }),
    );
    await waitFor(() => expect(scanImportMock).toHaveBeenCalled());
    expect(
      await screen.findByText("Проверено, новых записей нет."),
    ).toBeInTheDocument();

    await user.click(
      within(importSection).getByRole("button", { name: "Убрать папку" }),
    );
    await waitFor(() => expect(saveImportMock).toHaveBeenLastCalledWith(null));
  });

  it("warns about an unavailable incoming folder without leaking the path", async () => {
    const user = userEvent.setup();
    const current = fixture();
    const broken = fixture({
      importFolder: {
        ...current.importFolder,
        dir: "/tmp/synthetic-incoming-recordings",
        dirAvailable: false,
        dirError: "import_dir_missing",
      },
    });
    getSettingsMock.mockResolvedValue(broken);
    resetStore(broken);

    render(<SettingsScreen />);
    const note = screen.getByRole("note");
    expect(note).toHaveTextContent("Папка с записями не найдена");
    expect(note).not.toHaveTextContent("/tmp/synthetic-incoming-recordings");

    chooseImportDirMock.mockResolvedValue("/tmp/synthetic-incoming-2");
    saveImportMock.mockResolvedValue(fixture());
    const importSection = screen
      .getByRole("heading", { name: "Папка с записями" })
      .closest("section") as HTMLElement;
    await user.click(
      within(importSection).getByRole("button", { name: "Выбрать папку заново" }),
    );
    await waitFor(() =>
      expect(saveImportMock).toHaveBeenCalledWith("/tmp/synthetic-incoming-2"),
    );
  });

  it("does not report a successful scan when the folder disappeared", async () => {
    const user = userEvent.setup();
    const current = fixture();
    const available = fixture({
      importFolder: {
        ...current.importFolder,
        dir: "/tmp/synthetic-incoming-recordings",
        dirAvailable: true,
        newCount: 1,
      },
    });
    const broken = fixture({
      importFolder: {
        ...current.importFolder,
        dir: "/tmp/synthetic-incoming-recordings",
        dirAvailable: false,
        dirError: "import_dir_missing",
        newCount: 0,
      },
    });
    resetStore(available);
    getSettingsMock.mockResolvedValue(broken);
    scanImportMock.mockResolvedValue({
      candidates: [],
      newCount: 0,
      dirAvailable: false,
      dirError: "import_dir_missing",
    });

    render(<SettingsScreen />);
    const importSection = screen
      .getByRole("heading", { name: "Папка с записями" })
      .closest("section") as HTMLElement;
    await user.click(
      within(importSection).getByRole("button", { name: "Проверить сейчас" }),
    );

    expect(await screen.findByRole("note")).toHaveTextContent(
      "Папка с записями не найдена",
    );
    expect(
      screen.queryByText("Проверено, новых записей нет."),
    ).not.toBeInTheDocument();
    expect(
      within(importSection).queryByRole("button", { name: "Проверить сейчас" }),
    ).not.toBeInTheDocument();
  });
});
