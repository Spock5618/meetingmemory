import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";

import type {
  AddSpeakerProfileResult,
  ClusterEditResult,
  DeleteMeetingResult,
  ExportResult,
  MeetingDeletionInfo,
  MeetingDetail,
  MeetingListItem,
  PersonMatchView,
  ReprocessResult,
  RuntimeStatus,
  TimeRangeInput,
  WatchScanResult,
} from "./types";

const audioExtensions = [
  "mp3",
  "m4a",
  "wav",
  "ogg",
  "flac",
  "mp4",
  "mov",
  "webm",
];

export function listMeetings(): Promise<MeetingListItem[]> {
  return invoke<MeetingListItem[]>("list_meetings");
}

export function getMeeting(meetingId: string): Promise<MeetingDetail> {
  return invoke<MeetingDetail>("get_meeting", { meetingId });
}

export function importMeeting(path: string): Promise<MeetingListItem> {
  return invoke<MeetingListItem>("import_meeting", { path });
}

export function startMeeting(meetingId: string): Promise<MeetingDetail> {
  return invoke<MeetingDetail>("start_meeting", { meetingId });
}

export function cancelMeeting(meetingId: string): Promise<MeetingDetail> {
  return invoke<MeetingDetail>("cancel_meeting", { meetingId });
}

export function meetingAudioSource(meetingId: string): Promise<string | null> {
  return invoke<string | null>("meeting_audio_source", { meetingId });
}

export function reprocessMeeting(meetingId: string): Promise<ReprocessResult> {
  return invoke<ReprocessResult>("reprocess_meeting", { meetingId });
}

export function getMeetingDeletionInfo(
  meetingId: string,
): Promise<MeetingDeletionInfo> {
  return invoke<MeetingDeletionInfo>("get_meeting_deletion_info", {
    meetingId,
  });
}

export function deleteMeeting(
  meetingId: string,
  deleteSpeakers: boolean,
): Promise<DeleteMeetingResult> {
  return invoke<DeleteMeetingResult>("delete_meeting", {
    meetingId,
    deleteSpeakers,
  });
}

export function assignSpeaker(
  meetingId: string,
  localLabel: string,
  personId: string,
): Promise<MeetingDetail> {
  return invoke<MeetingDetail>("assign_speaker", {
    meetingId,
    localLabel,
    personId,
  });
}

export function createSpeakerPerson(
  meetingId: string,
  localLabel: string,
  name: string | null,
): Promise<MeetingDetail> {
  return invoke<MeetingDetail>("create_speaker_person", {
    meetingId,
    localLabel,
    name,
  });
}

export function renameSpeakerPerson(
  meetingId: string,
  localLabel: string,
  name: string,
): Promise<MeetingDetail> {
  return invoke<MeetingDetail>("rename_speaker_person", {
    meetingId,
    localLabel,
    name,
  });
}

export function markSpeakerUnknown(
  meetingId: string,
  localLabel: string,
): Promise<MeetingDetail> {
  return invoke<MeetingDetail>("mark_speaker_unknown", {
    meetingId,
    localLabel,
  });
}

export function mergeSpeakers(
  meetingId: string,
  localLabels: string[],
): Promise<ClusterEditResult> {
  return invoke<ClusterEditResult>("merge_speakers", {
    meetingId,
    localLabels,
  });
}

export function splitSpeaker(
  meetingId: string,
  localLabel: string,
  ranges: TimeRangeInput[],
): Promise<ClusterEditResult> {
  return invoke<ClusterEditResult>("split_speaker", {
    meetingId,
    localLabel,
    ranges,
  });
}

export function unmatchSpeaker(
  meetingId: string,
  localLabel: string,
): Promise<MeetingDetail> {
  return invoke<MeetingDetail>("unmatch_speaker", {
    meetingId,
    localLabel,
  });
}

export function searchPeople(
  meetingId: string,
  localLabel: string,
  query: string,
): Promise<PersonMatchView[]> {
  return invoke<PersonMatchView[]>("search_people", {
    meetingId,
    localLabel,
    query,
  });
}

export function runtimeStatus(): Promise<RuntimeStatus> {
  return invoke<RuntimeStatus>("runtime_status");
}

export function addSpeakerProfile(
  meetingId: string,
  localLabel: string,
): Promise<AddSpeakerProfileResult> {
  return invoke<AddSpeakerProfileResult>("add_speaker_profile", {
    meetingId,
    localLabel,
  });
}

export function exportMeeting(
  meetingId: string,
  directory: string,
  locale: "ru" | "en",
): Promise<ExportResult> {
  return invoke<ExportResult>("export_meeting", {
    meetingId,
    directory,
    locale,
  });
}

/** Retry automatic export into the saved folder. */
export function retryAutoExport(meetingId: string): Promise<ExportResult> {
  return invoke<ExportResult>("retry_auto_export", { meetingId });
}

/** Choose an existing directory for the export files. */
export async function chooseExportDirectory(): Promise<string | null> {
  const selected = await open({
    multiple: false,
    directory: true,
  });
  return typeof selected === "string" ? selected : null;
}

export async function chooseAudioFile(): Promise<string | null> {
  const selected = await open({
    multiple: false,
    directory: false,
    filters: [{ name: "Audio and video", extensions: audioExtensions }],
  });
  return typeof selected === "string" ? selected : null;
}

/** Scan the configured incoming-recordings folder off the UI thread. */
export function scanImportFolder(): Promise<WatchScanResult> {
  return invoke<WatchScanResult>("scan_import_folder");
}

/** Import a watched candidate and optionally queue it for processing. */
export function importFromWatch(
  fingerprint: string,
  start: boolean,
): Promise<MeetingDetail> {
  return invoke<MeetingDetail>("import_from_watch", { fingerprint, start });
}

/** Mark a watched candidate as skipped. */
export function ignoreWatchedFile(fingerprint: string): Promise<void> {
  return invoke<void>("ignore_watched_file", { fingerprint });
}

export function toAudioUrl(path: string): string {
  return convertFileSrc(path);
}

/** Subscribe to Tauri drag-and-drop; resolves to an unsubscribe function. */
export function onFileDrop(
  handler: (paths: string[]) => void,
): Promise<() => void> {
  return getCurrentWebview().onDragDropEvent((event) => {
    if (event.payload.type === "drop") {
      handler(event.payload.paths);
    }
  });
}
