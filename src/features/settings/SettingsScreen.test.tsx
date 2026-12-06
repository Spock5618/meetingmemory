import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import i18n from "@/i18n";

import { Onboarding } from "./Onboarding";
import { SettingsScreen } from "./SettingsScreen";
import * as api from "./api";
import type { SettingsView } from "./types";
import { useSettingsStore } from "./useSettingsStore";

vi.mock("./api", () => ({
  getSettings: vi.fn(),
  saveAsrSettings: vi.fn(),
  clearAsrApiKey: vi.fn(),
  saveAudioRetention: vi.fn(),
  previewRetentionChange: vi.fn(),
  applyRetentionToExisting: vi.fn(),
  saveIdentitySettings: vi.fn(),
  setOnboardingCompleted: vi.fn(),
  getModelMigrationPreview: vi.fn(),
  migrateEmbeddingModel: vi.fn(),
}));

const getSettingsMock = api.getSettings as unknown as ReturnType<typeof vi.fn>;
const setOnboardingMock = api.setOnboardingCompleted as unknown as ReturnType<
  typeof vi.fn
>;
const clearKeyMock = api.clearAsrApiKey as unknown as ReturnType<typeof vi.fn>;
const previewRetentionMock = api.previewRetentionChange as unknown as ReturnType<
  typeof vi.fn
>;
const applyRetentionMock = api.applyRetentionToExisting as unknown as ReturnType<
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
    retention: { days: 7, maxDays: 3650 },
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
        installed: true,
        compatible: true,
        active: true,
        sizeBytes: 100,
      },
      embedding: [
        {
          id: "wespeaker-resnet34-lm",
          label: "WeSpeaker ResNet34-LM",
          version: "1",
          dim: 256,
          license: "CC-BY-4.0",
          installed: true,
          compatible: true,
          active: true,
          sizeBytes: 1000,
        },
      ],
      diarizerError: null,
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
  });
}

describe("settings", () => {
  beforeEach(async () => {
    vi.clearAllMocks();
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
    expect(clearKeyMock).toHaveBeenCalledTimes(1);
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
    await user.click(screen.getByRole("button", { name: "Предпросмотр" }));

    expect(
      await screen.findByText(/Затронуто встреч: 2/),
    ).toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "Применить к существующим" }),
    );
    await user.click(
      screen.getByRole("button", {
        name: "Пересчитать и удалить истёкшее",
      }),
    );

    await waitFor(() => expect(applyRetentionMock).toHaveBeenCalledWith(3));
    expect(
      await screen.findByText(/Обновлено встреч: 2/),
    ).toBeInTheDocument();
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
});
