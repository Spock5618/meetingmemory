import type { JobStatus, MeetingStatus } from "./types";

/** Pipeline stages in execution order; each starts at a fixed progress point. */
export const pipelineStages = [
  "preparing",
  "transcribing",
  "diarizing",
  "matching",
  "aligning",
] as const;

export type PipelineStage = (typeof pipelineStages)[number];

export function meetingStatusKey(status: MeetingStatus): string {
  return `status.${status}`;
}

export function jobStatusKey(status: JobStatus): string {
  return `status.${status}`;
}

/** Zero-based index of the stage that has been reached, clamped to 0…4. */
export function stageIndex(progress: number): number {
  if (!Number.isFinite(progress) || progress < 0.05) {
    return 0;
  }
  if (progress < 0.45) {
    return 1;
  }
  if (progress < 0.8) {
    return 2;
  }
  if (progress < 0.9) {
    return 3;
  }
  return 4;
}

/** Translation key of the stage reached at this progress value. */
export function progressStageKey(progress: number): string {
  return `status.${pipelineStages[stageIndex(progress)]}`;
}
