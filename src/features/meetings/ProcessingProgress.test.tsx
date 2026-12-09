import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import i18n from "@/i18n";

import { ProcessingProgress } from "./ProcessingProgress";
import type { JobView } from "./types";

const BASE = new Date("2026-12-09T12:00:00Z").getTime();

function at(offsetMs: number): string {
  return new Date(BASE + offsetMs).toISOString();
}

function job(overrides: Partial<JobView> = {}): JobView {
  return {
    status: "running",
    progress: 0.45,
    attempts: 1,
    error: null,
    nextRetryAt: null,
    createdAt: at(-120_000),
    updatedAt: at(-10_000),
    active: true,
    ...overrides,
  };
}

describe("ProcessingProgress", () => {
  beforeEach(async () => {
    await i18n.changeLanguage("ru");
    vi.useFakeTimers();
    vi.setSystemTime(BASE);
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("shows queue time for a pending job without a bar", () => {
    render(
      <ProcessingProgress
        job={job({
          status: "pending",
          progress: 0,
          attempts: 0,
          createdAt: at(-42_000),
          updatedAt: null,
        })}
        variant="compact"
      />,
    );

    expect(screen.getByText("В очереди · 00:42")).toBeInTheDocument();
    expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
    expect(screen.queryByText(/Попытки/)).not.toBeInTheDocument();

    act(() => {
      vi.advanceTimersByTime(1000);
    });
    expect(screen.getByText("В очереди · 00:43")).toBeInTheDocument();
  });

  it("names the current stage and shows one total timer", () => {
    render(<ProcessingProgress job={job()} variant="compact" />);

    expect(screen.getByText("Определение спикеров")).toBeInTheDocument();
    expect(screen.getByText("3/5")).toBeInTheDocument();
    expect(screen.getByText("Всего: 02:00")).toBeInTheDocument();
    expect(screen.getByText("Всего: 02:00").closest("[aria-live]")).toBeNull();
    expect(screen.queryByText("00:10")).not.toBeInTheDocument();
    expect(screen.queryByText(/45\s?%/)).not.toBeInTheDocument();
    expect(screen.queryByText(/осталось/i)).not.toBeInTheDocument();
    expect(screen.queryByText(/Попытки/)).not.toBeInTheDocument();

    const bar = screen.getByRole("progressbar", {
      name: "Прогресс обработки",
    });
    expect(bar).not.toHaveAttribute("aria-valuenow");
    expect(bar).toHaveAttribute("aria-valuemin", "0");
    expect(bar).toHaveAttribute("aria-valuemax", "100");

    act(() => {
      vi.advanceTimersByTime(2000);
    });
    expect(screen.getByText("Всего: 02:02")).toBeInTheDocument();
  });

  it("lists every stage and the total time in the full variant", () => {
    render(<ProcessingProgress job={job()} variant="full" />);

    expect(screen.getByText("Всего: 02:00")).toBeInTheDocument();
    expect(screen.getByText("Стадия 3 из 5")).toBeInTheDocument();
    for (const label of [
      "Подготовка",
      "Распознавание речи",
      "Определение спикеров",
      "Сопоставление голосов",
      "Выравнивание текста",
    ]) {
      expect(screen.getAllByText(label).length).toBeGreaterThan(0);
    }

    const current = screen
      .getAllByText("Определение спикеров")
      .find((element) => element.closest("li")?.getAttribute("aria-current"));
    expect(current?.closest("li")).toHaveAttribute("aria-current", "step");
  });

  it("counts down to a retry without a running timer or bar", () => {
    render(
      <ProcessingProgress
        job={job({
          status: "failed",
          attempts: 2,
          nextRetryAt: at(25_000),
          updatedAt: at(-300_000),
        })}
        variant="compact"
      />,
    );

    expect(screen.getByText("Повтор через 00:25")).toBeInTheDocument();
    expect(screen.queryByText(/Попытки/)).not.toBeInTheDocument();
    expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
    expect(screen.queryByText("00:25")).not.toBeInTheDocument();

    act(() => {
      vi.advanceTimersByTime(1000);
    });
    expect(screen.getByText("Повтор через 00:24")).toBeInTheDocument();
  });

  it("marks the failed stage in the full retry view", () => {
    render(
      <ProcessingProgress
        job={job({ status: "failed", nextRetryAt: at(25_000) })}
        variant="full"
      />,
    );

    const failed = screen
      .getAllByText("Определение спикеров")
      .find((element) => element.closest("li")?.getAttribute("aria-current"));
    expect(failed?.closest("li")).toHaveAttribute("aria-current", "step");
    expect(screen.getByText("Ошибка на этой стадии")).toBeInTheDocument();
  });

  it("falls back to 00:00 for an invalid timestamp", () => {
    render(
      <ProcessingProgress
        job={job({
          status: "pending",
          progress: 0,
          createdAt: "not-a-timestamp",
          updatedAt: null,
        })}
        variant="compact"
      />,
    );

    expect(screen.getByText("В очереди · 00:00")).toBeInTheDocument();
  });

  it("renders nothing for finished or inactive jobs", () => {
    for (const status of ["done", "cancelled", "failed"] as const) {
      const { container, unmount } = render(
        <ProcessingProgress
          job={job({ status, active: false, progress: 1 })}
          variant="full"
        />,
      );
      expect(container).toBeEmptyDOMElement();
      unmount();
    }
  });
});
