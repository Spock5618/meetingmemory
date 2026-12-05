import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { beforeEach, describe, expect, it, vi, type Mock } from "vitest";

import i18n from "@/i18n";
import { MeetingsScreen } from "./MeetingsScreen";
import { useMeetingsStore } from "./useMeetingsStore";
import type {
  JobView,
  MeetingDetail,
  MeetingListItem,
  MeetingView,
  RuntimeStatus,
  SegmentView,
} from "./types";

type Handler = (args?: Record<string, unknown>) => unknown;

const invokeMock = invoke as unknown as Mock;
const openMock = open as unknown as Mock;
const webviewMock = getCurrentWebview as unknown as Mock;

const runtime: RuntimeStatus = {
  asrConfigured: true,
  diarizerConfigured: true,
  audioRetentionDays: 7,
  appVersion: "0.1.0",
};

function job(overrides: Partial<JobView> = {}): JobView {
  return {
    status: "running",
    progress: 0.45,
    attempts: 1,
    error: null,
    nextRetryAt: null,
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

function detailFor(
  item: MeetingListItem,
  overrides: Partial<MeetingDetail> = {},
): MeetingDetail {
  const { job: itemJob, ...base } = item;
  const meeting: MeetingView = {
    ...base,
    asrProvider: "synthetic-asr",
    asrModel: "synthetic-model",
    audioDeleteAfter: null,
  };
  return { meeting, speakers: [], segments: [], job: itemJob, ...overrides };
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

let dragDropHandler: ((event: { payload: unknown }) => void) | null = null;

beforeEach(async () => {
  localStorage.clear();
  useMeetingsStore.setState(useMeetingsStore.getInitialState(), true);
  await i18n.changeLanguage("ru");
  dragDropHandler = null;
  webviewMock.mockReturnValue({
    onDragDropEvent: vi.fn(async (handler: (event: { payload: unknown }) => void) => {
      dragDropHandler = handler;
      return () => undefined;
    }),
  } as never);
  openMock.mockReset();
});

describe("MeetingsScreen", () => {
  it("imports a recording, starts processing, and selects it", async () => {
    const user = userEvent.setup();
    const item = meetingItem({ status: "imported" });
    const detail = detailFor(item);
    const processing = {
      ...detail,
      meeting: { ...detail.meeting, status: "processing" as const },
      job: job({ status: "pending", progress: 0, attempts: 0 }),
    };
    let list: MeetingListItem[] = [];

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => list,
      import_meeting: (args?: Record<string, unknown>) => {
        expect(args?.path).toBe("/tmp/synthetic.wav");
        list = [item];
        return item;
      },
      get_meeting: () => detail,
      meeting_audio_source: () => null,
      start_meeting: () => {
        list = [{ ...item, status: "processing", job: processing.job }];
        return processing;
      },
    });
    openMock.mockResolvedValue("/tmp/synthetic.wav");

    render(<MeetingsScreen />);
    expect(await screen.findByText("Пока нет встреч")).toBeInTheDocument();

    await user.click(
      screen.getByRole("button", { name: "Импортировать запись" }),
    );

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("import_meeting", {
        path: "/tmp/synthetic.wav",
      }),
    );
    expect(invokeMock).toHaveBeenCalledWith("start_meeting", {
      meetingId: "mtg_1",
    });
    expect(
      await screen.findByRole("heading", { name: "Synthetic sync" }),
    ).toBeInTheDocument();
  });

  it("shows status, progress, date, and duration in the list", async () => {
    const item = meetingItem({
      status: "processing",
      job: job({ progress: 0.45, attempts: 2 }),
    });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item),
      meeting_audio_source: () => null,
    });

    render(<MeetingsScreen />);

    expect(
      (await screen.findAllByText(/Определение спикеров/)).length,
    ).toBeGreaterThan(0);
    const progress = screen.getAllByRole("progressbar")[0];
    expect(progress).toHaveAttribute("aria-valuenow", "45");
    expect(screen.getAllByText("2 мин 5 с").length).toBeGreaterThan(0);
    expect(
      screen
        .getAllByText(
          (_content, element) =>
            element?.tagName === "SPAN" &&
            element.textContent?.includes("Попытки: 2") === true,
        )
        .length,
    ).toBeGreaterThan(0);
  });

  it("shows a localized error when loading the list fails", async () => {
    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => {
        throw { code: "database_error" };
      },
    });

    render(<MeetingsScreen />);

    expect(
      await screen.findByText("Локальная база данных вернула ошибку."),
    ).toBeInTheDocument();
  });

  it("loads the detail card with speakers and a transcript", async () => {
    const item = meetingItem();
    const detail = detailFor(item, {
      speakers: [
        {
          localLabel: "SPK_00",
          personId: "spk_0001",
          name: "Person A",
          status: "confirmed",
          confidence: 0.9,
          speechMs: 2_000,
          color: null,
        },
      ],
      segments: [
        {
          startMs: 5_000,
          endMs: 9_000,
          localLabel: "SPK_00",
          speakerId: "spk_0001",
          speakerName: "Person A",
          text: "Synthetic transcript text",
        },
      ],
    });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detail,
      meeting_audio_source: () => "/tmp/audio.wav",
    });

    render(<MeetingsScreen />);

    expect(
      (await screen.findAllByText("Person A")).length,
    ).toBeGreaterThan(0);
    expect(screen.getByText("Synthetic transcript text")).toBeInTheDocument();
    expect(screen.getByLabelText("Аудио встречи")).toBeInTheDocument();
  });

  it("seeks and highlights a transcript row on click", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    const segment: SegmentView = {
      startMs: 5_000,
      endMs: 9_000,
      localLabel: "SPK_00",
      speakerId: null,
      speakerName: null,
      text: "Synthetic transcript text",
    };
    const detail = detailFor(item, { segments: [segment] });
    const play = vi.fn().mockResolvedValue(undefined);

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detail,
      meeting_audio_source: () => "/tmp/audio.wav",
    });
    Object.defineProperty(window.HTMLMediaElement.prototype, "play", {
      configurable: true,
      value: play,
    });
    let currentTime = 0;
    Object.defineProperty(window.HTMLMediaElement.prototype, "currentTime", {
      configurable: true,
      get: () => currentTime,
      set: (value: number) => {
        currentTime = value;
      },
    });

    render(<MeetingsScreen />);
    const audio = (await screen.findByLabelText(
      "Аудио встречи",
    )) as HTMLAudioElement;

    await user.click(
      screen.getByRole("button", { name: "Воспроизвести с 00:05" }),
    );

    expect(audio.currentTime).toBe(5);
    expect(play).toHaveBeenCalled();
    expect(
      screen.getByRole("button", { name: "Воспроизвести с 00:05" }),
    ).toHaveAttribute("aria-current", "true");
  });

  it("keeps the transcript when retention removed the audio", async () => {
    const item = meetingItem({ audioAvailable: false });
    const detail = detailFor(item, {
      meeting: {
        ...detailFor(item).meeting,
        audioAvailable: false,
      },
      segments: [
        {
          startMs: 0,
          endMs: 2_000,
          localLabel: "SPK_00",
          speakerId: null,
          speakerName: null,
          text: "Synthetic transcript text",
        },
      ],
    });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detail,
      meeting_audio_source: () => null,
    });

    render(<MeetingsScreen />);

    expect(
      await screen.findByText(
        "Аудио удалено по политике хранения. Транскрипт остаётся доступен.",
      ),
    ).toBeInTheDocument();
    expect(screen.getByText("Synthetic transcript text")).toBeInTheDocument();
    expect(screen.queryByLabelText("Аудио встречи")).not.toBeInTheDocument();
  });

  it("starts and cancels processing from the card", async () => {
    const user = userEvent.setup();
    const imported = meetingItem({ status: "imported" });
    const processing = meetingItem({
      status: "processing",
      job: job({ status: "running" }),
    });
    let current = imported;

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [current],
      get_meeting: () => detailFor(current),
      meeting_audio_source: () => null,
      start_meeting: () => {
        current = processing;
        return detailFor(processing);
      },
      cancel_meeting: () => {
        current = imported;
        return detailFor(imported);
      },
    });

    render(<MeetingsScreen />);

    await user.click(
      await screen.findByRole("button", { name: "Запустить обработку" }),
    );
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("start_meeting", {
        meetingId: "mtg_1",
      }),
    );

    await user.click(
      await screen.findByRole("button", { name: "Отменить обработку" }),
    );
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("cancel_meeting", {
        meetingId: "mtg_1",
      }),
    );
  });

  it("rejects a drop with more than one file", async () => {
    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [],
    });

    render(<MeetingsScreen />);
    await waitFor(() => expect(dragDropHandler).not.toBeNull());

    act(() => {
      dragDropHandler?.({
        payload: {
          type: "drop",
          paths: ["/tmp/a.wav", "/tmp/b.wav"],
          position: { x: 0, y: 0 },
        },
      });
    });

    expect(
      await screen.findByText("Импортируйте один файл за раз."),
    ).toBeInTheDocument();
    expect(invokeMock).not.toHaveBeenCalledWith(
      "import_meeting",
      expect.anything(),
    );
  });

  it("reports a directory drop with the localized source error", async () => {
    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [],
      import_meeting: () => {
        throw { code: "source_not_file" };
      },
    });

    render(<MeetingsScreen />);
    await waitFor(() => expect(dragDropHandler).not.toBeNull());

    act(() => {
      dragDropHandler?.({
        payload: {
          type: "drop",
          paths: ["/tmp/a-directory"],
          position: { x: 0, y: 0 },
        },
      });
    });

    expect(await screen.findByText("Это не файл.")).toBeInTheDocument();
  });

  it("shows a runtime banner when ASR is not configured", async () => {
    mockInvoke({
      runtime_status: () => ({ ...runtime, asrConfigured: false }),
      list_meetings: () => [],
    });

    render(<MeetingsScreen />);

    expect(
      await screen.findByText(
        "ASR не настроен. Задайте MEETINGMEMORY_ASR_URL, чтобы включить обработку.",
      ),
    ).toBeInTheDocument();
  });
});
