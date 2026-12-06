import { render, screen } from "@testing-library/react";
import { check as checkForUpdates } from "@tauri-apps/plugin-updater";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import App from "@/App";
import i18n, { LANGUAGE_STORAGE_KEY } from "@/i18n";
import { useAppStore } from "@/stores/useAppStore";
import { useMeetingsStore } from "@/features/meetings/useMeetingsStore";
import { usePeopleStore } from "@/features/people/usePeopleStore";
import { useSettingsStore } from "@/features/settings/useSettingsStore";

vi.mock("@/features/meetings/api", () => ({
  listMeetings: vi.fn(async () => []),
  getMeeting: vi.fn(),
  importMeeting: vi.fn(),
  startMeeting: vi.fn(),
  cancelMeeting: vi.fn(),
  meetingAudioSource: vi.fn(async () => null),
  assignSpeaker: vi.fn(),
  createSpeakerPerson: vi.fn(),
  renameSpeakerPerson: vi.fn(),
  markSpeakerUnknown: vi.fn(),
  searchPeople: vi.fn(async () => []),
  addSpeakerProfile: vi.fn(),
  runtimeStatus: vi.fn(async () => ({
    asrConfigured: true,
    diarizerConfigured: true,
    asrMode: "local",
    asrConsentRequired: false,
    activeEmbeddingModel: "wespeaker-resnet34-lm",
    modelsReady: true,
    migrating: false,
    staleProfiles: 0,
    audioRetentionDays: 7,
    onboardingCompleted: true,
    asrError: null,
    diarizerError: null,
    appVersion: "0.1.0",
  })),
  chooseAudioFile: vi.fn(async () => null),
  toAudioUrl: vi.fn((path: string) => path),
  onFileDrop: vi.fn(async () => () => undefined),
}));

vi.mock("@/features/people/api", () => ({
  listPeople: vi.fn(async () => []),
  getPerson: vi.fn(),
  updatePerson: vi.fn(),
  mergePeople: vi.fn(),
  deletePerson: vi.fn(),
}));

const settingsFixture = {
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
    embedding: [],
    diarizerError: null,
  },
  asrModels: {
    engineVersion: "1.9.6",
    engineAvailable: true,
    active: null,
    models: [],
  },
  diagnostics: {
    appVersion: "0.1.0",
    schemaVersion: 3,
    staleProfiles: 0,
    activeJobs: 0,
  },
};

vi.mock("@/features/settings/api", () => ({
  getSettings: vi.fn(async () => settingsFixture),
  saveAsrSettings: vi.fn(async () => settingsFixture),
  clearAsrApiKey: vi.fn(async () => settingsFixture),
  saveAudioRetention: vi.fn(async () => settingsFixture),
  previewRetentionChange: vi.fn(),
  applyRetentionToExisting: vi.fn(),
  saveIdentitySettings: vi.fn(async () => settingsFixture),
  setOnboardingCompleted: vi.fn(async () => settingsFixture),
  getModelMigrationPreview: vi.fn(),
  migrateEmbeddingModel: vi.fn(),
  downloadAsrModel: vi.fn(),
  cancelAsrModelDownload: vi.fn(),
  deleteAsrModel: vi.fn(),
}));

const checkForUpdatesMock = checkForUpdates as unknown as ReturnType<
  typeof vi.fn
>;

describe("App", () => {
  beforeEach(async () => {
    vi.clearAllMocks();
    localStorage.clear();
    useAppStore.setState({ language: "ru", view: "meetings" });
    useMeetingsStore.setState(useMeetingsStore.getInitialState(), true);
    usePeopleStore.setState(usePeopleStore.getInitialState(), true);
    useSettingsStore.setState(useSettingsStore.getInitialState(), true);
    await i18n.changeLanguage("ru");
  });

  it("renders the shell with an empty meeting list", async () => {
    render(<App />);

    expect(screen.getByText("MeetingMemory")).toBeInTheDocument();
    expect(
      await screen.findByRole("heading", { name: "Встречи" }),
    ).toBeInTheDocument();
    expect(await screen.findByText("Пока нет встреч")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Импортировать запись" }),
    ).toBeInTheDocument();
  });

  it("switches the interface to English and persists the choice", async () => {
    const user = userEvent.setup();
    render(<App />);

    await user.click(screen.getByRole("button", { name: "English" }));

    expect(
      await screen.findByRole("heading", { name: "Meetings" }),
    ).toBeInTheDocument();
    expect(await screen.findByText("No meetings yet")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Import recording" }),
    ).toBeInTheDocument();
    expect(useAppStore.getState().language).toBe("en");
    expect(localStorage.getItem(LANGUAGE_STORAGE_KEY)).toBe("en");
    expect(document.documentElement.lang).toBe("en");
  });

  it("does not run the background update check in tests", async () => {
    render(<App />);

    expect(await screen.findByText("Пока нет встреч")).toBeInTheDocument();
    expect(checkForUpdatesMock).not.toHaveBeenCalled();
  });

  it("switches between meetings and people", async () => {
    const user = userEvent.setup();
    render(<App />);

    await user.click(await screen.findByRole("button", { name: "Люди" }));

    expect(
      await screen.findByRole("heading", { name: "Люди" }),
    ).toBeInTheDocument();
    expect(useAppStore.getState().view).toBe("people");

    await user.click(screen.getByRole("button", { name: "Встречи" }));

    expect(
      await screen.findByRole("heading", { name: "Встречи" }),
    ).toBeInTheDocument();
    expect(useAppStore.getState().view).toBe("meetings");
  });
});
