import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi, type Mock } from "vitest";

import i18n from "@/i18n";

import { SpeakerReview } from "./SpeakerReview";
import type { SpeakerView } from "./types";

const invokeMock = invoke as unknown as Mock;

function speaker(overrides: Partial<SpeakerView> = {}): SpeakerView {
  return {
    id: "ms_0001",
    localLabel: "SPK_00",
    personId: null,
    profileId: null,
    name: null,
    nameHidden: false,
    status: "needs_review",
    confidence: null,
    margin: null,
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

function setup(overrides: Partial<Parameters<typeof SpeakerReview>[0]> = {}) {
  const props = {
    meetingId: "mtg_1",
    speakers: [speaker()],
    audioAvailable: true,
    diarizerConfigured: true,
    busyLabel: null,
    blocked: false,
    onAssign: vi.fn(),
    onCreate: vi.fn(),
    onRename: vi.fn(),
    onUnknown: vi.fn(),
    onAddProfile: vi.fn(),
    onPlayExcerpt: vi.fn(),
    onMerge: vi.fn().mockResolvedValue(true),
    onSplit: vi.fn().mockResolvedValue(true),
    onUnmatch: vi.fn().mockResolvedValue(true),
    ...overrides,
  };
  render(<SpeakerReview {...props} />);
  return props;
}

beforeEach(async () => {
  await i18n.changeLanguage("ru");
  invokeMock.mockReset();
  invokeMock.mockRejectedValue({ code: "internal_error" });
});

describe("SpeakerReview", () => {
  it("assigns a suggested candidate", async () => {
    const user = userEvent.setup();
    const props = setup({
      speakers: [
        speaker({
          candidates: [
            { personId: "spk_0001", name: "Person A", score: 0.91 },
          ],
        }),
      ],
    });

    await user.click(screen.getByRole("button", { name: /Это Person A/ }));

    expect(props.onAssign).toHaveBeenCalledWith("SPK_00", "spk_0001");
  });

  it("confirms an automatic match", async () => {
    const user = userEvent.setup();
    const props = setup({
      speakers: [
        speaker({
          personId: "spk_0001",
          profileId: "vp_0001",
          name: "Person A",
          status: "auto",
          confidence: 0.91,
        }),
      ],
    });

    await user.click(screen.getByRole("button", { name: "Подтвердить" }));

    expect(props.onAssign).toHaveBeenCalledWith("SPK_00", "spk_0001");
  });

  it("creates a person with a name and explains profile eligibility", async () => {
    const user = userEvent.setup();
    const props = setup({
      speakers: [speaker({ profileEligibility: "speech_too_short" })],
    });

    await user.click(screen.getByRole("button", { name: "Новый человек" }));
    expect(
      screen.getByText("Речь короче 30 с — профиль не создастся."),
    ).toBeInTheDocument();
    await user.type(screen.getByLabelText("Имя"), "Person B");
    await user.click(screen.getByRole("button", { name: "Создать" }));

    expect(props.onCreate).toHaveBeenCalledWith("SPK_00", "Person B");
  });

  it("creates a person without a name", async () => {
    const user = userEvent.setup();
    const props = setup();

    await user.click(screen.getByRole("button", { name: "Новый человек" }));
    await user.click(
      screen.getByRole("button", { name: "Создать без имени" }),
    );

    expect(props.onCreate).toHaveBeenCalledWith("SPK_00", null);
  });

  it("renames a linked person", async () => {
    const user = userEvent.setup();
    const props = setup({
      speakers: [
        speaker({
          personId: "spk_0001",
          profileId: "vp_0001",
          name: "Person A",
          status: "confirmed",
        }),
      ],
    });

    const input = screen.getByLabelText("Имя");
    await user.clear(input);
    await user.type(input, "Person B");
    await user.click(screen.getByRole("button", { name: "Сохранить имя" }));

    expect(props.onRename).toHaveBeenCalledWith("SPK_00", "Person B");
  });

  it("marks an unknown cluster and lets the user skip another one", async () => {
    const user = userEvent.setup();
    const props = setup();

    await user.click(screen.getByRole("button", { name: "Не знаю" }));
    expect(props.onUnknown).toHaveBeenCalledWith("SPK_00");

    await user.click(screen.getByRole("button", { name: "Пропустить" }));
    expect(screen.getByText("Пропущено")).toBeInTheDocument();
  });

  it("searches people and assigns the selected match", async () => {
    const user = userEvent.setup();
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "search_people") {
        return [
          {
            personId: "spk_0001",
            name: "Person A",
            color: null,
            score: 0.9,
          },
        ];
      }
      throw { code: "internal_error" };
    });
    const props = setup();

    await user.click(screen.getByRole("button", { name: "Найти человека" }));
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

    expect(props.onAssign).toHaveBeenCalledWith("SPK_00", "spk_0001");
  });

  it("merges selected clusters", async () => {
    const user = userEvent.setup();
    const props = setup({
      speakers: [
        speaker({ id: "ms_0001", localLabel: "SPK_00" }),
        speaker({
          id: "ms_0002",
          localLabel: "SPK_01",
          turns: [{ startMs: 30_000, endMs: 60_000 }],
        }),
      ],
    });

    const boxes = screen.getAllByRole("checkbox", { name: /Выбрать/ });
    await user.click(boxes[0]!);
    await user.click(boxes[1]!);
    await user.click(
      screen.getByRole("button", { name: "Объединить выбранные" }),
    );

    const dialog = await screen.findByRole("dialog");
    await user.click(within(dialog).getByRole("button", { name: "Объединить" }));

    expect(props.onMerge).toHaveBeenCalledWith(["SPK_00", "SPK_01"]);
    expect(await screen.findByText("Кластеры объединены.")).toBeInTheDocument();
  });

  it("splits a cluster at a turn boundary", async () => {
    const user = userEvent.setup();
    const props = setup();

    await user.click(screen.getByRole("button", { name: "Разделить" }));
    const dialog = await screen.findByRole("dialog");
    await user.click(
      within(dialog).getByRole("checkbox", {
        name: "Начать новый кластер после 00:30",
      }),
    );
    await user.click(within(dialog).getByRole("button", { name: "Разделить" }));

    expect(props.onSplit).toHaveBeenCalledWith("SPK_00", [
      { startMs: 0, endMs: 30_000 },
      { startMs: 40_000, endMs: 70_000 },
    ]);
    expect(await screen.findByText("Кластер разделён.")).toBeInTheDocument();
  });

  it("unmatches a linked cluster", async () => {
    const user = userEvent.setup();
    const props = setup({
      speakers: [
        speaker({
          personId: "spk_0001",
          profileId: "vp_0001",
          name: "Person A",
          status: "auto",
        }),
      ],
    });

    await user.click(screen.getByRole("button", { name: "Отменить матч" }));
    const dialog = await screen.findByRole("dialog");
    await user.click(
      within(dialog).getByRole("button", { name: "Отменить матч" }),
    );

    expect(props.onUnmatch).toHaveBeenCalledWith("SPK_00");
    expect(await screen.findByText("Матч отменён.")).toBeInTheDocument();
  });

  it("groups short fragments into one other-voices row", () => {
    setup({
      speakers: [
        speaker({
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
        }),
      ],
    });

    const title = screen.getByText("Другие голоса (3 реплики)");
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

  it("records an additional voice profile", async () => {
    const user = userEvent.setup();
    const props = setup({
      speakers: [
        speaker({
          personId: "spk_0001",
          profileId: "vp_0001",
          name: "Person A",
          status: "confirmed",
          profileAdd: "available",
        }),
      ],
    });

    await user.click(
      screen.getByRole("button", { name: "Запомнить этот голос" }),
    );

    expect(props.onAddProfile).toHaveBeenCalledWith("SPK_00");
  });

  it("explains why a profile cannot be added", () => {
    setup({
      speakers: [
        speaker({
          personId: "spk_0001",
          name: "Person A",
          status: "confirmed",
          profileAdd: "similarity_high",
        }),
      ],
    });

    expect(
      screen.getByText("Голос уже уверенно узнаётся, профиль не нужен."),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Запомнить этот голос" }),
    ).not.toBeInTheDocument();
  });

  it("disables actions while blocked", () => {
    setup({
      blocked: true,
      speakers: [
        speaker({
          personId: "spk_0001",
          profileId: "vp_0001",
          name: "Person A",
          status: "auto",
        }),
      ],
    });

    expect(
      screen.getByRole("button", { name: "Подтвердить" }),
    ).toBeDisabled();
    expect(
      screen.getByText("Дождитесь завершения обработки"),
    ).toBeInTheDocument();
  });

  it("passes an excerpt to the audio player", async () => {
    const user = userEvent.setup();
    const props = setup();

    await user.click(screen.getByRole("button", { name: /Прослушать вырезку/ }));

    expect(props.onPlayExcerpt).toHaveBeenCalledWith(5_000, 12_000);
  });
});
