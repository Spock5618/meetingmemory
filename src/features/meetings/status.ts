import type { JobStatus, MeetingStatus } from "./types";

export function meetingStatusKey(status: MeetingStatus): string {
  return `status.${status}`;
}

export function jobStatusKey(status: JobStatus): string {
  return `status.${status}`;
}

/** Coarse pipeline stage inferred from persisted job progress. */
export function progressStageKey(progress: number): string {
  if (progress < 0.05) {
    return "status.preparing";
  }
  if (progress < 0.45) {
    return "status.transcribing";
  }
  if (progress < 0.8) {
    return "status.diarizing";
  }
  if (progress < 0.9) {
    return "status.matching";
  }
  if (progress < 1) {
    return "status.aligning";
  }
  return "status.done";
}

export function progressPercent(progress: number): number {
  return Math.min(100, Math.max(0, Math.round(progress * 100)));
}
