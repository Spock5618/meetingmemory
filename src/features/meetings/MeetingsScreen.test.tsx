import {
  act,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { beforeEach, describe, expect, it, vi, type Mock } from "vitest";

import { Toaster } from "@/components/ui/toast";
import i18n from "@/i18n";
import { useAppStore } from "@/stores/useAppStore";
import { useToastStore } from "@/stores/useToastStore";

import { MeetingsScreen } from "./MeetingsScreen";
import { useMeetingsStore } from "./useMeetingsStore";
import type {
  JobView,
  MeetingDetail,
  MeetingListItem,
  MeetingView,
  RuntimeStatus,
  SegmentView,
  SpeakerView,
} from "./types";

type Handler = (args?: Record<string, unknown>) => unknown;

const invokeMock = invoke as unknown as Mock;
const openMock = open as unknown as Mock;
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

function job(overrides: Partial<JobView> = {}): JobView {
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

function speakerView(overrides: Partial<SpeakerView> = {}): SpeakerView {
  return {
    id: "ms_0001",
    localLabel: "SPK_00",
    personId: null,
    profileId: null,
    name: null,
    nameHidden: false,
    status: "needs_review",
    confidence: 0.75,
    margin: 0.15,
    quality: 0.9,
    speechMs: 60_000,
    color: null,
    candidates: [],
    excerpt: { startMs: 5_000, endMs: 12_000 },
    turns: [
      { startMs: 0, endMs: 30_000 },
      { startMs: 40_000, endMs: 70_000 },
    ],
    profileEligibility: "eligible",
    profileAdd: "not_linked",
    ...overrides,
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

let dragDropHandler: ((event: { payload: unknown }) => void) | null = null;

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
  it("shows the stable speaker id when the name is hidden", async () => {
    const item = meetingItem();
    const detail = detailFor(item, {
      speakers: [
        speakerView({
          personId: "spk_0001",
          profileId: "vp_0001",
          name: "Person A",
          nameHidden: true,
          status: "confirmed",
        }),
      ],
      segments: [
        {
          startMs: 0,
          endMs: 1_000,
          localLabel: "SPK_00",
          speakerId: "spk_0001",
          speakerName: null,
          text: "Synthetic line.",
          speakers: [
            {
              localLabel: "SPK_00",
              personId: "spk_0001",
              name: null,
              similarity: 0.9,
              suggested: false,
              belowThreshold: false,
            },
          ],
          overlap: false,
          status: "ok",
        },
      ],
    });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detail,
      meeting_audio_source: () => null,
    });

    renderScreen();

    expect(await screen.findByText("Synthetic line.")).toBeInTheDocument();
    expect(screen.getAllByText(/spk_0001/).length).toBeGreaterThan(0);
    expect(screen.queryByText("Person A")).not.toBeInTheDocument();
  });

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

    renderScreen();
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

  it("shows status, stages, date, and duration in the list", async () => {
    const item = meetingItem({
      status: "processing",
      job: job({
        progress: 0.45,
        attempts: 2,
        createdAt: new Date(Date.now() - 125_000).toISOString(),
        updatedAt: new Date(Date.now() - 5_000).toISOString(),
      }),
    });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item),
      meeting_audio_source: () => null,
    });

    renderScreen();

    expect(
      (await screen.findAllByText("Определение спикеров")).length,
    ).toBeGreaterThan(0);
    expect(
      screen.getAllByText("Стадия 3 из 5").length,
    ).toBeGreaterThan(0);
    expect(
      screen.getAllByText(/^Всего: 02:0[5-9]$/).length,
    ).toBeGreaterThan(0);
    const progress = screen.getAllByRole("progressbar")[0];
    expect(progress).not.toHaveAttribute("aria-valuenow");
    expect(screen.queryByText(/45\s?%/)).not.toBeInTheDocument();
    expect(screen.queryByText(/Попытки/)).not.toBeInTheDocument();
    expect(screen.getAllByText("2 мин 5 с").length).toBeGreaterThan(0);
  });

  it("shows a localized error when loading the list fails", async () => {
    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => {
        throw { code: "database_error" };
      },
    });

    renderScreen();

    expect(
      await screen.findByText("Локальная база данных вернула ошибку."),
    ).toBeInTheDocument();
  });

  it("loads the detail card with speakers and a transcript", async () => {
    const item = meetingItem();
    const detail = detailFor(item, {
      speakers: [
        {
          id: "ms_0001",
          localLabel: "SPK_00",
          personId: "spk_0001",
          profileId: "vp_0001",
          name: "Person A",
          nameHidden: false,
          status: "confirmed",
          confidence: 0.9,
          margin: null,
          quality: 0.9,
          speechMs: 2_000,
          color: null,
          candidates: [],
          excerpt: { startMs: 0, endMs: 2_000 },
          turns: [{ startMs: 0, endMs: 2_000 }],
          profileEligibility: "speech_too_short",
          profileAdd: "not_linked",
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
          speakers: [
            {
              localLabel: "SPK_00",
              personId: "spk_0001",
              name: "Person A",
              similarity: 0.93,
              suggested: false,
              belowThreshold: false,
            },
          ],
          overlap: false,
          status: "ok",
        },
      ],
    });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detail,
      meeting_audio_source: () => "/tmp/audio.wav",
    });

    renderScreen();

    expect(
      (await screen.findAllByText(/Person A/)).length,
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
      speakers: [],
      overlap: false,
      status: "ok",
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

    renderScreen();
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
          speakers: [],
          overlap: false,
          status: "ok",
        },
      ],
    });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detail,
      meeting_audio_source: () => null,
    });

    renderScreen();

    expect(
      await screen.findByText(
        "Аудио удалено по политике хранения. Транскрипт, голосовые профили и примеры голоса остаются доступны.",
      ),
    ).toBeInTheDocument();
    expect(screen.getByText("Synthetic transcript text")).toBeInTheDocument();
    expect(screen.queryByLabelText("Аудио встречи")).not.toBeInTheDocument();
    const reprocess = screen.getByRole("button", {
      name: "Переобработать",
    });
    expect(reprocess).toBeDisabled();
    expect(reprocess).toHaveAttribute(
      "title",
      "Аудио удалено — импортируйте запись заново, чтобы переобработать встречу.",
    );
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

    renderScreen();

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

    renderScreen();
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

    renderScreen();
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

    renderScreen();

    expect(
      await screen.findByText(
        "ASR не настроен. Откройте настройки и укажите endpoint.",
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Открыть настройки" }),
    ).toBeInTheDocument();
  });

  it("shows a speaker summary and opens the people section", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    const named = speakerView({
      personId: "spk_0001",
      profileId: "vp_0001",
      name: "Person A",
      status: "confirmed",
    });
    const unnamed = speakerView({ id: "ms_0002", localLabel: "SPK_01" });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [named, unnamed] }),
      meeting_audio_source: () => null,
    });

    renderScreen();

    expect(
      await screen.findByText("Найдено 2 голоса · без имени: 1"),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Найти человека" }),
    ).not.toBeInTheDocument();

    await user.click(
      screen.getByRole("button", { name: "Проверить спикеров" }),
    );
    expect(useAppStore.getState().view).toBe("people");
  });

  it("counts every named speaker in the summary", async () => {
    const item = meetingItem();
    const first = speakerView({
      personId: "spk_0001",
      name: "Person A",
      status: "confirmed",
    });
    const second = speakerView({
      id: "ms_0002",
      localLabel: "SPK_01",
      personId: "spk_0002",
      name: "Person B",
      status: "auto",
    });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [first, second] }),
      meeting_audio_source: () => null,
    });

    renderScreen();

    expect(
      await screen.findByText("Найдено 2 голоса · все голоса с именем"),
    ).toBeInTheDocument();
  });

  it("shows other voices in the summary", async () => {
    const item = meetingItem();
    const known = speakerView({
      personId: "spk_0001",
      name: "Person A",
      status: "confirmed",
    });
    const unknown = speakerView({
      id: "ms_0002",
      localLabel: "SPK_UNKNOWN",
      status: "unknown",
      quality: 0,
      speechMs: 12_000,
      turns: [
        { startMs: 0, endMs: 1_000 },
        { startMs: 2_000, endMs: 3_000 },
        { startMs: 4_000, endMs: 5_000 },
      ],
      excerpt: { startMs: 2_000, endMs: 3_000 },
    });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [known, unknown] }),
      meeting_audio_source: () => null,
    });

    renderScreen();

    expect(
      await screen.findByText("Другие голоса (3 реплики)"),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Найти человека" }),
    ).not.toBeInTheDocument();
  });

  it("hides the speaker summary while processing is active", async () => {
    const item = meetingItem({
      status: "processing",
      job: job({ status: "running" }),
    });
    const speaker = speakerView({
      personId: "spk_0001",
      name: "Person A",
      status: "auto",
    });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [speaker] }),
      meeting_audio_source: () => null,
    });

    renderScreen();

    expect(
      await screen.findByRole("progressbar", { name: "Прогресс обработки" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Проверить спикеров" }),
    ).not.toBeInTheDocument();
  });

  it("shows the empty speaker state for a ready meeting", async () => {
    const item = meetingItem();

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item),
      meeting_audio_source: () => null,
    });

    renderScreen();

    expect(
      await screen.findByText("Голоса не найдены."),
    ).toBeInTheDocument();
  });

  it("pluralizes the other-voices counter in ru and en", async () => {
    expect(i18n.t("speakerReview.otherVoices", { count: 1 })).toBe(
      "Другие голоса (1 реплика)",
    );
    expect(i18n.t("speakerReview.otherVoices", { count: 3 })).toBe(
      "Другие голоса (3 реплики)",
    );
    expect(i18n.t("speakerReview.otherVoices", { count: 5 })).toBe(
      "Другие голоса (5 реплик)",
    );

    await i18n.changeLanguage("en");
    expect(i18n.t("speakerReview.otherVoices", { count: 1 })).toBe(
      "Other voices (1 turn)",
    );
    expect(i18n.t("speakerReview.otherVoices", { count: 3 })).toBe(
      "Other voices (3 turns)",
    );
    await i18n.changeLanguage("ru");
  });

  it("shows a localized error for a new speaker code", async () => {
    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => {
        throw { code: "speaker_not_found" };
      },
    });

    renderScreen();

    expect(await screen.findByText("Спикер не найден.")).toBeInTheDocument();
  });

});

describe("export", () => {
  it("exports a ready meeting into the chosen directory", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item),
      meeting_audio_source: () => null,
      export_meeting: (args?: Record<string, unknown>) => {
        expect(args).toEqual({
          meetingId: "mtg_1",
          directory: "/tmp/synthetic-export",
          locale: "ru",
        });
        return {
          jsonFile: "mtg_1.transcript.json",
          markdownFile: "mtg_1.transcript.md",
        };
      },
    });
    openMock.mockResolvedValue("/tmp/synthetic-export");

    renderScreen();
    const button = await screen.findByRole("button", { name: "Экспорт" });
    expect(button).toBeEnabled();
    await user.click(button);

    expect(openMock).toHaveBeenCalledWith({
      multiple: false,
      directory: true,
    });
    expect(
      await screen.findByText(
        "Экспортировано: mtg_1.transcript.json и mtg_1.transcript.md",
      ),
    ).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledWith("export_meeting", {
      meetingId: "mtg_1",
      directory: "/tmp/synthetic-export",
      locale: "ru",
    });
  });

  it("does not export when the directory dialog is cancelled", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item),
      meeting_audio_source: () => null,
    });
    openMock.mockResolvedValue(null);

    renderScreen();
    await user.click(await screen.findByRole("button", { name: "Экспорт" }));

    expect(openMock).toHaveBeenCalled();
    expect(invokeMock).not.toHaveBeenCalledWith(
      "export_meeting",
      expect.anything(),
    );
  });

  it.each(["imported", "processing", "failed"] as const)(
    "disables export for a %s meeting",
    async (status) => {
      const item = meetingItem({ status });
      mockInvoke({
        runtime_status: () => runtime,
        list_meetings: () => [item],
        get_meeting: () => detailFor(item),
        meeting_audio_source: () => null,
      });

      renderScreen();
      const button = await screen.findByRole("button", { name: "Экспорт" });
      expect(button).toBeDisabled();
      expect(button).toHaveAttribute(
        "title",
        "Экспорт доступен только для готовой встречи без активной обработки.",
      );
    },
  );

  it("shows a localized export error", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item),
      meeting_audio_source: () => null,
      export_meeting: () => {
        throw { code: "export_directory_invalid" };
      },
    });
    openMock.mockResolvedValue("/tmp/synthetic-export");

    renderScreen();
    await user.click(await screen.findByRole("button", { name: "Экспорт" }));

    expect(
      await screen.findByText("Выберите существующую корректную папку."),
    ).toBeInTheDocument();
  });

  it("disables export while a request is in flight and ignores a second click", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    let resolveExport: ((value: unknown) => void) | null = null;
    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item),
      meeting_audio_source: () => null,
      export_meeting: () =>
        new Promise((resolve) => {
          resolveExport = resolve;
        }),
    });
    openMock.mockResolvedValue("/tmp/synthetic-export");

    renderScreen();
    await user.click(await screen.findByRole("button", { name: "Экспорт" }));

    const busy = await screen.findByRole("button", { name: "Экспорт…" });
    expect(busy).toBeDisabled();
    await user.click(busy);
    expect(openMock).toHaveBeenCalledTimes(1);
    expect(
      invokeMock.mock.calls.filter(([command]) => command === "export_meeting"),
    ).toHaveLength(1);

    await act(async () => {
      resolveExport?.({
        jsonFile: "mtg_1.transcript.json",
        markdownFile: "mtg_1.transcript.md",
      });
    });
    expect(
      await screen.findByText(
        "Экспортировано: mtg_1.transcript.json и mtg_1.transcript.md",
      ),
    ).toBeInTheDocument();
  });

  it("keeps the export toast when another meeting is selected", async () => {
    const user = userEvent.setup();
    const first = meetingItem();
    const second = meetingItem({
      id: "mtg_2",
      title: "Synthetic second",
    });
    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [first, second],
      get_meeting: (args?: Record<string, unknown>) =>
        detailFor(args?.meetingId === "mtg_2" ? second : first),
      meeting_audio_source: () => null,
      export_meeting: () => ({
        jsonFile: "mtg_1.transcript.json",
        markdownFile: "mtg_1.transcript.md",
      }),
    });
    openMock.mockResolvedValue("/tmp/synthetic-export");

    renderScreen();
    await user.click(await screen.findByRole("button", { name: "Экспорт" }));
    expect(
      await screen.findByText(
        "Экспортировано: mtg_1.transcript.json и mtg_1.transcript.md",
      ),
    ).toBeInTheDocument();

    await user.click(
      screen.getByRole("button", { name: /Synthetic second/ }),
    );
    expect(
      screen.getByText(
        "Экспортировано: mtg_1.transcript.json и mtg_1.transcript.md",
      ),
    ).toBeInTheDocument();
  });

});

describe("reprocess, delete and collapse", () => {
  it("collapses and expands the detail card when the selected recording is clicked again", async () => {
    const user = userEvent.setup();
    const item = meetingItem();

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item),
      meeting_audio_source: () => null,
    });

    renderScreen();
    const card = await screen.findByRole("button", { name: /Synthetic sync/ });
    await waitFor(() => expect(card).toHaveAttribute("aria-expanded", "true"));

    await user.click(card);
    expect(card).toHaveAttribute("aria-expanded", "false");
    expect(useMeetingsStore.getState().detailCollapsed).toBe(true);
    expect(
      screen.getByText(
        "Карточка свёрнута. Нажмите на запись слева ещё раз, чтобы развернуть её.",
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByText("Статус").closest("[aria-hidden]"),
    ).toHaveAttribute("aria-hidden", "true");

    await user.click(card);
    expect(card).toHaveAttribute("aria-expanded", "true");
    expect(useMeetingsStore.getState().detailCollapsed).toBe(false);
    expect(
      screen.queryByText(
        "Карточка свёрнута. Нажмите на запись слева ещё раз, чтобы развернуть её.",
      ),
    ).not.toBeInTheDocument();
  });

  it("still allows deletion without speakers when speaker info fails", async () => {
    const user = userEvent.setup();
    const ready = meetingItem();

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [ready],
      get_meeting: () => detailFor(ready),
      meeting_audio_source: () => null,
      get_meeting_deletion_info: () => {
        throw { code: "database_error" };
      },
      delete_meeting: () => ({
        profilesDeleted: 0,
        peopleDeleted: 0,
        profilesKeptShared: 0,
        profilesKeptByChoice: 0,
        audioRemoved: true,
      }),
    });

    renderScreen();
    await user.click(await screen.findByRole("button", { name: "Удалить" }));

    const dialog = await screen.findByRole("dialog");
    expect(
      await within(dialog).findByText(
        "Не удалось проверить спикеров. Встреча будет удалена, а люди и голосовые профили останутся.",
      ),
    ).toBeInTheDocument();

    await user.click(
      within(dialog).getByRole("button", { name: "Удалить встречу" }),
    );
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("delete_meeting", {
        meetingId: "mtg_1",
        deleteSpeakers: false,
      }),
    );
  });

  it("reprocesses a ready meeting after confirmation", async () => {
    const user = userEvent.setup();
    const ready = meetingItem();
    const processing = meetingItem({
      status: "processing",
      job: job({ status: "pending", progress: 0, attempts: 0 }),
    });
    let current: MeetingListItem = ready;

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [current],
      get_meeting: () => detailFor(current),
      meeting_audio_source: () => null,
      reprocess_meeting: () => {
        current = processing;
        return { jobId: 7, detail: detailFor(processing) };
      },
    });

    renderScreen();
    await user.click(
      await screen.findByRole("button", { name: "Переобработать" }),
    );

    const dialog = await screen.findByRole("dialog");
    await user.click(
      within(dialog).getByRole("button", { name: "Переобработать" }),
    );

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("reprocess_meeting", {
        meetingId: "mtg_1",
      }),
    );
    expect(
      await screen.findByRole("button", { name: "Отменить обработку" }),
    ).toBeInTheDocument();
  });

  it("shows the full deletion result as a success toast", async () => {
    const user = userEvent.setup();
    const ready = meetingItem();

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [ready],
      get_meeting: () => detailFor(ready),
      meeting_audio_source: () => null,
      get_meeting_deletion_info: () => ({
        profilesDeletable: 1,
        profilesKeptShared: 1,
        peopleDeletable: [{ personId: "spk_0001", name: "Person A" }],
        peopleShared: [{ personId: "spk_0002", name: "Person B" }],
      }),
      delete_meeting: () => ({
        profilesDeleted: 1,
        peopleDeleted: 1,
        profilesKeptShared: 1,
        profilesKeptByChoice: 0,
        audioRemoved: true,
      }),
    });

    renderScreen();
    await user.click(await screen.findByRole("button", { name: "Удалить" }));
    const dialog = await screen.findByRole("dialog");
    await user.click(
      within(dialog).getByRole("button", { name: "Удалить встречу" }),
    );

    const expected = [
      "Встреча «Synthetic sync» удалена.",
      "Удалено спикеров: 1",
      "Удалено голосовых профилей: 1",
      "Сохранено голосовых профилей (используются в других встречах): 1",
      "Сохранено голосовых профилей (по вашему выбору): 0",
    ].join("\n");
    await waitFor(() => {
      const toast = screen
        .getByTestId("toaster")
        .querySelector('[role="status"]');
      expect(toast?.textContent).toContain(expected);
    });
    const message = screen
      .getByTestId("toaster")
      .querySelector('[role="status"] p');
    expect(message).toHaveClass("whitespace-pre-line");
  });

  it("offers to delete speakers seen only here", async () => {
    const user = userEvent.setup();
    const ready = meetingItem();

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [ready],
      get_meeting: () => detailFor(ready),
      meeting_audio_source: () => null,
      get_meeting_deletion_info: () => ({
        profilesDeletable: 1,
        profilesKeptShared: 1,
        peopleDeletable: [{ personId: "spk_0001", name: "Person A" }],
        peopleShared: [{ personId: "spk_0002", name: "Person B" }],
      }),
      delete_meeting: () => ({
        profilesDeleted: 1,
        peopleDeleted: 1,
        profilesKeptShared: 1,
        profilesKeptByChoice: 0,
        audioRemoved: true,
      }),
    });

    renderScreen();
    await user.click(await screen.findByRole("button", { name: "Удалить" }));

    const dialog = await screen.findByRole("dialog");
    const checkbox = await within(dialog).findByRole("checkbox");
    expect(checkbox).not.toBeChecked();
    expect(within(dialog).getByText(/Person A/)).toBeInTheDocument();
    expect(within(dialog).getByText(/Person B/)).toBeInTheDocument();

    await user.click(checkbox);
    expect(checkbox).toBeChecked();
    await user.click(
      within(dialog).getByRole("button", { name: "Удалить встречу" }),
    );
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("delete_meeting", {
        meetingId: "mtg_1",
        deleteSpeakers: true,
      }),
    );
  });

  it("does not offer speakers when every speaker appears elsewhere", async () => {
    const user = userEvent.setup();
    const ready = meetingItem();

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [ready],
      get_meeting: () => detailFor(ready),
      meeting_audio_source: () => null,
      get_meeting_deletion_info: () => ({
        profilesDeletable: 0,
        profilesKeptShared: 2,
        peopleDeletable: [],
        peopleShared: [
          { personId: "spk_0001", name: "Person A" },
          { personId: "spk_0002", name: "Person B" },
        ],
      }),
      delete_meeting: () => ({
        profilesDeleted: 0,
        profilesKeptShared: 2,
        profilesKeptByChoice: 0,
        audioRemoved: true,
      }),
    });

    renderScreen();
    await user.click(await screen.findByRole("button", { name: "Удалить" }));

    const dialog = await screen.findByRole("dialog");
    await waitFor(() =>
      expect(within(dialog).queryByRole("checkbox")).not.toBeInTheDocument(),
    );
    expect(
      within(dialog).getByText(
        "Все спикеры этой встречи участвуют и в других встречах. Их карточки и голосовые профили останутся.",
      ),
    ).toBeInTheDocument();

    await user.click(
      within(dialog).getByRole("button", { name: "Удалить встречу" }),
    );
    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("delete_meeting", {
        meetingId: "mtg_1",
        deleteSpeakers: false,
      }),
    );
  });
});
