import {
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import i18n from "@/i18n";
import { useMeetingsStore } from "@/features/meetings/useMeetingsStore";
import { useAppStore } from "@/stores/useAppStore";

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
}));

const listPeopleMock = api.listPeople as unknown as ReturnType<typeof vi.fn>;
const getPersonMock = api.getPerson as unknown as ReturnType<typeof vi.fn>;
const updatePersonMock = api.updatePerson as unknown as ReturnType<typeof vi.fn>;
const mergePeopleMock = api.mergePeople as unknown as ReturnType<typeof vi.fn>;
const deletePersonMock = api.deletePerson as unknown as ReturnType<typeof vi.fn>;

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
        clusters: [
          {
            localLabel: "SPK_00",
            status: "confirmed",
            speechMs: 60_000,
            confidence: 0.9,
          },
        ],
      },
    ],
    ...overrides,
  };
}

beforeEach(async () => {
  localStorage.clear();
  await i18n.changeLanguage("ru");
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

    render(<PeopleScreen />);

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

    render(<PeopleScreen />);

    await user.click(
      await screen.findByRole("button", { name: /Synthetic sync/ }),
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

    render(<PeopleScreen />);

    await user.click(await screen.findByRole("button", { name: "Изменить" }));
    const nameInput = screen.getByLabelText("Имя");
    await user.clear(nameInput);
    await user.type(nameInput, "Person B");
    await user.type(screen.getByPlaceholderText("Новый алиас"), "Beta");
    await user.click(screen.getByRole("button", { name: "Добавить" }));
    const notes = screen.getByLabelText("Заметки");
    await user.clear(notes);
    await user.click(screen.getByRole("button", { name: "Сохранить" }));

    await waitFor(() =>
      expect(updatePersonMock).toHaveBeenCalledWith("spk_0001", {
        name: "Person B",
        aliases: ["Alpha", "Beta"],
        notes: null,
        color: "#112233",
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

    render(<PeopleScreen />);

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

    render(<PeopleScreen />);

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
});
