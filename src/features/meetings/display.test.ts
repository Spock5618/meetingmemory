import { describe, expect, it } from "vitest";

import {
  segmentSpeakerName,
  speakerDisplayName,
  speakerSummaryCounts,
} from "./display";
import type { SpeakerView } from "./types";

function speaker(overrides: Partial<SpeakerView> = {}): SpeakerView {
  return {
    id: "ms_0001",
    localLabel: "SPK_00",
    personId: null,
    profileId: null,
    name: null,
    nameHidden: false,
    status: "needs_review",
    confidence: null,
    margin: null,
    quality: 0.9,
    speechMs: 30_000,
    color: null,
    candidates: [],
    excerpt: null,
    turns: [{ startMs: 0, endMs: 30_000 }],
    profileEligibility: "eligible",
    profileAdd: "not_linked",
    ...overrides,
  };
}

describe("speaker display names", () => {
  it("uses the directory name when it is visible", () => {
    expect(
      speakerDisplayName({
        name: "Person A",
        nameHidden: false,
        personId: "spk_0001",
        localLabel: "SPK_00",
      }),
    ).toBe("Person A");
  });

  it("falls back to the stable id when the name is hidden", () => {
    expect(
      speakerDisplayName({
        name: "Person A",
        nameHidden: true,
        personId: "spk_0001",
        localLabel: "SPK_00",
      }),
    ).toBe("spk_0001");
  });

  it("uses the stable id for a linked person without a name", () => {
    expect(
      speakerDisplayName({
        name: null,
        nameHidden: false,
        personId: "spk_0001",
        localLabel: "SPK_00",
      }),
    ).toBe("spk_0001");
  });

  it("keeps the local label for an unlinked cluster", () => {
    expect(
      speakerDisplayName({
        name: null,
        nameHidden: false,
        personId: null,
        localLabel: "SPK_00",
      }),
    ).toBe("SPK_00");
  });

  it("resolves transcript speaker names the same way", () => {
    expect(
      segmentSpeakerName({
        speakerName: "Person A",
        speakerId: "spk_0001",
        localLabel: "SPK_00",
      }),
    ).toBe("Person A");
    expect(
      segmentSpeakerName({
        speakerName: null,
        speakerId: "spk_0001",
        localLabel: "SPK_00",
      }),
    ).toBe("spk_0001");
    expect(
      segmentSpeakerName({
        speakerName: null,
        speakerId: null,
        localLabel: "SPK_UNKNOWN",
      }),
    ).toBe("SPK_UNKNOWN");
  });
});

describe("speaker summary counts", () => {
  it("counts named and unnamed voices, ignoring set-aside clusters", () => {
    const counts = speakerSummaryCounts([
      speaker({
        id: "ms_0001",
        personId: "spk_0001",
        name: "Person A",
        status: "confirmed",
      }),
      speaker({ id: "ms_0002", localLabel: "SPK_01" }),
      speaker({
        id: "ms_0003",
        localLabel: "SPK_02",
        personId: "spk_0002",
        status: "new",
      }),
      speaker({
        id: "ms_0004",
        localLabel: "SPK_03",
        status: "unknown",
      }),
      speaker({
        id: "ms_0005",
        localLabel: "SPK_04",
        status: "rejected",
      }),
      speaker({
        id: "ms_0006",
        localLabel: "SPK_05",
        status: "superseded",
      }),
    ]);

    expect(counts).toEqual({
      found: 3,
      unnamed: 2,
      otherVoicesTurns: 0,
    });
  });

  it("treats a hidden name as unnamed and sums other-voices turns", () => {
    const counts = speakerSummaryCounts([
      speaker({
        id: "ms_0001",
        personId: "spk_0001",
        name: "Person A",
        nameHidden: true,
        status: "confirmed",
      }),
      speaker({
        id: "ms_0002",
        localLabel: "SPK_UNKNOWN",
        status: "unknown",
        turns: [
          { startMs: 0, endMs: 1_000 },
          { startMs: 2_000, endMs: 3_000 },
        ],
      }),
    ]);

    expect(counts).toEqual({
      found: 1,
      unnamed: 1,
      otherVoicesTurns: 2,
    });
  });
});
