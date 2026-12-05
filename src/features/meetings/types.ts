export type MeetingStatus = "imported" | "processing" | "ready" | "failed";

export type JobStatus = "pending" | "running" | "done" | "failed" | "cancelled";

export type SpeakerStatus =
  | "auto"
  | "confirmed"
  | "new"
  | "needs_review"
  | "unknown"
  | "rejected"
  | "superseded";

export interface JobView {
  status: JobStatus;
  progress: number;
  attempts: number;
  error: string | null;
  nextRetryAt: string | null;
  active: boolean;
}

export interface MeetingListItem {
  id: string;
  title: string | null;
  startedAt: string;
  durationMs: number;
  status: MeetingStatus;
  language: string | null;
  audioAvailable: boolean;
  job: JobView | null;
}

export interface MeetingView {
  id: string;
  title: string | null;
  startedAt: string;
  durationMs: number;
  status: MeetingStatus;
  language: string | null;
  asrProvider: string | null;
  asrModel: string | null;
  audioAvailable: boolean;
  audioDeleteAfter: string | null;
}

export interface SpeakerView {
  localLabel: string;
  personId: string | null;
  name: string | null;
  status: SpeakerStatus;
  confidence: number | null;
  speechMs: number;
  color: string | null;
}

export interface SegmentView {
  startMs: number;
  endMs: number;
  localLabel: string;
  speakerId: string | null;
  speakerName: string | null;
  text: string;
}

export interface MeetingDetail {
  meeting: MeetingView;
  speakers: SpeakerView[];
  segments: SegmentView[];
  job: JobView | null;
}

export interface RuntimeStatus {
  asrConfigured: boolean;
  diarizerConfigured: boolean;
  audioRetentionDays: number;
  appVersion: string;
}

export const uiErrorCodes = [
  "invalid_meeting_id",
  "meeting_not_found",
  "meeting_not_startable",
  "job_already_active",
  "job_not_cancellable",
  "asr_not_configured",
  "diarizer_not_configured",
  "source_not_found",
  "source_not_file",
  "source_empty",
  "audio_tool_missing",
  "invalid_audio",
  "audio_import_failed",
  "database_error",
  "internal_error",
  "unknown",
] as const;

export type UiErrorCode = (typeof uiErrorCodes)[number];

/** Client-side errors that never come from Rust. */
export type ClientErrorCode = "multiple_files";

export type ErrorCode = UiErrorCode | ClientErrorCode;

export function isUiErrorCode(value: unknown): value is UiErrorCode {
  return (
    typeof value === "string" &&
    (uiErrorCodes as readonly string[]).includes(value)
  );
}

export function errorCodeFrom(error: unknown): UiErrorCode {
  if (typeof error === "object" && error !== null && "code" in error) {
    const code = (error as { code?: unknown }).code;
    if (isUiErrorCode(code)) {
      return code;
    }
  }
  return "unknown";
}
