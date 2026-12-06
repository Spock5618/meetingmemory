export type UpdateStatus =
  | "idle"
  | "checking"
  | "upToDate"
  | "available"
  | "downloading"
  | "installing"
  | "restartRequired"
  | "error";

export interface UpdateInfo {
  version: string;
  currentVersion: string;
  date: string | null;
  notes: string | null;
}

export interface UpdateProgress {
  downloaded: number;
  total: number | null;
  percent: number | null;
}

export type UpdateErrorCode =
  | "update_check_failed"
  | "update_download_failed"
  | "update_install_failed"
  | "update_restart_failed";

export const UPDATE_DISMISSED_STORAGE_KEY =
  "meetingmemory.updates.dismissedVersion";

export const MAX_RELEASE_NOTES_LENGTH = 8000;
