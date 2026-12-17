import { act, render, screen, waitFor } from "@testing-library/react";
import { listen } from "@tauri-apps/api/event";
import { check as checkForUpdates } from "@tauri-apps/plugin-updater";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi, type Mock } from "vitest";

import App from "@/App";
import * as meetingsApi from "@/features/meetings/api";
import i18n, { LANGUAGE_STORAGE_KEY } from "@/i18n";
import { THEME_STORAGE_KEY } from "@/lib/theme";
import { useAppStore } from "@/stores/useAppStore";
import { useMeetingsStore } from "@/features/meetings/useMeetingsStore";
import type {
  JobView,
  MeetingListItem,
  MeetingView,
} from "@/features/meetings/types";
import { usePeopleStore } from "@/features/people/usePeopleStore";
import { useSettingsStore } from "@/features/settings/useSettingsStore";
import { useToastStore } from "@/stores/useToastStore";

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
  retryAutoExport: vi.fn(),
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
  retention: { mode: "days", days: 7, maxDays: 3650 },
  export: {
    dir: null,
    auto: false,
    locale: "ru",
    readyCount: 0,
    dirAvailable: false,
    dirError: null,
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
  chooseExportDirectory: vi.fn(async () => null),
  saveExportSettings: vi.fn(async () => settingsFixture),
  exportAllReady: vi.fn(),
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
const listMeetingsMock = meetingsApi.listMeetings as unknown as Mock;
const getMeetingMock = meetingsApi.getMeeting as unknown as Mock;
const meetingAudioSourceMock =
  meetingsApi.meetingAudioSource as unknown as Mock;

type MediaListener = (event: { matches: boolean }) => void;
let mediaListeners: MediaListener[] = [];
const addMediaListener = vi.fn(
  (_event: string, listener: MediaListener) => {
    mediaListeners.push(listener);
  },
);
const removeMediaListener = vi.fn(
  (_event: string, listener: MediaListener) => {
    mediaListeners = mediaListeners.filter((entry) => entry !== listener);
  },
);

function jobView(overrides: Partial<JobView> = {}): JobView {
  return {
    status: "running",
    progress: 0.45,
    attempts: 1,
    error: null,
    nextRetryAt: null,
    createdAt: "2026-12-05T10:00:00Z",
    updatedAt: "2026-12-05T10:00:10Z",
    active: true,
    ...overrides,
  };
}

function meetingItem(
  overrides: Partial<MeetingListItem> = {},
): MeetingListItem {
  return {
    id: "mtg_1",
    title: "Synthetic sync",
    startedAt: "2026-12-05T10:00:00Z",
    durationMs: 125_000,
    status: "ready",
    language: "en",
    audioAvailable: true,
    job: null,
    ...overrides,
  };
}

function meetingDetail(item: MeetingListItem): {
  meeting: MeetingView;
  speakers: [];
  segments: [];
  job: JobView | null;
} {
  const { job, ...base } = item;
  return {
    meeting: {
      ...base,
      asrProvider: "synthetic-asr",
      asrModel: "synthetic-model",
      audioDeleteAfter: null,
    },
    speakers: [],
    segments: [],
    job,
  };
}

async function flushPromises() {
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
  });
}

function mockMatchMedia(matches: boolean) {
  window.matchMedia = vi.fn(() => ({
    matches,
    media: "(prefers-color-scheme: dark)",
    onchange: null,
    addEventListener: addMediaListener,
    removeEventListener: removeMediaListener,
    addListener: vi.fn(),
    removeListener: vi.fn(),
    dispatchEvent: vi.fn(),
  })) as unknown as typeof window.matchMedia;
}

describe("App", () => {
  beforeEach(async () => {
    vi.clearAllMocks();
    localStorage.clear();
    mediaListeners = [];
    mockMatchMedia(false);
    document.documentElement.classList.remove("dark");
    document.documentElement.style.colorScheme = "";
    document.documentElement.style.backgroundColor = "";
    useAppStore.setState({
      language: "ru",
      view: "meetings",
      theme: "system",
    });
    useToastStore.getState().reset();
    useMeetingsStore.setState(useMeetingsStore.getInitialState(), true);
    usePeopleStore.setState(usePeopleStore.getInitialState(), true);
    useSettingsStore.setState(useSettingsStore.getInitialState(), true);
    listMeetingsMock.mockResolvedValue([]);
    getMeetingMock.mockReset();
    meetingAudioSourceMock.mockResolvedValue(null);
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
    expect(listMeetingsMock).toHaveBeenCalledTimes(1);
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

    await user.click(
      await screen.findByRole("button", { name: "Справочник голосов" }),
    );

    expect(
      await screen.findByRole("heading", { name: "Справочник голосов" }),
    ).toBeInTheDocument();
    expect(useAppStore.getState().view).toBe("people");

    await user.click(screen.getByRole("button", { name: "Встречи" }));

    expect(
      await screen.findByRole("heading", { name: "Встречи" }),
    ).toBeInTheDocument();
    expect(useAppStore.getState().view).toBe("meetings");
  });

  it("applies the saved dark theme on startup", async () => {
    localStorage.setItem(THEME_STORAGE_KEY, "dark");
    useAppStore.setState({ theme: "dark" });

    render(<App />);

    await waitFor(() =>
      expect(document.documentElement).toHaveClass("dark"),
    );
    expect(document.documentElement.style.colorScheme).toBe("dark");
  });

  it("follows the OS preference in system mode and unsubscribes", async () => {
    const { unmount } = render(<App />);

    await waitFor(() =>
      expect(addMediaListener).toHaveBeenCalledWith(
        "change",
        expect.any(Function),
      ),
    );
    expect(document.documentElement).not.toHaveClass("dark");

    act(() => {
      for (const listener of mediaListeners) {
        listener({ matches: true });
      }
    });

    await waitFor(() =>
      expect(document.documentElement).toHaveClass("dark"),
    );
    expect(document.documentElement.style.colorScheme).toBe("dark");

    unmount();
    expect(removeMediaListener).toHaveBeenCalledWith(
      "change",
      expect.any(Function),
    );
  });

  it("resets the theme to system when the OS switches back", async () => {
    const { unmount } = render(<App />);

    await waitFor(() =>
      expect(addMediaListener).toHaveBeenCalledWith(
        "change",
        expect.any(Function),
      ),
    );
    act(() => {
      for (const listener of mediaListeners) {
        listener({ matches: true });
      }
    });
    await waitFor(() =>
      expect(document.documentElement).toHaveClass("dark"),
    );

    act(() => {
      for (const listener of mediaListeners) {
        listener({ matches: false });
      }
    });
    await waitFor(() =>
      expect(document.documentElement).not.toHaveClass("dark"),
    );

    unmount();
  });
});

describe("global processing polling", () => {
  afterEach(() => {
    useToastStore.getState().reset();
    vi.useRealTimers();
  });

  it("updates active meetings outside the meetings screen and toasts completion", async () => {
    vi.useFakeTimers();
    useAppStore.setState({ view: "people" });
    const active = meetingItem({
      status: "processing",
      job: jobView({ status: "running", active: true }),
    });
    const ready = meetingItem({ status: "ready", job: null });
    let current = active;
    listMeetingsMock.mockImplementation(async () => [current]);

    render(<App />);
    await flushPromises();
    expect(useMeetingsStore.getState().meetings).toHaveLength(1);
    expect(useToastStore.getState().toasts).toHaveLength(0);
    expect(listMeetingsMock).toHaveBeenCalledTimes(1);

    current = ready;
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });
    await flushPromises();

    const message = screen.getByText(
      "Встреча «Synthetic sync» готова.",
    );
    expect(message).toBeInTheDocument();
    expect(message.closest('[role="status"]')).toHaveAttribute(
      "aria-live",
      "polite",
    );
  });

  it("toasts terminal failure with a localized error and fallback for unknown codes", async () => {
    vi.useFakeTimers();
    useAppStore.setState({ view: "people" });
    const active = meetingItem({
      id: "mtg_1",
      status: "processing",
      job: jobView({ status: "running", active: true }),
    });
    const activeUnknown = meetingItem({
      id: "mtg_2",
      title: "Synthetic unknown",
      status: "processing",
      job: jobView({ status: "running", active: true }),
    });
    const failed = meetingItem({
      id: "mtg_1",
      title: "Synthetic failed",
      status: "failed",
      job: jobView({
        status: "failed",
        active: false,
        error: "asr_timeout",
      }),
    });
    const failedUnknown = meetingItem({
      id: "mtg_2",
      title: "Synthetic unknown",
      status: "failed",
      job: jobView({
        status: "failed",
        active: false,
        error: "raw backend failure",
      }),
    });
    let current: MeetingListItem[] = [active, activeUnknown];
    listMeetingsMock.mockImplementation(async () => current);

    render(<App />);
    await flushPromises();
    expect(useToastStore.getState().toasts).toHaveLength(0);

    current = [failed, failedUnknown];
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });
    await flushPromises();
    await flushPromises();

    const alerts = screen.getAllByRole("alert");
    expect(alerts.map((alert) => alert.textContent)).toEqual([
      "Встреча «Synthetic failed»: Локальное распознавание не уложилось в лимит времени.",
      "Встреча «Synthetic unknown»: Неизвестная ошибка.",
    ]);
  });

  it("does not toast meetings already ready or failed on first load", async () => {
    vi.useFakeTimers();
    useAppStore.setState({ view: "people" });
    listMeetingsMock.mockResolvedValue([
      meetingItem({ id: "mtg_1" }),
      meetingItem({
        id: "mtg_2",
        title: "Synthetic failed",
        status: "failed",
        job: jobView({ status: "failed", active: false, error: "asr_timeout" }),
      }),
    ]);

    render(<App />);
    await flushPromises();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });

    expect(useToastStore.getState().toasts).toHaveLength(0);
  });

  it("does not toast intermediate retries, cancellation, deletion, or poll errors", async () => {
    vi.useFakeTimers();
    useAppStore.setState({ view: "people" });
    const active = meetingItem({
      status: "processing",
      job: jobView({ status: "running", active: true }),
    });
    const retry = meetingItem({
      status: "failed",
      job: jobView({
        status: "failed",
        active: false,
        error: "asr_timeout",
        nextRetryAt: "2026-12-05T10:01:00Z",
      }),
    });
    const imported = meetingItem({
      status: "imported",
      job: jobView({ status: "cancelled", active: false }),
    });
    let current: MeetingListItem[] = [active];
    listMeetingsMock.mockImplementation(async () => current);

    render(<App />);
    await flushPromises();

    current = [retry];
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });
    expect(useToastStore.getState().toasts).toHaveLength(0);

    current = [active];
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });
    expect(useToastStore.getState().toasts).toHaveLength(0);

    current = [imported];
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });
    expect(useToastStore.getState().toasts).toHaveLength(0);

    current = [active];
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });
    current = [];
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });
    expect(useToastStore.getState().toasts).toHaveLength(0);

    current = [active];
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });
    listMeetingsMock.mockRejectedValue({ code: "database_error" });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });
    await flushPromises();
    expect(useToastStore.getState().toasts).toHaveLength(0);
  });

  it("shows auto-export failures with a retry action", async () => {
    const listenMock = listen as unknown as Mock;
    const retryMock = meetingsApi.retryAutoExport as unknown as Mock;
    let handler:
      | ((event: {
          payload: { meetingId: string; code: string };
        }) => void)
      | undefined;
    listenMock.mockImplementation(
      async (
        _event: string,
        callback: (event: {
          payload: { meetingId: string; code: string };
        }) => void,
      ) => {
        handler = callback;
        return () => undefined;
      },
    );
    listMeetingsMock.mockResolvedValue([meetingItem()]);
    retryMock.mockResolvedValue({
      jsonFile: "2026-12-05 00-00 — Synthetic sync — mtg_1.json",
      markdownFile: "2026-12-05 00-00 — Synthetic sync — mtg_1.md",
    });
    const user = userEvent.setup();

    render(<App />);
    await flushPromises();
    await waitFor(() => expect(handler).toBeDefined());

    act(() => {
      handler?.({
        payload: { meetingId: "mtg_1", code: "export_dir_missing" },
      });
    });

    expect(
      screen.getByText(/Авто-экспорт не удался: Synthetic sync\./),
    ).toBeInTheDocument();
    expect(
      screen.getByText(/Папка экспорта не найдена/),
    ).toBeInTheDocument();

    await user.click(
      screen.getByRole("button", { name: "Повторить экспорт" }),
    );
    await waitFor(() => expect(retryMock).toHaveBeenCalledWith("mtg_1"));
    expect(
      await screen.findByText(/Экспорт повторён:/),
    ).toBeInTheDocument();
  });

  it("shows a safe error toast when the retry fails", async () => {
    const listenMock = listen as unknown as Mock;
    const retryMock = meetingsApi.retryAutoExport as unknown as Mock;
    let handler:
      | ((event: {
          payload: { meetingId: string; code: string };
        }) => void)
      | undefined;
    listenMock.mockImplementation(
      async (
        _event: string,
        callback: (event: {
          payload: { meetingId: string; code: string };
        }) => void,
      ) => {
        handler = callback;
        return () => undefined;
      },
    );
    listMeetingsMock.mockResolvedValue([meetingItem()]);
    retryMock.mockRejectedValue({ code: "export_dir_missing" });
    const user = userEvent.setup();

    render(<App />);
    await flushPromises();
    await waitFor(() => expect(handler).toBeDefined());

    act(() => {
      handler?.({
        payload: { meetingId: "mtg_1", code: "export_dir_unwritable" },
      });
    });
    await user.click(
      screen.getByRole("button", { name: "Повторить экспорт" }),
    );
    await waitFor(() => expect(retryMock).toHaveBeenCalledWith("mtg_1"));
    const failure = await screen.findByText(
      "Папка экспорта не найдена. Выберите папку заново в настройках.",
    );
    expect(failure).toBeInTheDocument();
    expect(failure).not.toHaveTextContent("/tmp/");
  });

  it("shows the completion toast while the same meeting card is open", async () => {
    vi.useFakeTimers();
    useAppStore.setState({ view: "meetings" });
    const active = meetingItem({
      status: "processing",
      job: jobView({ status: "running", active: true }),
    });
    const ready = meetingItem({ status: "ready", job: null });
    let current = active;
    listMeetingsMock.mockImplementation(async () => [current]);
    getMeetingMock.mockImplementation(async () => meetingDetail(current));
    meetingAudioSourceMock.mockResolvedValue(null);

    render(<App />);
    await flushPromises();
    expect(searchDetailHeading("Synthetic sync")).toBe(true);

    current = ready;
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1000);
    });
    await flushPromises();

    expect(
      screen.getByText("Встреча «Synthetic sync» готова."),
    ).toBeInTheDocument();
    expect(searchDetailHeading("Synthetic sync")).toBe(true);
  });
});

function searchDetailHeading(title: string): boolean {
  return screen.queryByRole("heading", { name: title }) !== null;
}
