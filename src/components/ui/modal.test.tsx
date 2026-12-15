import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { Modal } from "./modal";

function renderModal(props: Partial<Parameters<typeof Modal>[0]> = {}) {
  const onClose = props.onClose ?? vi.fn();
  render(
    <Modal labelledBy="sample-modal-title" onClose={onClose} {...props}>
      <h2 id="sample-modal-title">Synthetic title</h2>
      <p>Synthetic body</p>
    </Modal>,
  );
  return onClose;
}

describe("Modal", () => {
  it("renders a labelled modal dialog over a dark backdrop", () => {
    renderModal();

    const dialog = screen.getByRole("dialog", { name: "Synthetic title" });
    expect(dialog).toHaveAttribute("aria-modal", "true");
    expect(dialog).toHaveClass("max-w-lg", "rounded-xl", "bg-background");
    expect(dialog.parentElement).toHaveClass("fixed", "inset-0", "bg-black/40");
  });

  it("supports aria-label when there is no heading id", () => {
    render(
      <Modal label="Synthetic label" onClose={vi.fn()}>
        <p>Body</p>
      </Modal>,
    );

    expect(
      screen.getByRole("dialog", { name: "Synthetic label" }),
    ).toHaveAttribute("aria-label", "Synthetic label");
  });

  it("closes on Escape when not busy", async () => {
    const user = userEvent.setup();
    const onClose = renderModal();

    await user.keyboard("{Escape}");

    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("ignores Escape while busy", async () => {
    const user = userEvent.setup();
    const onClose = renderModal({ busy: true });

    await user.keyboard("{Escape}");

    expect(onClose).not.toHaveBeenCalled();
  });

  it("does not close on backdrop click", async () => {
    const user = userEvent.setup();
    const onClose = renderModal();

    const backdrop = screen.getByRole("dialog").parentElement!;
    await user.click(backdrop);

    expect(onClose).not.toHaveBeenCalled();
  });

  it("does not crash on Escape when no onClose is provided", () => {
    render(
      <Modal labelledBy="sample-modal-title">
        <h2 id="sample-modal-title">Title</h2>
      </Modal>,
    );

    expect(() =>
      fireEvent.keyDown(window, { key: "Escape" }),
    ).not.toThrow();
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });
});
