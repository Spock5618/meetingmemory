import {
  act,
  fireEvent,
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

import i18n from "@/i18n";
import { usePeopleStore } from "@/features/people/usePeopleStore";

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

    expect(await screen.findByText("Synthetic line.")).toBeInTheDocument();
    expect(screen.getAllByText("spk_0001").length).toBeGreaterThan(0);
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
        "ASR не настроен. Откройте настройки и укажите endpoint.",
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Открыть настройки" }),
    ).toBeInTheDocument();
  });

  it("shows a speaker review and confirms a candidate", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    const speaker = speakerView({
      candidates: [
        { personId: "spk_0001", name: "Person A", score: 0.91 },
      ],
    });
    const detail = detailFor(item, { speakers: [speaker] });
    const confirmed = speakerView({
      personId: "spk_0001",
      profileId: "vp_0001",
      name: "Person A",
      status: "confirmed",
      confidence: 0.91,
    });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detail,
      meeting_audio_source: () => "/tmp/audio.wav",
      assign_speaker: (args?: Record<string, unknown>) => {
        expect(args).toEqual({
          meetingId: "mtg_1",
          localLabel: "SPK_00",
          personId: "spk_0001",
        });
        return detailFor(item, { speakers: [confirmed] });
      },
    });

    render(<MeetingsScreen />);

    await user.click(
      await screen.findByRole("button", { name: /Это Person A/ }),
    );

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("assign_speaker", {
        meetingId: "mtg_1",
        localLabel: "SPK_00",
        personId: "spk_0001",
      }),
    );
    expect(await screen.findByText("Подтверждено: Person A")).toBeInTheDocument();
  });

  it("groups short fragments into one other-voices row", async () => {
    const item = meetingItem();
    const known = speakerView({ localLabel: "SPK_00", speechMs: 60_000 });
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
    const detail = detailFor(item, { speakers: [known, unknown] });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detail,
      meeting_audio_source: () => "/tmp/audio.wav",
    });

    render(<MeetingsScreen />);

    const title = await screen.findByText("Другие голоса (3 реплики)");
    const row = title.closest("li");
    expect(row).not.toBeNull();
    if (!row) {
      return;
    }
    expect(within(row).getByText("Речь: 12 с")).toBeInTheDocument();
    expect(
      within(row).getByRole("button", { name: /Прослушать/ }),
    ).toBeInTheDocument();
    expect(within(row).queryByText("Найти человека")).toBeNull();
    expect(within(row).queryByText("Создать")).toBeNull();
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

  it("confirms an automatic match", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    const auto = speakerView({
      personId: "spk_0001",
      profileId: "vp_0001",
      name: "Person A",
      status: "auto",
      confidence: 0.91,
    });
    const confirmed = { ...auto, status: "confirmed" as const };

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [auto] }),
      meeting_audio_source: () => "/tmp/audio.wav",
      assign_speaker: () => detailFor(item, { speakers: [confirmed] }),
    });

    render(<MeetingsScreen />);

    await user.click(
      await screen.findByRole("button", { name: "Подтвердить" }),
    );

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("assign_speaker", {
        meetingId: "mtg_1",
        localLabel: "SPK_00",
        personId: "spk_0001",
      }),
    );
    expect(await screen.findByText("Подтверждено: Person A")).toBeInTheDocument();
  });

  it("creates a person with a name and explains profile eligibility", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    const speaker = speakerView({
      profileEligibility: "speech_too_short",
    });
    const created = speakerView({
      name: "Person B",
      status: "new",
      personId: "spk_0002",
    });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [speaker] }),
      meeting_audio_source: () => "/tmp/audio.wav",
      create_speaker_person: (args?: Record<string, unknown>) => {
        expect(args).toEqual({
          meetingId: "mtg_1",
          localLabel: "SPK_00",
          name: "Person B",
        });
        return detailFor(item, { speakers: [created] });
      },
    });

    render(<MeetingsScreen />);

    await user.click(
      await screen.findByRole("button", { name: "Новый человек" }),
    );
    expect(
      await screen.findByText("Речь короче 30 с — профиль не создастся."),
    ).toBeInTheDocument();
    await user.type(screen.getByLabelText("Имя"), "Person B");
    await user.click(screen.getByRole("button", { name: "Создать" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("create_speaker_person", {
        meetingId: "mtg_1",
        localLabel: "SPK_00",
        name: "Person B",
      }),
    );
    expect(
      await screen.findByText("Создан новый человек: Person B"),
    ).toBeInTheDocument();
  });

  it("creates a person without a name", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    const speaker = speakerView({ profileEligibility: "quality_too_low" });
    const created = speakerView({
      status: "new",
      personId: "spk_0002",
    });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [speaker] }),
      meeting_audio_source: () => "/tmp/audio.wav",
      create_speaker_person: () => detailFor(item, { speakers: [created] }),
    });

    render(<MeetingsScreen />);

    await user.click(
      await screen.findByRole("button", { name: "Новый человек" }),
    );
    expect(
      await screen.findByText(
        "Качество ниже порога — профиль не создастся.",
      ),
    ).toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "Создать без имени" }),
    );

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("create_speaker_person", {
        meetingId: "mtg_1",
        localLabel: "SPK_00",
        name: null,
      }),
    );
    expect(
      await screen.findByText("Новый человек без имени"),
    ).toBeInTheDocument();
  });

  it("renames a linked person without changing the status", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    const confirmed = speakerView({
      personId: "spk_0001",
      profileId: "vp_0001",
      name: "Person A",
      status: "confirmed",
    });
    const renamed = { ...confirmed, name: "Person B" };

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [confirmed] }),
      meeting_audio_source: () => "/tmp/audio.wav",
      rename_speaker_person: (args?: Record<string, unknown>) => {
        expect(args).toEqual({
          meetingId: "mtg_1",
          localLabel: "SPK_00",
          name: "Person B",
        });
        return detailFor(item, { speakers: [renamed] });
      },
    });

    render(<MeetingsScreen />);

    const input = await screen.findByLabelText("Имя");
    await user.clear(input);
    await user.type(input, "Person B");
    await user.click(screen.getByRole("button", { name: "Сохранить имя" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("rename_speaker_person", {
        meetingId: "mtg_1",
        localLabel: "SPK_00",
        name: "Person B",
      }),
    );
    expect(await screen.findByText("Подтверждено: Person B")).toBeInTheDocument();
    expect(screen.getByText("Подтверждён")).toBeInTheDocument();
  });

  it("marks a review cluster as unknown", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    const speaker = speakerView();
    const unknown = speakerView({ status: "unknown", confidence: null });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [speaker] }),
      meeting_audio_source: () => "/tmp/audio.wav",
      mark_speaker_unknown: () => detailFor(item, { speakers: [unknown] }),
    });

    render(<MeetingsScreen />);

    await user.click(
      await screen.findByRole("button", { name: "Не знаю" }),
    );

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("mark_speaker_unknown", {
        meetingId: "mtg_1",
        localLabel: "SPK_00",
      }),
    );
    expect(await screen.findByText("Неизвестный спикер")).toBeInTheDocument();
  });

  it("skips a review cluster without calling the API", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    const speaker = speakerView();

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [speaker] }),
      meeting_audio_source: () => "/tmp/audio.wav",
    });

    render(<MeetingsScreen />);

    await user.click(
      await screen.findByRole("button", { name: "Пропустить" }),
    );

    expect(await screen.findByText("Пропущено")).toBeInTheDocument();
    expect(invokeMock).not.toHaveBeenCalledWith(
      "mark_speaker_unknown",
      expect.anything(),
    );
    expect(invokeMock).not.toHaveBeenCalledWith(
      "create_speaker_person",
      expect.anything(),
    );
  });

  it("searches people and assigns the selected match", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    const speaker = speakerView();
    const confirmed = speakerView({
      personId: "spk_0001",
      profileId: "vp_0001",
      name: "Person A",
      status: "confirmed",
    });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [speaker] }),
      meeting_audio_source: () => "/tmp/audio.wav",
      search_people: (args?: Record<string, unknown>) => {
        expect(args).toEqual({
          meetingId: "mtg_1",
          localLabel: "SPK_00",
          query: "Pe",
        });
        return [
          {
            personId: "spk_0001",
            name: "Person A",
            color: null,
            score: 0.9,
          },
        ];
      },
      assign_speaker: () => detailFor(item, { speakers: [confirmed] }),
    });

    render(<MeetingsScreen />);

    await user.click(
      await screen.findByRole("button", { name: "Найти человека" }),
    );
    await user.type(
      screen.getByPlaceholderText("Имя или часть имени"),
      "Pe",
    );

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("search_people", {
        meetingId: "mtg_1",
        localLabel: "SPK_00",
        query: "Pe",
      }),
    );
    await user.click(await screen.findByRole("button", { name: /Person A/ }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("assign_speaker", {
        meetingId: "mtg_1",
        localLabel: "SPK_00",
        personId: "spk_0001",
      }),
    );
  });

  it("disables speaker actions while processing is active", async () => {
    const item = meetingItem({
      status: "processing",
      job: job({ status: "running" }),
    });
    const speaker = speakerView({
      personId: "spk_0001",
      profileId: "vp_0001",
      name: "Person A",
      status: "auto",
    });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [speaker] }),
      meeting_audio_source: () => null,
    });

    render(<MeetingsScreen />);

    expect(
      await screen.findByRole("button", { name: "Подтвердить" }),
    ).toBeDisabled();
    expect(
      screen.getByText("Дождитесь завершения обработки"),
    ).toBeInTheDocument();
  });

  it("keeps speaker actions available after a failed job with a retry", async () => {
    const item = meetingItem({
      status: "failed",
      job: job({
        status: "failed",
        nextRetryAt: "2026-12-05T10:05:00Z",
      }),
    });
    const speaker = speakerView({
      personId: "spk_0001",
      profileId: "vp_0001",
      name: "Person A",
      status: "auto",
    });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [speaker] }),
      meeting_audio_source: () => null,
    });

    render(<MeetingsScreen />);

    expect(
      await screen.findByRole("button", { name: "Подтвердить" }),
    ).toBeEnabled();
    expect(
      screen.queryByText("Дождитесь завершения обработки"),
    ).not.toBeInTheDocument();
  });

  it("plays an excerpt and pauses at its end", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    const speaker = speakerView({
      excerpt: { startMs: 5_000, endMs: 12_000 },
    });
    const play = vi.fn().mockResolvedValue(undefined);
    const pause = vi.fn();

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [speaker] }),
      meeting_audio_source: () => "/tmp/audio.wav",
    });
    Object.defineProperty(window.HTMLMediaElement.prototype, "play", {
      configurable: true,
      value: play,
    });
    Object.defineProperty(window.HTMLMediaElement.prototype, "pause", {
      configurable: true,
      value: pause,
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
      screen.getByRole("button", {
        name: "Прослушать вырезку 00:05–00:12",
      }),
    );
    expect(audio.currentTime).toBe(5);
    expect(play).toHaveBeenCalled();

    currentTime = 12.1;
    fireEvent.timeUpdate(audio);
    expect(pause).toHaveBeenCalled();
  });

  it("disables the excerpt when retention removed the audio", async () => {
    const item = meetingItem({ audioAvailable: false });
    const speaker = speakerView();

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () =>
        detailFor(item, {
          meeting: {
            ...detailFor(item).meeting,
            audioAvailable: false,
          },
          speakers: [speaker],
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
        }),
      meeting_audio_source: () => null,
    });

    render(<MeetingsScreen />);

    expect(
      await screen.findByText("Аудио удалено — вырезка недоступна"),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /Прослушать вырезку/ }),
    ).not.toBeInTheDocument();
    expect(screen.getByText("Synthetic transcript text")).toBeInTheDocument();
  });

  it("shows a localized error for a new speaker code", async () => {
    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => {
        throw { code: "speaker_not_found" };
      },
    });

    render(<MeetingsScreen />);

    expect(await screen.findByText("Спикер не найден.")).toBeInTheDocument();
  });

  it("ignores a stale speaker search response", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    const speaker = speakerView();
    const wait = (ms: number) =>
      new Promise((resolve) => window.setTimeout(resolve, ms));

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [speaker] }),
      meeting_audio_source: () => "/tmp/audio.wav",
      search_people: async (args?: Record<string, unknown>) => {
        if (args?.query === "Al") {
          await wait(500);
          return [
            {
              personId: "spk_0001",
              name: "Person A",
              color: null,
              score: 0.9,
            },
          ];
        }
        return [
          {
            personId: "spk_0002",
            name: "Person B",
            color: null,
            score: 0.8,
          },
        ];
      },
    });

    render(<MeetingsScreen />);

    await user.click(
      await screen.findByRole("button", { name: "Найти человека" }),
    );
    const input = screen.getByPlaceholderText("Имя или часть имени");
    await user.type(input, "Al");
    await wait(300);
    await user.type(input, "p");

    expect(
      await screen.findByRole("button", { name: /Person B/ }),
    ).toBeInTheDocument();
    await wait(500);
    expect(
      screen.queryByRole("button", { name: /Person A/ }),
    ).not.toBeInTheDocument();
  });

  it("resets the excerpt when a transcript row is clicked", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    const speaker = speakerView({
      excerpt: { startMs: 5_000, endMs: 12_000 },
    });
    const detail = detailFor(item, {
      speakers: [speaker],
      segments: [
        {
          startMs: 3_000,
          endMs: 4_000,
          localLabel: "SPK_00",
          speakerId: null,
          speakerName: null,
          text: "Synthetic transcript text",
        },
      ],
    });
    const play = vi.fn().mockResolvedValue(undefined);
    const pause = vi.fn();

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
    Object.defineProperty(window.HTMLMediaElement.prototype, "pause", {
      configurable: true,
      value: pause,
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
      screen.getByRole("button", {
        name: "Прослушать вырезку 00:05–00:12",
      }),
    );
    await user.click(
      screen.getByRole("button", { name: "Воспроизвести с 00:03" }),
    );

    currentTime = 12.1;
    fireEvent.timeUpdate(audio);
    expect(pause).not.toHaveBeenCalled();
  });

  it("records an additional voice profile from a linked cluster", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    const speaker = speakerView({
      personId: "spk_0001",
      profileId: "vp_0001",
      name: "Person A",
      status: "confirmed",
      profileAdd: "available",
    });
    const recorded = {
      ...speaker,
      profileAdd: "recorded" as const,
    };

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [speaker] }),
      meeting_audio_source: () => "/tmp/audio.wav",
      add_speaker_profile: (args?: Record<string, unknown>) => {
        expect(args).toEqual({
          meetingId: "mtg_1",
          localLabel: "SPK_00",
        });
        return {
          detail: detailFor(item, { speakers: [recorded] }),
          profileId: "vp_0002",
          active: true,
          archivedProfileId: null,
        };
      },
    });

    render(<MeetingsScreen />);

    await user.click(
      await screen.findByRole("button", { name: "Запомнить этот голос" }),
    );

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("add_speaker_profile", {
        meetingId: "mtg_1",
        localLabel: "SPK_00",
      }),
    );
    expect(
      await screen.findByText("Голос сохранён в профиль."),
    ).toBeInTheDocument();
    expect(await screen.findByText("Голосовой профиль создан.")).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Запомнить этот голос" }),
    ).not.toBeInTheDocument();
  });

  it("explains why a profile cannot be added", async () => {
    const item = meetingItem();
    const speaker = speakerView({
      personId: "spk_0001",
      name: "Person A",
      status: "confirmed",
      profileAdd: "similarity_high",
    });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [speaker] }),
      meeting_audio_source: () => "/tmp/audio.wav",
    });

    render(<MeetingsScreen />);

    expect(
      await screen.findByText(
        "Голос уже уверенно узнаётся, профиль не нужен.",
      ),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Запомнить этот голос" }),
    ).not.toBeInTheDocument();
  });
});

describe("cluster edits", () => {
  it("merges selected clusters, clears the selection, and refreshes people", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    const first = speakerView({ id: "ms_0001", localLabel: "SPK_00" });
    const second = speakerView({
      id: "ms_0002",
      localLabel: "SPK_01",
      turns: [{ startMs: 30_000, endMs: 60_000 }],
    });
    const merged = speakerView({
      id: "ms_0003",
      localLabel: "SPK_02",
      turns: [
        { startMs: 0, endMs: 30_000 },
        { startMs: 30_000, endMs: 60_000 },
      ],
    });
    const detail = detailFor(item, { speakers: [first, second] });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detail,
      meeting_audio_source: () => null,
      merge_speakers: (args?: Record<string, unknown>) => {
        expect(args).toEqual({
          meetingId: "mtg_1",
          localLabels: ["SPK_00", "SPK_01"],
        });
        return {
          detail: detailFor(item, { speakers: [merged] }),
          localLabels: ["SPK_02"],
        };
      },
    });
    const refresh = vi
      .spyOn(usePeopleStore.getState(), "refreshIfLoaded")
      .mockResolvedValue(undefined);

    render(<MeetingsScreen />);
    const boxes = await screen.findAllByRole("checkbox", { name: /Выбрать/ });
    await user.click(boxes[0]!);
    await user.click(boxes[1]!);
    await user.click(
      screen.getByRole("button", { name: "Объединить выбранные" }),
    );

    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("Объединить спикеров")).toBeInTheDocument();
    await user.click(within(dialog).getByRole("button", { name: "Объединить" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("merge_speakers", {
        meetingId: "mtg_1",
        localLabels: ["SPK_00", "SPK_01"],
      }),
    );
    expect(await screen.findByText("Кластеры объединены.")).toBeInTheDocument();
    expect(refresh).toHaveBeenCalled();
    expect(screen.getByText("Выбрано: 0")).toBeInTheDocument();
  });

  it("splits a cluster at a turn boundary", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    const speaker = speakerView();
    const first = speakerView({
      id: "ms_0002",
      localLabel: "SPK_01",
      turns: [{ startMs: 0, endMs: 30_000 }],
    });
    const second = speakerView({
      id: "ms_0003",
      localLabel: "SPK_02",
      turns: [{ startMs: 40_000, endMs: 70_000 }],
    });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [speaker] }),
      meeting_audio_source: () => "/tmp/audio.wav",
      split_speaker: (args?: Record<string, unknown>) => {
        expect(args).toEqual({
          meetingId: "mtg_1",
          localLabel: "SPK_00",
          ranges: [
            { startMs: 0, endMs: 30_000 },
            { startMs: 40_000, endMs: 70_000 },
          ],
        });
        return {
          detail: detailFor(item, { speakers: [first, second] }),
          localLabels: ["SPK_01", "SPK_02"],
        };
      },
    });

    render(<MeetingsScreen />);
    await user.click(await screen.findByRole("button", { name: "Разделить" }));
    const dialog = await screen.findByRole("dialog");
    await user.click(
      within(dialog).getByRole("checkbox", {
        name: "Начать новый кластер после 00:30",
      }),
    );
    await user.click(within(dialog).getByRole("button", { name: "Разделить" }));

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("split_speaker", {
        meetingId: "mtg_1",
        localLabel: "SPK_00",
        ranges: [
          { startMs: 0, endMs: 30_000 },
          { startMs: 40_000, endMs: 70_000 },
        ],
      }),
    );
    expect(await screen.findByText("Кластер разделён.")).toBeInTheDocument();
  });

  it("disables split when audio was deleted", async () => {
    const item = meetingItem({ audioAvailable: false });
    const speaker = speakerView();

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [speaker] }),
      meeting_audio_source: () => null,
    });

    render(<MeetingsScreen />);
    expect(
      await screen.findByRole("button", { name: "Разделить" }),
    ).toBeDisabled();
    expect(
      screen.getByText("Аудио удалено — разделение недоступно."),
    ).toBeInTheDocument();
  });

  it("disables split when no diarization model is configured", async () => {
    const item = meetingItem();
    const speaker = speakerView();

    mockInvoke({
      runtime_status: () => ({ ...runtime, diarizerConfigured: false }),
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [speaker] }),
      meeting_audio_source: () => "/tmp/audio.wav",
    });

    render(<MeetingsScreen />);
    expect(
      await screen.findByRole("button", { name: "Разделить" }),
    ).toBeDisabled();
    expect(
      screen.getByText("Нужна модель диаризации."),
    ).toBeInTheDocument();
  });

  it("unmatches a cluster and keeps the transcript", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    const speaker = speakerView({
      personId: "spk_0001",
      profileId: "vp_0001",
      name: "Person A",
      status: "auto",
      confidence: 0.9,
    });
    const rejected = {
      ...speaker,
      personId: null,
      profileId: null,
      name: null,
      status: "rejected" as const,
      confidence: null,
    };

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [speaker] }),
      meeting_audio_source: () => null,
      unmatch_speaker: (args?: Record<string, unknown>) => {
        expect(args).toEqual({ meetingId: "mtg_1", localLabel: "SPK_00" });
        return detailFor(item, { speakers: [rejected] });
      },
    });
    const refresh = vi
      .spyOn(usePeopleStore.getState(), "refreshIfLoaded")
      .mockResolvedValue(undefined);

    render(<MeetingsScreen />);
    await user.click(
      await screen.findByRole("button", { name: "Отменить матч" }),
    );
    const dialog = await screen.findByRole("dialog");
    await user.click(
      within(dialog).getByRole("button", { name: "Отменить матч" }),
    );

    await waitFor(() =>
      expect(invokeMock).toHaveBeenCalledWith("unmatch_speaker", {
        meetingId: "mtg_1",
        localLabel: "SPK_00",
      }),
    );
    expect(await screen.findByText("Матч отменён.")).toBeInTheDocument();
    expect(screen.getByText("Матч отклонён")).toBeInTheDocument();
    expect(refresh).toHaveBeenCalled();
  });

  it("shows a localized meeting_busy error after a failed merge", async () => {
    const user = userEvent.setup();
    const item = meetingItem();
    const first = speakerView({ id: "ms_0001", localLabel: "SPK_00" });
    const second = speakerView({
      id: "ms_0002",
      localLabel: "SPK_01",
      turns: [{ startMs: 30_000, endMs: 60_000 }],
    });

    mockInvoke({
      runtime_status: () => runtime,
      list_meetings: () => [item],
      get_meeting: () => detailFor(item, { speakers: [first, second] }),
      meeting_audio_source: () => null,
      merge_speakers: () => {
        throw { code: "meeting_busy" };
      },
    });

    render(<MeetingsScreen />);
    const boxes = await screen.findAllByRole("checkbox", { name: /Выбрать/ });
    await user.click(boxes[0]!);
    await user.click(boxes[1]!);
    await user.click(
      screen.getByRole("button", { name: "Объединить выбранные" }),
    );
    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: "Объединить" }));

    expect(
      await screen.findByText(
        "Встреча обрабатывается. Дождитесь завершения.",
      ),
    ).toBeInTheDocument();
  });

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

    render(<MeetingsScreen />);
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

    render(<MeetingsScreen />);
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

      render(<MeetingsScreen />);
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

    render(<MeetingsScreen />);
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

    render(<MeetingsScreen />);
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

  it("clears the export message when another meeting is selected", async () => {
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

    render(<MeetingsScreen />);
    await user.click(await screen.findByRole("button", { name: "Экспорт" }));
    expect(
      await screen.findByText(
        "Экспортировано: mtg_1.transcript.json и mtg_1.transcript.md",
      ),
    ).toBeInTheDocument();

    await user.click(
      screen.getByRole("button", { name: /Synthetic second/ }),
    );
    await waitFor(() =>
      expect(
        screen.queryByText(
          "Экспортировано: mtg_1.transcript.json и mtg_1.transcript.md",
        ),
      ).not.toBeInTheDocument(),
    );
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

    render(<MeetingsScreen />);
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

    render(<MeetingsScreen />);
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

    render(<MeetingsScreen />);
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

    render(<MeetingsScreen />);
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

    render(<MeetingsScreen />);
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
