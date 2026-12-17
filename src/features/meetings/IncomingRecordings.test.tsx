import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { beforeEach, describe, expect, it, vi, type Mock } from "vitest";

import { Toaster } from "@/components/ui/toast";
import i18n from "@/i18n";
import { useAppStore } from "@/stores/useAppStore";
import { useToastStore } from "@/stores/useToastStore";

import { MeetingsScreen } from "./MeetingsScreen";
import { useMeetingsStore } from "./useMeetingsStore";
import type {
  ImportCandidateView,
  MeetingDetail,
  MeetingListItem,
  MeetingView,
  RuntimeStatus,
  WatchScanResult,
} from "./types";

type Handler = (args?: Record<string, unknown>) => unknown;

const invokeMock = invoke as unknown as Mock;
const webviewMock = getCurrentWebview as unknown as Mock;

const runtime: RuntimeStatus = {
  asrConfigured: true,
  localAsrConfigured: false,
  asrEngineAvailable: true,
  activeAsrModel: null,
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
};

function meetingItem(
  overrides: Partial<MeetingListItem> = {},
): MeetingListItem {
  return {
    id: "mtg_1",
    title: "Synthetic sync",
    startedAt: "2026-12-05T10:00:00Z",
    durationMs: 125_000,
    status: "imported",
    language: "en",
    audioAvailable: true,
    job: null,
    ...overrides,
  };
}

function detailFor(item: MeetingListItem): MeetingDetail {
  const { job, ...base } = item;
  const meeting: MeetingView = {
    ...base,
    asrProvider: null,
    asrModel: null,
    audioDeleteAfter: null,
  };
  return { meeting, speakers: [], segments: [], job };
}

function candidate(
  overrides: Partial<ImportCandidateView> = {},
): ImportCandidateView {
  return {
    fingerprint: "fp_1",
    fileName: "call.mp3",
    sizeBytes: 2048,
    modifiedAt: "2026-12-05T10:00:00Z",
    ...overrides,
  };
}

function scanResult(
  candidates: ImportCandidateView[],
): WatchScanResult {
  return {
    candidates,
    newCount: candidates.length,
    dirAvailable: true,
    dirError: null,
  };
}

function mockInvoke(handlers: Record<string, Handler>) {
  invokeMock.mockReset();
  invokeMock.mockImplementation(
    async (command: string, args?: Record<string, unknown>) => {
      const handler = handlers[command];
      if (!handler) {
        throw { code: "internal_error" };
      }
      return handler(args);
    },
  );
}

function renderScreen() {
  return render(
    <>
      <MeetingsScreen />
      <Toaster />
    </>,
  );
}

beforeEach(async () => {
  localStorage.clear();
  useToastStore.getState().reset();
  useMeetingsStore.setState(useMeetingsStore.getInitialState(), true);
  useAppStore.setState({ view: "meetings" });
  await i18n.changeLanguage("ru");
  webviewMock.mockReturnValue({
    onDragDropEvent: vi.fn(async () => () => undefined),
  } as never);
});

describe("IncomingRecordings", () => {
  it("recognizes a candidate with start = true and refreshes the list", async () => {
    const user = userEvent.setup();
    const imported = meetingItem({ id: "mtg_2", title: "call" });
    const detail = detailFor(imported);
    let meetings: MeetingListItem[] = [];

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => meetings,
      get_meeting: () => detail,
      meeting_audio_source: () => null,
      scan_import_folder: () =>
        meetings.length > 0 ? scanResult([]) : scanResult([candidate()]),
      import_from_watch: (args?: Record<string, unknown>) => {
        expect(args).toEqual({ fingerprint: "fp_1", start: true });
        meetings = [imported];
        return detail;
      },
    });

    renderScreen();

    expect(
      await screen.findByRole("heading", { name: /Входящие/ }),
    ).toBeInTheDocument();
    expect(screen.getByText("call.mp3")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Распознать" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("import_from_watch", {
        fingerprint: "fp_1",
        start: true,
      }),
    );
    await waitFor(() => expect(screen.queryByText("call.mp3")).not.toBeInTheDocument());
    expect(
      await screen.findByText(/импортирована, распознавание запущено/),
    ).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledWith("list_meetings");
  });

  it("adds a candidate without starting processing", async () => {
    const user = userEvent.setup();
    const imported = meetingItem({ id: "mtg_2", title: "call" });
    const detail = detailFor(imported);
    let meetings: MeetingListItem[] = [];

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => meetings,
      get_meeting: () => detail,
      meeting_audio_source: () => null,
      scan_import_folder: () =>
        meetings.length > 0 ? scanResult([]) : scanResult([candidate()]),
      import_from_watch: (args?: Record<string, unknown>) => {
        expect(args).toEqual({ fingerprint: "fp_1", start: false });
        meetings = [imported];
        return detail;
      },
    });

    renderScreen();
    await screen.findByText("call.mp3");

    await user.click(screen.getByRole("button", { name: "Добавить" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("import_from_watch", {
        fingerprint: "fp_1",
        start: false,
      }),
    );
    await waitFor(() => expect(screen.queryByText("call.mp3")).not.toBeInTheDocument());
    expect(await screen.findByText(/добавлена/)).toBeInTheDocument();
  });

  it("skips a candidate and removes it from the list", async () => {
    const user = userEvent.setup();

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [],
      get_meeting: () => {
        throw { code: "meeting_not_found" };
      },
      meeting_audio_source: () => null,
      scan_import_folder: () => scanResult([candidate()]),
      ignore_watched_file: (args?: Record<string, unknown>) => {
        expect(args).toEqual({ fingerprint: "fp_1" });
        return null;
      },
    });

    renderScreen();
    await screen.findByText("call.mp3");

    await user.click(screen.getByRole("button", { name: "Пропустить" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("ignore_watched_file", {
        fingerprint: "fp_1",
      }),
    );
    await waitFor(() => expect(screen.queryByText("call.mp3")).not.toBeInTheDocument());
  });

  it("shows a localized import error with the file name and no path", async () => {
    const user = userEvent.setup();

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [],
      get_meeting: () => {
        throw { code: "meeting_not_found" };
      },
      meeting_audio_source: () => null,
      scan_import_folder: () => scanResult([candidate()]),
      import_from_watch: () => {
        throw { code: "watch_file_changed" };
      },
    });

    renderScreen();
    await screen.findByText("call.mp3");

    await user.click(screen.getByRole("button", { name: "Распознать" }));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("call.mp3");
    expect(alert).toHaveTextContent("Файл изменился перед импортом");
    expect(alert).not.toHaveTextContent("/home");
    expect(screen.getByText("call.mp3")).toBeInTheDocument();
  });

  it("hides the block when the folder has no new files", async () => {
    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [],
      get_meeting: () => {
        throw { code: "meeting_not_found" };
      },
      meeting_audio_source: () => null,
      scan_import_folder: () => scanResult([]),
    });

    renderScreen();
    expect(await screen.findByText("Пока нет встреч")).toBeInTheDocument();
    expect(
      screen.queryByRole("heading", { name: /Входящие/ }),
    ).not.toBeInTheDocument();
  });

  it("keeps the screen working when the scan fails", async () => {
    const item = meetingItem({ status: "ready" });
    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item),
      meeting_audio_source: () => null,
      scan_import_folder: () => {
        throw { code: "internal_error" };
      },
    });

    renderScreen();
    expect(await screen.findByText("Synthetic sync")).toBeInTheDocument();
    expect(
      screen.queryByRole("heading", { name: /Входящие/ }),
    ).not.toBeInTheDocument();
    expect(useToastStore.getState().toasts).toHaveLength(0);
  });

  it("refreshes the folder on demand", async () => {
    const user = userEvent.setup();
    let scans = 0;

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [],
      get_meeting: () => {
        throw { code: "meeting_not_found" };
      },
      meeting_audio_source: () => null,
      scan_import_folder: () => {
        scans += 1;
        return scanResult(scans === 1 ? [candidate()] : []);
      },
    });

    renderScreen();
    await screen.findByText("call.mp3");

    await user.click(screen.getByRole("button", { name: "Обновить" }));

    await waitFor(() => expect(scans).toBe(2));
    await waitFor(() => expect(screen.queryByText("call.mp3")).not.toBeInTheDocument());
  });
});
