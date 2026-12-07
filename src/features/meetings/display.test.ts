import { describe, expect, it } from "vitest";

import { segmentSpeakerName, speakerDisplayName } from "./display";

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
