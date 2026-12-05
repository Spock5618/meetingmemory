import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import App from "@/App";
import i18n, { LANGUAGE_STORAGE_KEY } from "@/i18n";
import { useAppStore } from "@/stores/useAppStore";
import { useMeetingsStore } from "@/features/meetings/useMeetingsStore";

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
  runtimeStatus: vi.fn(async () => ({
    asrConfigured: true,
    diarizerConfigured: true,
    audioRetentionDays: 7,
    appVersion: "0.1.0",
  })),
  chooseAudioFile: vi.fn(async () => null),
  toAudioUrl: vi.fn((path: string) => path),
  onFileDrop: vi.fn(async () => () => undefined),
}));

describe("App", () => {
  beforeEach(async () => {
    localStorage.clear();
    useAppStore.setState({ language: "ru" });
    useMeetingsStore.setState(useMeetingsStore.getInitialState(), true);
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
});
