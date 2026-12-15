import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import i18n from "@/i18n";

import { DeleteMeetingDialog } from "./DeleteMeetingDialog";
import { MergeSpeakersDialog } from "./MergeSpeakersDialog";
import { ReprocessMeetingDialog } from "./ReprocessMeetingDialog";
import { SplitSpeakerDialog } from "./SplitSpeakerDialog";
import { UnmatchSpeakerDialog } from "./UnmatchSpeakerDialog";
import type { SpeakerView } from "./types";

const info = {
  profilesDeletable: 1,
  profilesKeptShared: 0,
  peopleDeletable: [{ personId: "spk_0001", name: "Person A" }],
  peopleShared: [],
};

function speaker(overrides: Partial<SpeakerView> = {}): SpeakerView {
  return {
    id: "ms_0001",
    localLabel: "SPK_00",
    personId: "spk_0001",
    profileId: "vp_0001",
    name: "Person A",
    nameHidden: false,
    status: "auto",
    confidence: 0.91,
    margin: 0.2,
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

beforeEach(async () => {
  await i18n.changeLanguage("ru");
});

describe("Meeting confirmation dialogs", () => {
  it("DeleteMeetingDialog confirms, cancels and blocks Escape while busy", async () => {
    const user = userEvent.setup();
    const onConfirm = vi.fn();
    const onCancel = vi.fn();
    const { rerender } = render(
      <DeleteMeetingDialog
        meetingTitle="Synthetic sync"
        info={info}
        infoLoading={false}
        busy={false}
        onConfirm={onConfirm}
        onCancel={onCancel}
      />,
    );

    const dialog = screen.getByRole("dialog", {
      name: "Удалить «Synthetic sync»?",
    });
    await user.keyboard("{Escape}");
    expect(onCancel).toHaveBeenCalledTimes(1);

    await user.click(within(dialog).getByRole("checkbox"));
    await user.click(
      within(dialog).getByRole("button", { name: "Удалить встречу" }),
    );
    expect(onConfirm).toHaveBeenCalledWith(true);

    await user.click(
      within(dialog).getByRole("button", { name: "Отмена" }),
    );
    expect(onCancel).toHaveBeenCalledTimes(2);

    rerender(
      <DeleteMeetingDialog
        meetingTitle="Synthetic sync"
        info={info}
        infoLoading={false}
        busy
        onConfirm={onConfirm}
        onCancel={onCancel}
      />,
    );
    await user.keyboard("{Escape}");
    expect(onCancel).toHaveBeenCalledTimes(2);
    expect(
      within(dialog).getByRole("button", { name: "Удалить встречу" }),
    ).toBeDisabled();
    expect(
      within(dialog).getByRole("button", { name: "Отмена" }),
    ).toBeDisabled();
  });

  it("ReprocessMeetingDialog confirms, cancels and blocks Escape while busy", async () => {
    const user = userEvent.setup();
    const onConfirm = vi.fn();
    const onCancel = vi.fn();
    const { rerender } = render(
      <ReprocessMeetingDialog
        busy={false}
        onConfirm={onConfirm}
        onCancel={onCancel}
      />,
    );

    const dialog = screen.getByRole("dialog", {
      name: "Переобработать встречу",
    });
    await user.click(
      within(dialog).getByRole("button", { name: "Переобработать" }),
    );
    expect(onConfirm).toHaveBeenCalledTimes(1);

    await user.keyboard("{Escape}");
    expect(onCancel).toHaveBeenCalledTimes(1);
    await user.click(
      within(dialog).getByRole("button", { name: "Отмена" }),
    );
    expect(onCancel).toHaveBeenCalledTimes(2);

    rerender(
      <ReprocessMeetingDialog
        busy
        onConfirm={onConfirm}
        onCancel={onCancel}
      />,
    );
    await user.keyboard("{Escape}");
    expect(onCancel).toHaveBeenCalledTimes(2);
    expect(
      within(dialog).getByRole("button", { name: "Переобработать" }),
    ).toBeDisabled();
  });

  it("MergeSpeakersDialog confirms, cancels and blocks Escape while busy", async () => {
    const user = userEvent.setup();
    const onConfirm = vi.fn();
    const onCancel = vi.fn();
    const speakers = [
      speaker(),
      speaker({ id: "ms_0002", localLabel: "SPK_01", name: null }),
    ];
    const { rerender } = render(
      <MergeSpeakersDialog
        open
        labels={["SPK_00", "SPK_01"]}
        speakers={speakers}
        busy={false}
        onConfirm={onConfirm}
        onCancel={onCancel}
      />,
    );

    const dialog = screen.getByRole("dialog", {
      name: "Объединить спикеров",
    });
    await user.click(
      within(dialog).getByRole("button", { name: "Объединить" }),
    );
    expect(onConfirm).toHaveBeenCalledTimes(1);

    await user.keyboard("{Escape}");
    expect(onCancel).toHaveBeenCalledTimes(1);
    await user.click(within(dialog).getByRole("button", { name: "Отмена" }));
    expect(onCancel).toHaveBeenCalledTimes(2);

    rerender(
      <MergeSpeakersDialog
        open
        labels={["SPK_00", "SPK_01"]}
        speakers={speakers}
        busy
        onConfirm={onConfirm}
        onCancel={onCancel}
      />,
    );
    await user.keyboard("{Escape}");
    expect(onCancel).toHaveBeenCalledTimes(2);
    expect(
      within(dialog).getByRole("button", { name: "Объединить" }),
    ).toBeDisabled();
    expect(
      within(dialog).getByRole("button", { name: "Отмена" }),
    ).toBeDisabled();
  });

  it("SplitSpeakerDialog confirms, cancels and blocks Escape while busy", async () => {
    const user = userEvent.setup();
    const onConfirm = vi.fn();
    const onCancel = vi.fn();
    const view = speaker();
    const { rerender } = render(
      <SplitSpeakerDialog
        open
        speaker={view}
        busy={false}
        onConfirm={onConfirm}
        onCancel={onCancel}
      />,
    );

    const dialog = screen.getByRole("dialog", { name: /Разделить/ });
    await user.click(
      within(dialog).getByRole("checkbox", {
        name: "Начать новый кластер после 00:30",
      }),
    );
    await user.click(
      within(dialog).getByRole("button", { name: "Разделить" }),
    );
    expect(onConfirm).toHaveBeenCalledWith([
      { startMs: 0, endMs: 30_000 },
      { startMs: 40_000, endMs: 70_000 },
    ]);

    await user.keyboard("{Escape}");
    expect(onCancel).toHaveBeenCalledTimes(1);
    await user.click(within(dialog).getByRole("button", { name: "Отмена" }));
    expect(onCancel).toHaveBeenCalledTimes(2);

    rerender(
      <SplitSpeakerDialog
        open
        speaker={view}
        busy
        onConfirm={onConfirm}
        onCancel={onCancel}
      />,
    );
    await user.keyboard("{Escape}");
    expect(onCancel).toHaveBeenCalledTimes(2);
    expect(
      within(dialog).getByRole("button", { name: "Разделить" }),
    ).toBeDisabled();
    expect(
      within(dialog).getByRole("button", { name: "Отмена" }),
    ).toBeDisabled();
  });

  it("UnmatchSpeakerDialog confirms, cancels and blocks Escape while busy", async () => {
    const user = userEvent.setup();
    const onConfirm = vi.fn();
    const onCancel = vi.fn();
    const view = speaker();
    const { rerender } = render(
      <UnmatchSpeakerDialog
        open
        speaker={view}
        busy={false}
        onConfirm={onConfirm}
        onCancel={onCancel}
      />,
    );

    const dialog = screen.getByRole("dialog", { name: /Отменить матч/ });
    await user.click(
      within(dialog).getByRole("button", { name: "Отменить матч" }),
    );
    expect(onConfirm).toHaveBeenCalledTimes(1);

    await user.keyboard("{Escape}");
    expect(onCancel).toHaveBeenCalledTimes(1);
    await user.click(within(dialog).getByRole("button", { name: "Отмена" }));
    expect(onCancel).toHaveBeenCalledTimes(2);

    rerender(
      <UnmatchSpeakerDialog
        open
        speaker={view}
        busy
        onConfirm={onConfirm}
        onCancel={onCancel}
      />,
    );
    await user.keyboard("{Escape}");
    expect(onCancel).toHaveBeenCalledTimes(2);
    expect(
      within(dialog).getByRole("button", { name: "Отменить матч" }),
    ).toBeDisabled();
    expect(
      within(dialog).getByRole("button", { name: "Отмена" }),
    ).toBeDisabled();
  });
});
