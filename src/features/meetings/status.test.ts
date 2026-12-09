import { describe, expect, it } from "vitest";

import { pipelineStages, progressStageKey, stageIndex } from "./status";

describe("stageIndex", () => {
  it("maps progress boundaries to zero-based stages", () => {
    expect(stageIndex(0)).toBe(0);
    expect(stageIndex(0.05)).toBe(1);
    expect(stageIndex(0.45)).toBe(2);
    expect(stageIndex(0.8)).toBe(3);
    expect(stageIndex(0.9)).toBe(4);
    expect(stageIndex(1)).toBe(4);
  });

  it("clamps invalid and out-of-range progress", () => {
    expect(stageIndex(-0.5)).toBe(0);
    expect(stageIndex(1.5)).toBe(4);
    expect(stageIndex(Number.NaN)).toBe(0);
  });

  it("orders the five pipeline stages", () => {
    expect(pipelineStages).toEqual([
      "preparing",
      "transcribing",
      "diarizing",
      "matching",
      "aligning",
    ]);
    expect(progressStageKey(0.45)).toBe("status.diarizing");
    expect(progressStageKey(0)).toBe("status.preparing");
  });
});
