export type MeetingStatus = "imported" | "processing" | "ready" | "failed";

/** Meeting-local label for fragments that are not reliable speakers. */
export const UNKNOWN_LOCAL_LABEL = "SPK_UNKNOWN";

export type JobStatus = "pending" | "running" | "done" | "failed" | "cancelled";

export type SpeakerStatus =
  | "auto"
  | "confirmed"
  | "new"
  | "needs_review"
  | "unknown"
  | "rejected"
  | "superseded";

export type ProfileStatus = "active" | "stale" | "rejected";

export interface JobView {
  status: JobStatus;
  progress: number;
  attempts: number;
  error: string | null;
  nextRetryAt: string | null;
  /** When the job was queued; the queue timer counts from it. */
  createdAt: string;
  /** Start of the current stage; `null` while pending. */
  updatedAt: string | null;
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

export type ProfileEligibility =
  | "eligible"
  | "speech_too_short"
  | "quality_too_low"
  | "model_mismatch";

export type ProfileAddStatus =
  | "available"
  | "recorded"
  | "not_linked"
  | "similarity_high"
  | "speech_too_short"
  | "quality_too_low"
  | "model_mismatch";

export interface ExcerptView {
  startMs: number;
  endMs: number;
}

export interface TurnView {
  startMs: number;
  endMs: number;
}

export interface TimeRangeInput {
  startMs: number;
  endMs: number;
}

export interface CandidateView {
  personId: string;
  name: string | null;
  score: number;
}

export interface SpeakerView {
  id: string;
  localLabel: string;
  personId: string | null;
  profileId: string | null;
  name: string | null;
  /** The directory name is hidden in this meeting; show `personId` instead. */
  nameHidden: boolean;
  status: SpeakerStatus;
  confidence: number | null;
  margin: number | null;
  quality: number;
  speechMs: number;
  color: string | null;
  candidates: CandidateView[];
  excerpt: ExcerptView | null;
  turns: TurnView[];
  profileEligibility: ProfileEligibility;
  profileAdd: ProfileAddStatus;
}

export interface PersonMatchView {
  personId: string;
  name: string | null;
  color: string | null;
  score: number;
}

export type SegmentStatus = "ok" | "unknown_speaker" | "unintelligible";

export interface SegmentSpeakerView {
  localLabel: string;
  /** Linked person or the best review candidate. */
  personId: string | null;
  name: string | null;
  similarity: number | null;
  /** The person is a review candidate, not an assigned identity. */
  suggested: boolean;
  /** Similarity is below the review threshold; show a warning. */
  belowThreshold: boolean;
}

export interface SegmentView {
  startMs: number;
  endMs: number;
  localLabel: string;
  speakerId: string | null;
  speakerName: string | null;
  text: string;
  speakers: SegmentSpeakerView[];
  overlap: boolean;
  status: SegmentStatus;
}

export interface MeetingDetail {
  meeting: MeetingView;
  speakers: SpeakerView[];
  segments: SegmentView[];
  job: JobView | null;
}

export interface AddSpeakerProfileResult {
  detail: MeetingDetail;
  profileId: string;
  active: boolean;
  archivedProfileId: string | null;
}

export interface ClusterEditResult {
  detail: MeetingDetail;
  localLabels: string[];
}

export interface DeletionPersonView {
  personId: string;
  name: string | null;
}

export interface MeetingDeletionInfo {
  profilesDeletable: number;
  profilesKeptShared: number;
  peopleDeletable: DeletionPersonView[];
  peopleShared: DeletionPersonView[];
}

export interface ReprocessResult {
  jobId: number;
  detail: MeetingDetail;
}

export interface DeleteMeetingResult {
  profilesDeleted: number;
  peopleDeleted: number;
  profilesKeptShared: number;
  profilesKeptByChoice: number;
  audioRemoved: boolean;
}

export interface ExportResult {
  jsonFile: string;
  markdownFile: string;
}

export interface ImportCandidateView {
  fingerprint: string;
  fileName: string;
  sizeBytes: number;
  modifiedAt: string;
}

export interface WatchScanResult {
  candidates: ImportCandidateView[];
  newCount: number;
  dirAvailable: boolean;
  dirError: string | null;
}

/** Payload of the `auto-export-failed` Tauri event; safe code, no paths. */
export interface AutoExportFailure {
  meetingId: string;
  code: string;
}

export type AsrMode = "local" | "remote" | "not_configured";

export interface RuntimeStatus {
  asrConfigured: boolean;
  localAsrConfigured: boolean;
  asrEngineAvailable: boolean;
  activeAsrModel: string | null;
  diarizerConfigured: boolean;
  asrMode: AsrMode;
  asrConsentRequired: boolean;
  activeEmbeddingModel: string | null;
  modelsReady: boolean;
  migrating: boolean;
  staleProfiles: number;
  audioRetentionDays: number;
  onboardingCompleted: boolean;
  asrError: string | null;
  diarizerError: string | null;
  appVersion: string;
}

export const uiErrorCodes = [
  "invalid_meeting_id",
  "meeting_not_found",
  "meeting_not_startable",
  "meeting_audio_missing",
  "job_already_active",
  "job_in_progress",
  "job_not_cancellable",
  "asr_not_configured",
  "asr_engine_missing",
  "asr_engine_failed",
  "asr_timeout",
  "asr_cancelled",
  "asr_audio_invalid",
  "asr_model_missing",
  "asr_model_corrupt",
  "asr_model_already_installed",
  "asr_model_not_downloadable",
  "asr_model_in_progress",
  "asr_model_download_cancelled",
  "asr_model_download_failed",
  "diarizer_not_configured",
  "source_not_found",
  "source_not_file",
  "source_empty",
  "audio_tool_missing",
  "invalid_audio",
  "audio_import_failed",
  "speaker_not_found",
  "speaker_not_assignable",
  "meeting_busy",
  "meeting_not_ready",
  "export_directory_invalid",
  "export_write_failed",
  "export_inconsistent",
  "export_dir_missing",
  "export_dir_unwritable",
  "export_failed",
  "invalid_export_settings",
  "import_dir_missing",
  "import_dir_unreadable",
  "watch_file_changed",
  "watch_file_outside_folder",
  "watch_file_not_new",
  "speaker_not_mergeable",
  "speaker_turns_overlap",
  "invalid_split_ranges",
  "speaker_not_linked",
  "speaker_changed",
  "model_mismatch",
  "split_audio_unavailable",
  "split_failed",
  "person_not_found",
  "person_unavailable",
  "voice_profile_missing",
  "identity_not_ready",
  "invalid_name",
  "invalid_alias",
  "invalid_color",
  "invalid_notes",
  "same_person",
  "profile_already_recorded",
  "profile_not_eligible",
  "invalid_asr_config",
  "asr_consent_required",
  "asr_probe_failed",
  "asr_probe_unauthorized",
  "asr_probe_unsupported",
  "secret_store_unavailable",
  "model_unavailable",
  "model_not_installed",
  "model_incompatible",
  "model_migration_busy",
  "model_migration_failed",
  "invalid_retention_days",
  "invalid_identity_settings",
  "model_already_active",
  "model_already_installed",
  "model_not_downloadable",
  "model_download_in_progress",
  "model_download_cancelled",
  "model_download_failed",
  "model_checksum_mismatch",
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
