import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";

import i18n from "@/i18n";

import { RecalculateRetentionDialog } from "./RecalculateRetentionDialog";

const preview = { days: 3, affected: 2, expired: 1, skippedBusy: 0 };

beforeEach(async () => {
  await i18n.changeLanguage("ru");
});

describe("RecalculateRetentionDialog", () => {
  it("applies, cancels and blocks Escape while busy", async () => {
    const user = userEvent.setup();
    const onApply = vi.fn();
    const onClose = vi.fn();
    const { rerender } = render(
      <RecalculateRetentionDialog
        preview={preview}
        report={null}
        busy={false}
        onApply={onApply}
        onClose={onClose}
      />,
    );

    const dialog = screen.getByRole("dialog", {
      name: "Пересчитать существующие встречи",
    });
    await user.click(
      within(dialog).getByRole("button", {
        name: "Пересчитать и удалить истёкшее",
      }),
    );
    expect(onApply).toHaveBeenCalledTimes(1);

    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledTimes(1);
    await user.click(
      within(dialog).getByRole("button", { name: "Отменить обработку" }),
    );
    expect(onClose).toHaveBeenCalledTimes(2);

    rerender(
      <RecalculateRetentionDialog
        preview={preview}
        report={null}
        busy
        onApply={onApply}
        onClose={onClose}
      />,
    );
    await user.keyboard("{Escape}");
    expect(onClose).toHaveBeenCalledTimes(2);
    expect(
      within(dialog).getByRole("button", {
        name: "Пересчитать и удалить истёкшее",
      }),
    ).toBeDisabled();
    expect(
      within(dialog).getByRole("button", { name: "Отменить обработку" }),
    ).toBeDisabled();
  });
});
