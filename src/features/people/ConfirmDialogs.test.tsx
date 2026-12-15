import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import i18n from "@/i18n";

import { ApplyNameDialog } from "./ApplyNameDialog";
import { DeletePersonDialog } from "./DeletePersonDialog";
import { MergePersonDialog } from "./MergePersonDialog";
import type { PersonListItem } from "./types";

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

beforeEach(async () => {
  await i18n.changeLanguage("ru");
});

describe("Voice directory confirmation dialogs", () => {
  it("DeletePersonDialog confirms, cancels and blocks Escape while busy", async () => {
    const user = userEvent.setup();
    const onConfirm = vi.fn();
    const onClose = vi.fn();
    const { rerender } = render(
      <DeletePersonDialog
        busy={false}
        onConfirm={onConfirm}
        onClose={onClose}
      />,
    );

    const dialog = screen.getByRole("dialog", { name: "Удаление человека" });
    await user.click(
      within(dialog).getByRole("button", { name: "Удалить человека" }),
    );
    expect(onConfirm).toHaveBeenCalledTimes(1);

    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledTimes(1);
    await user.click(within(dialog).getByRole("button", { name: "Отмена" }));
    expect(onClose).toHaveBeenCalledTimes(2);

    rerender(
      <DeletePersonDialog busy onConfirm={onConfirm} onClose={onClose} />,
    );
    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledTimes(2);
    expect(
      within(dialog).getByRole("button", { name: "Удалить человека" }),
    ).toBeDisabled();
    expect(
      within(dialog).getByRole("button", { name: "Отмена" }),
    ).toBeDisabled();
  });

  it("MergePersonDialog selects a target, cancels and blocks Escape while busy", async () => {
    const user = userEvent.setup();
    const onConfirm = vi.fn();
    const onClose = vi.fn();
    const people = [
      personItem(),
      personItem({ id: "spk_0002", name: "Person B", aliases: [] }),
    ];
    const { rerender } = render(
      <MergePersonDialog
        people={people}
        sourceId="spk_0001"
        busy={false}
        onConfirm={onConfirm}
        onClose={onClose}
      />,
    );

    const dialog = screen.getByRole("dialog", { name: "Объединение людей" });
    await user.click(within(dialog).getByRole("button", { name: /Person B/ }));
    expect(
      within(dialog).getByText(
        "Профили и встречи перейдут к «Person B». Продолжить?",
      ),
    ).toBeInTheDocument();
    await user.click(
      within(dialog).getByRole("button", { name: "Объединить" }),
    );
    expect(onConfirm).toHaveBeenCalledWith("spk_0002");

    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledTimes(1);
    await user.click(within(dialog).getByRole("button", { name: "Отмена" }));
    expect(onClose).toHaveBeenCalledTimes(2);

    rerender(
      <MergePersonDialog
        people={people}
        sourceId="spk_0001"
        busy
        onConfirm={onConfirm}
        onClose={onClose}
      />,
    );
    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledTimes(2);
    expect(
      within(dialog).getByRole("button", { name: "Объединить" }),
    ).toBeDisabled();
    expect(
      within(dialog).getByRole("button", { name: "Отмена" }),
    ).toBeDisabled();
  });

  it("ApplyNameDialog applies, cancels and blocks Escape while busy", async () => {
    const user = userEvent.setup();
    const onApplyAll = vi.fn();
    const onApplyFuture = vi.fn();
    const onCancel = vi.fn();
    const { rerender } = render(
      <ApplyNameDialog
        open
        count={3}
        busy={false}
        onApplyAll={onApplyAll}
        onApplyFuture={onApplyFuture}
        onCancel={onCancel}
      />,
    );

    const dialog = screen.getByRole("dialog", {
      name: "Применить имя к записям",
    });
    await user.click(
      within(dialog).getByRole("button", { name: "Ко всем записям (3)" }),
    );
    expect(onApplyAll).toHaveBeenCalledTimes(1);
    await user.click(
      within(dialog).getByRole("button", { name: "Только к новым записям" }),
    );
    expect(onApplyFuture).toHaveBeenCalledTimes(1);

    await user.keyboard("{Escape}");
    expect(onCancel).toHaveBeenCalledTimes(1);
    await user.click(
      within(dialog).getByRole("button", { name: "Отмена" }),
    );
    expect(onCancel).toHaveBeenCalledTimes(2);

    rerender(
      <ApplyNameDialog
        open
        count={3}
        busy
        onApplyAll={onApplyAll}
        onApplyFuture={onApplyFuture}
        onCancel={onCancel}
      />,
    );
    await user.keyboard("{Escape}");
    expect(onCancel).toHaveBeenCalledTimes(2);
    expect(
      within(dialog).getByRole("button", { name: "Ко всем записям (3)" }),
    ).toBeDisabled();
  });

  it("ApplyNameDialog stays closed when open is false", () => {
    render(
      <ApplyNameDialog
        open={false}
        count={3}
        busy={false}
        onApplyAll={vi.fn()}
        onApplyFuture={vi.fn()}
        onCancel={vi.fn()}
      />,
    );

    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});
