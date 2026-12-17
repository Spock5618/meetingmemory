import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import i18n from "@/i18n";
import { useToastStore, type ToastKind } from "@/stores/useToastStore";

import { Toaster } from "./toast";

function push(kind: ToastKind, message: string) {
  act(() => {
    useToastStore.getState().push({ kind, message });
  });
}

beforeEach(async () => {
  await i18n.changeLanguage("ru");
  vi.useFakeTimers();
  useToastStore.getState().reset();
});

afterEach(() => {
  act(() => {
    useToastStore.getState().reset();
  });
  vi.useRealTimers();
});

describe("Toaster", () => {
  it("hides a success toast after 5 seconds and an error after 8 seconds", () => {
    render(<Toaster />);
    push("success", "Synthetic success");
    push("error", "Synthetic error");

    expect(screen.getAllByTestId("toast-progress")).toHaveLength(2);
    const successProgress = screen
      .getByText("Synthetic success")
      .parentElement?.querySelector<HTMLElement>(
        '[data-testid="toast-progress"]',
      );
    const errorProgress = screen
      .getByText("Synthetic error")
      .parentElement?.querySelector<HTMLElement>(
        '[data-testid="toast-progress"]',
      );
    expect(successProgress?.style.animationDuration).toBe("5000ms");
    expect(errorProgress?.style.animationDuration).toBe("8000ms");

    act(() => {
      vi.advanceTimersByTime(4999);
    });
    expect(screen.getByText("Synthetic success")).toBeInTheDocument();
    expect(screen.getByText("Synthetic error")).toBeInTheDocument();

    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(screen.queryByText("Synthetic success")).not.toBeInTheDocument();
    expect(screen.getByText("Synthetic error")).toBeInTheDocument();

    act(() => {
      vi.advanceTimersByTime(2999);
    });
    expect(screen.getByText("Synthetic error")).toBeInTheDocument();
    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(screen.queryByText("Synthetic error")).not.toBeInTheDocument();
  });

  it("renders an action button and dismisses on click", () => {
    const onClick = vi.fn();
    render(<Toaster />);
    act(() => {
      useToastStore.getState().push({
        kind: "error",
        message: "Synthetic failure",
        action: { label: "Повторить экспорт", onClick },
      });
    });
    fireEvent.click(
      screen.getByRole("button", { name: "Повторить экспорт" }),
    );
    expect(onClick).toHaveBeenCalledTimes(1);
    expect(screen.queryByText("Synthetic failure")).not.toBeInTheDocument();
  });

  it("pauses on hover and resumes the remaining time", () => {
    render(<Toaster />);
    push("success", "Paused on hover");

    const progress = screen.getByTestId<HTMLElement>("toast-progress");
    expect(progress.style.animationDuration).toBe("5000ms");
    expect(progress.style.animationPlayState).toBe("running");

    act(() => {
      vi.advanceTimersByTime(2000);
    });
    fireEvent.mouseEnter(screen.getByText("Paused on hover"));
    expect(
      screen.getByTestId<HTMLElement>("toast-progress").style
        .animationPlayState,
    ).toBe("paused");
    act(() => {
      vi.advanceTimersByTime(10000);
    });
    expect(screen.getByText("Paused on hover")).toBeInTheDocument();

    fireEvent.mouseLeave(screen.getByText("Paused on hover"));
    expect(
      screen.getByTestId<HTMLElement>("toast-progress").style
        .animationPlayState,
    ).toBe("running");
    act(() => {
      vi.advanceTimersByTime(2999);
    });
    expect(screen.getByText("Paused on hover")).toBeInTheDocument();
    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(screen.queryByText("Paused on hover")).not.toBeInTheDocument();
  });

  it("pauses on focus and keeps the pause while hovered or focused", () => {
    render(<Toaster />);
    push("success", "Paused on focus");
    act(() => {
      vi.advanceTimersByTime(2000);
    });

    const close = screen.getByRole("button", {
      name: "Закрыть уведомление",
    });
    fireEvent.mouseEnter(screen.getByText("Paused on focus"));
    fireEvent.focus(close);
    fireEvent.mouseLeave(screen.getByText("Paused on focus"));
    act(() => {
      vi.advanceTimersByTime(10000);
    });
    expect(screen.getByText("Paused on focus")).toBeInTheDocument();

    fireEvent.blur(close);
    act(() => {
      vi.advanceTimersByTime(2999);
    });
    expect(screen.getByText("Paused on focus")).toBeInTheDocument();
    act(() => {
      vi.advanceTimersByTime(1);
    });
    expect(screen.queryByText("Paused on focus")).not.toBeInTheDocument();
  });

  it("dismisses immediately with the close button", () => {
    render(<Toaster />);
    push("success", "Close me");

    fireEvent.click(
      screen.getByRole("button", { name: "Закрыть уведомление" }),
    );

    expect(screen.queryByText("Close me")).not.toBeInTheDocument();
    expect(useToastStore.getState().toasts).toHaveLength(0);
  });

  it("keeps at most four toasts and evicts the oldest", () => {
    render(<Toaster />);
    for (let index = 1; index <= 5; index += 1) {
      push("success", `Synthetic toast ${index}`);
    }

    expect(screen.queryByText("Synthetic toast 1")).not.toBeInTheDocument();
    for (let index = 2; index <= 5; index += 1) {
      expect(
        screen.getByText(`Synthetic toast ${index}`),
      ).toBeInTheDocument();
    }
    expect(useToastStore.getState().toasts).toHaveLength(4);
  });

  it("uses status and alert roles, polite live region and status tokens", () => {
    render(<Toaster />);
    push("success", "Synthetic success");
    push("error", "Synthetic error");

    const success = screen.getByText("Synthetic success").closest("[role]");
    const error = screen.getByText("Synthetic error").closest("[role]");
    expect(success).toHaveAttribute("role", "status");
    expect(success).toHaveAttribute("aria-live", "polite");
    expect(success?.className).toContain("bg-status-success-soft");
    expect(success?.className).toContain("border-status-success-border");
    expect(success?.className).toContain("text-status-success");
    expect(error).toHaveAttribute("role", "alert");
    expect(error?.className).toContain("bg-status-danger-soft");
    expect(error?.className).toContain("border-status-danger-border");
    expect(error?.className).toContain("text-status-danger");

    const toaster = screen.getByTestId("toaster");
    expect(toaster.className).toContain("fixed");
    expect(toaster.className).toContain("bottom-4");
    expect(toaster.className).toContain("right-4");
  });
});
