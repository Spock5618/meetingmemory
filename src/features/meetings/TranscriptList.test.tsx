import { render, screen } from "@testing-library/react";
import { beforeAll, describe, expect, it, vi } from "vitest";

import i18n from "@/i18n";

import { TranscriptList } from "./TranscriptList";
import type { SegmentView } from "./types";

beforeAll(async () => {
  await i18n.changeLanguage("ru");
});

function segment(overrides: Partial<SegmentView>): SegmentView {
  return {
    startMs: 0,
    endMs: 1_000,
    localLabel: "SPK_00",
    speakerId: null,
    speakerName: null,
    text: "Синтетическая реплика.",
    speakers: [],
    overlap: false,
    status: "ok",
    ...overrides,
  };
}

describe("TranscriptList", () => {
  it("shows similarity and marks simultaneous speech", () => {
    render(
      <TranscriptList
        activeIndex={-1}
        onPlay={vi.fn()}
        segments={[
          segment({
            speakers: [
              {
                localLabel: "SPK_00",
                personId: "spk_0001",
                name: "Person A",
                similarity: 0.88,
              suggested: false,
              belowThreshold: false,
            },
              {
                localLabel: "SPK_01",
                personId: "spk_0002",
                name: "Person B",
                similarity: 0.76,
              suggested: false,
              belowThreshold: false,
            },
            ],
            overlap: true,
          }),
        ]}
      />,
    );

    expect(
      screen.getByText(
        "Person A · сходство 0.88 + Person B · сходство 0.76 · одновременно",
      ),
    ).toBeInTheDocument();
  });

  it("shows a suggested speaker with a warning below the threshold", () => {
    render(
      <TranscriptList
        activeIndex={-1}
        onPlay={vi.fn()}
        segments={[
          segment({
            speakers: [
              {
                localLabel: "SPK_00",
                personId: "spk_0002",
                name: "Person B",
                similarity: 0.62,
                suggested: true,
                belowThreshold: true,
              },
            ],
            status: "unknown_speaker",
          }),
        ]}
      />,
    );

    expect(
      screen.getByText(
        "Person B · сходство 0.62 · ниже порога, может быть ошибочно",
      ),
    ).toBeInTheDocument();
  });

  it("renders no text for unintelligible speech", () => {
    render(
      <TranscriptList
        activeIndex={-1}
        onPlay={vi.fn()}
        segments={[
          segment({ text: "", status: "unintelligible" }),
        ]}
      />,
    );

    expect(screen.getByText("Не разборчиво")).toBeInTheDocument();
    expect(
      screen.queryByText("Синтетическая реплика."),
    ).not.toBeInTheDocument();
  });
});
