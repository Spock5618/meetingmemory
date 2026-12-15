import {
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { Toaster } from "@/components/ui/toast";
import i18n from "@/i18n";
import * as meetingsApi from "@/features/meetings/api";
import { useMeetingsStore } from "@/features/meetings/useMeetingsStore";
import { useAppStore } from "@/stores/useAppStore";
import { useToastStore } from "@/stores/useToastStore";

import * as api from "./api";
import { PeopleScreen } from "./PeopleScreen";
import { usePeopleStore } from "./usePeopleStore";
import type {
  PersonDetail,
  PersonListItem,
  PersonView,
} from "./types";

vi.mock("./api", () => ({
  listPeople: vi.fn(),
  getPerson: vi.fn(),
  updatePerson: vi.fn(),
  mergePeople: vi.fn(),
  deletePerson: vi.fn(),
  listVoiceExamples: vi.fn(),
  ensureVoiceExamples: vi.fn(),
  voiceExampleSource: vi.fn(),
}));

vi.mock("@/features/meetings/api", async (importOriginal) => {
  const actual =
    await importOriginal<typeof import("@/features/meetings/api")>();
  return {
    ...actual,
    meetingAudioSource: vi.fn(),
    toAudioUrl: (path: string) => `asset://${path}`,
  };
});

const meetingAudioSourceMock = meetingsApi.meetingAudioSource as unknown as ReturnType<
  typeof vi.fn
>;
const listPeopleMock = api.listPeople as unknown as ReturnType<typeof vi.fn>;
const getPersonMock = api.getPerson as unknown as ReturnType<typeof vi.fn>;
const updatePersonMock = api.updatePerson as unknown as ReturnType<typeof vi.fn>;
const mergePeopleMock = api.mergePeople as unknown as ReturnType<typeof vi.fn>;
const deletePersonMock = api.deletePerson as unknown as ReturnType<typeof vi.fn>;
const ensureVoiceExamplesMock = api.ensureVoiceExamples as unknown as ReturnType<
  typeof vi.fn
>;
const voiceExampleSourceMock = api.voiceExampleSource as unknown as ReturnType<
  typeof vi.fn
>;

function personItem(overrides: Partial<PersonListItem> = {}): PersonListItem {
  return {
    id: "spk_0001",
    name: "Person A",
    aliases: ["Alpha"],
    color: "#112233",
    activeProfiles: 1,
    totalProfiles: 2,
    meetings: 1,
    ...overrides,
  };
}

function personView(overrides: Partial<PersonView> = {}): PersonView {
  return {
    id: "spk_0001",
    name: "Person A",
    aliases: ["Alpha"],
    notes: "Synthetic note",
    color: "#112233",
    createdAt: "2026-12-05T00:00:00Z",
    ...overrides,
  };
}

function detailFor(
  item: PersonListItem,
  overrides: Partial<PersonDetail> = {},
): PersonDetail {
  return {
    person: personView({
      id: item.id,
      name: item.name,
      aliases: item.aliases,
      color: item.color,
    }),
    profiles: [
      {
        id: "vp_0001",
        model: "synthetic-model",
        modelVersion: "1",
        speechMs: 60_000,
        samples: 4,
        quality: 0.9,
        status: "active",
        sourceMeetingId: "mtg_1",
        sourceMeetingTitle: "Synthetic sync",
        createdAt: "2026-12-05T00:00:00Z",
      },
    ],
    meetings: [
      {
        meetingId: "mtg_1",
        title: "Synthetic sync",
        startedAt: "2026-12-05T10:00:00Z",
        nameHidden: false,
        audioAvailable: true,
        clusters: [
          {
            localLabel: "SPK_00",
            status: "confirmed",
            speechMs: 60_000,
            confidence: 0.9,
            clips: [
              {
                startMs: 1_000,
                endMs: 5_000,
                text: "Synthetic excerpt",
              },
            ],
          },
        ],
      },
    ],
    hiddenMeetings: 0,
    ...overrides,
  };
}

function renderScreen() {
  return render(
    <>
      <PeopleScreen />
      <Toaster />
    </>,
  );
}

beforeEach(async () => {
  localStorage.clear();
  await i18n.changeLanguage("ru");
  useToastStore.getState().reset();
  usePeopleStore.setState(usePeopleStore.getInitialState(), true);
  useMeetingsStore.setState(
    {
      ...useMeetingsStore.getInitialState(),
      selectMeeting: vi.fn(async () => undefined),
      refreshSelected: vi.fn(async () => undefined),
    },
    true,
  );
  useAppStore.setState({ view: "meetings", language: "ru" });
  listPeopleMock.mockReset();
  getPersonMock.mockReset();
  updatePersonMock.mockReset();
  mergePeopleMock.mockReset();
  deletePersonMock.mockReset();
  ensureVoiceExamplesMock.mockReset();
  voiceExampleSourceMock.mockReset();
  ensureVoiceExamplesMock.mockResolvedValue({
    personId: "spk_0001",
    name: null,
    examples: [],
  });
  meetingAudioSourceMock.mockReset();
});

describe("PeopleScreen", () => {
  it("lists people, searches by alias, and opens the card", async () => {
    const user = userEvent.setup();
    const alpha = personItem();
    const beta = personItem({
      id: "spk_0002",
      name: "Person B",
      aliases: [],
      activeProfiles: 0,
      totalProfiles: 0,
      meetings: 0,
    });
    listPeopleMock.mockImplementation(async (query: string | null) =>
      query ? [alpha] : [alpha, beta],
    );
    getPersonMock.mockImplementation(async (personId: string) =>
      personId === alpha.id ? detailFor(alpha) : detailFor(beta),
    );

    renderScreen();

    expect(await screen.findAllByText("Person A")).not.toHaveLength(0);
    expect(screen.getByText("Person B")).toBeInTheDocument();
    expect(screen.getByText("Активных профилей: 1")).toBeInTheDocument();
    expect(screen.getByText("Встреч: 1")).toBeInTheDocument();

    await user.type(screen.getByPlaceholderText("Имя или алиас"), "Al");

    await waitFor(() =>
      expect(listPeopleMock).toHaveBeenLastCalledWith("Al"),
    );
    await waitFor(() =>
      expect(screen.queryByText("Person B")).not.toBeInTheDocument(),
    );
    expect(getPersonMock).toHaveBeenCalledWith("spk_0001");
  });

  it("opens a meeting from the person card", async () => {
    const user = userEvent.setup();
    const alpha = personItem();
    listPeopleMock.mockResolvedValue([alpha]);
    getPersonMock.mockResolvedValue(detailFor(alpha));

    renderScreen();

    await user.click(
      await screen.findByRole("button", { name: "Открыть встречу" }),
    );

    expect(useAppStore.getState().view).toBe("meetings");
    expect(useMeetingsStore.getState().selectMeeting).toHaveBeenCalledWith(
      "mtg_1",
    );
  });

  it("saves name, aliases and notes", async () => {
    const user = userEvent.setup();
    const alpha = personItem();
    const updated = personItem({
      name: "Person B",
      aliases: ["Beta"],
      color: "#112233",
    });
    listPeopleMock.mockResolvedValue([alpha]);
    getPersonMock.mockResolvedValue(detailFor(alpha));
    updatePersonMock.mockImplementation(
      async (_personId: string, input: unknown) => {
        expect(input).toEqual({
          name: "Person B",
          aliases: ["Alpha", "Beta"],
          notes: null,
          color: "#112233",
          nameScope: "all",
        });
        return detailFor(updated, {
          person: personView({
            id: updated.id,
            name: "Person B",
            aliases: ["Alpha", "Beta"],
            notes: null,
            color: "#112233",
          }),
        });
      },
    );

    renderScreen();

    await user.click(await screen.findByRole("button", { name: "Изменить" }));
    const nameInput = screen.getByLabelText("Имя");
    await user.clear(nameInput);
    await user.type(nameInput, "Person B");
    await user.type(screen.getByPlaceholderText("Новый алиас"), "Beta");
    await user.click(screen.getByRole("button", { name: "Добавить" }));
    const notes = screen.getByLabelText("Заметки");
    await user.clear(notes);
    await user.click(screen.getByRole("button", { name: "Сохранить" }));

    const dialog = await screen.findByRole("dialog", {
      name: "Применить имя к записям",
    });
    await user.click(
      within(dialog).getByRole("button", { name: /Ко всем записям/ }),
    );

    await waitFor(() =>
      expect(updatePersonMock).toHaveBeenCalledWith("spk_0001", {
        name: "Person B",
        aliases: ["Alpha", "Beta"],
        notes: null,
        color: "#112233",
        nameScope: "all",
      }),
    );
    expect(await screen.findByText("Изменения сохранены.")).toBeInTheDocument();
  });

  it("merges the selected person into a target", async () => {
    const user = userEvent.setup();
    const alpha = personItem();
    const beta = personItem({
      id: "spk_0002",
      name: "Person B",
      aliases: [],
      color: null,
    });
    const targetDetail = detailFor(beta, {
      person: personView({
        id: beta.id,
        name: "Person B",
        aliases: ["Person A"],
        color: null,
      }),
    });
    listPeopleMock.mockResolvedValue([alpha, beta]);
    getPersonMock.mockImplementation(async (personId: string) =>
      personId === beta.id ? targetDetail : detailFor(alpha),
    );
    mergePeopleMock.mockResolvedValue({
      person: targetDetail,
      adoptedName: "Person A",
      movedProfiles: 1,
      movedClusters: 1,
      rejectedProfiles: [],
    });

    renderScreen();

    await user.click(await screen.findByRole("button", { name: "Объединить" }));
    const dialog = screen.getByRole("dialog", { name: "Объединение людей" });
    await user.click(within(dialog).getByRole("button", { name: /Person B/ }));
    await user.click(
      within(dialog).getByRole("button", { name: "Объединить" }),
    );

    await waitFor(() =>
      expect(mergePeopleMock).toHaveBeenCalledWith("spk_0001", "spk_0002"),
    );
    expect(
      await screen.findByText("Объединено в «Person B»."),
    ).toBeInTheDocument();
  });

  it("deletes the selected person and selects the next one", async () => {
    const user = userEvent.setup();
    const alpha = personItem();
    const beta = personItem({
      id: "spk_0002",
      name: "Person B",
      aliases: [],
    });
    listPeopleMock
      .mockResolvedValueOnce([alpha, beta])
      .mockResolvedValue([beta]);
    getPersonMock.mockImplementation(async (personId: string) =>
      personId === beta.id ? detailFor(beta) : detailFor(alpha),
    );
    deletePersonMock.mockResolvedValue(undefined);

    renderScreen();

    await user.click(await screen.findByRole("button", { name: "Удалить" }));
    const dialog = screen.getByRole("dialog", { name: "Удаление человека" });
    await user.click(
      within(dialog).getByRole("button", { name: "Удалить человека" }),
    );

    await waitFor(() =>
      expect(deletePersonMock).toHaveBeenCalledWith("spk_0001"),
    );
    expect(await screen.findByText("Человек удалён.")).toBeInTheDocument();
    await waitFor(() =>
      expect(usePeopleStore.getState().selectedId).toBe("spk_0002"),
    );
  });

  it("cancels the apply-name dialog without saving", async () => {
    const user = userEvent.setup();
    const alpha = personItem();
    listPeopleMock.mockResolvedValue([alpha]);
    getPersonMock.mockResolvedValue(detailFor(alpha));

    renderScreen();

    await user.click(await screen.findByRole("button", { name: "Изменить" }));
    const nameInput = screen.getByLabelText("Имя");
    await user.clear(nameInput);
    await user.type(nameInput, "Person B");
    await user.click(screen.getByRole("button", { name: "Сохранить" }));

    const dialog = await screen.findByRole("dialog", {
      name: "Применить имя к записям",
    });
    await user.click(within(dialog).getByRole("button", { name: "Отмена" }));

    expect(updatePersonMock).not.toHaveBeenCalled();
    expect(screen.getByLabelText("Имя")).toHaveValue("Person B");
  });

  it("applies the name only to new recordings", async () => {
    const user = userEvent.setup();
    const alpha = personItem();
    listPeopleMock.mockResolvedValue([alpha]);
    getPersonMock.mockResolvedValue(detailFor(alpha));
    updatePersonMock.mockResolvedValue(
      detailFor(alpha, {
        person: personView({ name: "Person B", aliases: ["Alpha"] }),
      }),
    );

    renderScreen();

    await user.click(await screen.findByRole("button", { name: "Изменить" }));
    const nameInput = screen.getByLabelText("Имя");
    await user.clear(nameInput);
    await user.type(nameInput, "Person B");
    await user.click(screen.getByRole("button", { name: "Сохранить" }));

    const dialog = await screen.findByRole("dialog", {
      name: "Применить имя к записям",
    });
    await user.click(
      within(dialog).getByRole("button", { name: "Только к новым записям" }),
    );

    await waitFor(() =>
      expect(updatePersonMock).toHaveBeenCalledWith(
        "spk_0001",
        expect.objectContaining({ name: "Person B", nameScope: "future" }),
      ),
    );
  });

  it("shows clean voice examples with category, weight and source", async () => {
    const user = userEvent.setup();
    const alpha = personItem();
    listPeopleMock.mockResolvedValue([alpha]);
    getPersonMock.mockResolvedValue(detailFor(alpha));
    ensureVoiceExamplesMock.mockResolvedValue({
      personId: "spk_0001",
      name: "Person A",
      examples: [
        {
          id: "vex_00000000000000000000000000000001",
          category: "excellent",
          quality: 0.8,
          durationMs: 5_000,
          sourceMeetingId: "mtg_1",
          sourceMeetingTitle: "Synthetic sync",
          sourceMeetingStartedAt: "2026-12-05T10:00:00Z",
          sourceProfileId: null,
          createdAt: "2026-12-05T00:00:00Z",
          audioAvailable: true,
        },
      ],
    });
    voiceExampleSourceMock.mockResolvedValue("/tmp/example.wav");

    renderScreen();

    expect(await screen.findByText("Отлично слышно")).toBeInTheDocument();
    expect(screen.getByText("Качество: 80%")).toBeInTheDocument();
    expect(screen.getByText("Похоже на: Person A")).toBeInTheDocument();
    expect(
      screen.getAllByText(/Источник: Synthetic sync/).length,
    ).toBeGreaterThan(0);

    await user.click(
      screen.getByRole("button", {
        name: "Прослушать пример: Отлично слышно",
      }),
    );

    await waitFor(() =>
      expect(voiceExampleSourceMock).toHaveBeenCalledWith(
        "spk_0001",
        "vex_00000000000000000000000000000001",
      ),
    );
  });

  it("plays a person excerpt through the meeting audio source", async () => {
    const user = userEvent.setup();
    const alpha = personItem();
    listPeopleMock.mockResolvedValue([alpha]);
    getPersonMock.mockResolvedValue(detailFor(alpha));
    meetingAudioSourceMock.mockResolvedValue("/tmp/synthetic.wav");

    renderScreen();

    expect(await screen.findByText("Synthetic excerpt")).toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: /Прослушать реплику/ }),
    );

    await waitFor(() =>
      expect(meetingAudioSourceMock).toHaveBeenCalledWith("mtg_1"),
    );
  });

  it("keeps clip text and marks deleted audio", async () => {
    const alpha = personItem();
    listPeopleMock.mockResolvedValue([alpha]);
    getPersonMock.mockResolvedValue(
      detailFor(alpha, {
        meetings: [
          {
            meetingId: "mtg_1",
            title: "Synthetic sync",
            startedAt: "2026-12-05T10:00:00Z",
            nameHidden: false,
            audioAvailable: false,
            clusters: [
              {
                localLabel: "SPK_00",
                status: "confirmed",
                speechMs: 60_000,
                confidence: 0.9,
                clips: [
                  { startMs: 1_000, endMs: 5_000, text: "Synthetic excerpt" },
                ],
              },
            ],
          },
        ],
      }),
    );

    renderScreen();

    expect(await screen.findByText("Synthetic excerpt")).toBeInTheDocument();
    expect(screen.getByText("Аудио удалено")).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: /Прослушать реплику/ }),
    ).not.toBeInTheDocument();
  });

  it("shows directory errors as an alert toast instead of an inline banner", async () => {
    listPeopleMock.mockRejectedValue({ code: "database_error" });

    renderScreen();

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Локальная база данных вернула ошибку.");
    expect(
      within(screen.getByTestId("toaster")).getByText(
        "Локальная база данных вернула ошибку.",
      ),
    ).toBeInTheDocument();
  });

  it("shows hidden names and restores them everywhere", async () => {
    const user = userEvent.setup();
    const alpha = personItem();
    const hidden = detailFor(alpha, {
      hiddenMeetings: 2,
      meetings: [
        {
          meetingId: "mtg_1",
          title: "Synthetic sync",
          startedAt: "2026-12-05T10:00:00Z",
          nameHidden: true,
          audioAvailable: true,
          clusters: [
            {
              localLabel: "SPK_00",
              status: "confirmed",
              speechMs: 60_000,
              confidence: 0.9,
              clips: [],
            },
          ],
        },
      ],
    });
    listPeopleMock.mockResolvedValue([alpha]);
    getPersonMock.mockResolvedValue(hidden);
    updatePersonMock.mockResolvedValue(
      detailFor(alpha, {
        meetings: [
          {
            meetingId: "mtg_1",
            title: "Synthetic sync",
            startedAt: "2026-12-05T10:00:00Z",
            nameHidden: false,
            audioAvailable: true,
            clusters: [
              {
                localLabel: "SPK_00",
                status: "confirmed",
                speechMs: 60_000,
                confidence: 0.9,
                clips: [],
              },
            ],
          },
        ],
      }),
    );

    renderScreen();

    expect(await screen.findByText(/Имя скрыто/)).toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "Показать имя во всех записях" }),
    );

    await waitFor(() =>
      expect(updatePersonMock).toHaveBeenCalledWith("spk_0001", {
        name: "Person A",
        aliases: ["Alpha"],
        notes: "Synthetic note",
        color: "#112233",
        nameScope: "all",
      }),
    );
  });
});
