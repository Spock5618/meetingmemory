import { create } from "zustand";

import {
  checkForUpdate,
  downloadAndInstall,
  relaunchApp,
} from "./api";
import {
  UPDATE_DISMISSED_STORAGE_KEY,
  type UpdateErrorCode,
  type UpdateInfo,
  type UpdateProgress,
  type UpdateStatus,
} from "./types";

interface UpdateState {
  status: UpdateStatus;
  info: UpdateInfo | null;
  progress: UpdateProgress | null;
  error: UpdateErrorCode | null;
  dismissedVersion: string | null;
  check: (options?: { silent?: boolean }) => Promise<boolean>;
  install: () => Promise<boolean>;
  restart: () => Promise<boolean>;
  dismiss: (version: string) => void;
  clearError: () => void;
}

function readDismissedVersion(): string | null {
  try {
    const value = globalThis.localStorage?.getItem(
      UPDATE_DISMISSED_STORAGE_KEY,
    );
    return value && value.length <= 64 ? value : null;
  } catch {
    return null;
  }
}

function persistDismissedVersion(version: string): void {
  try {
    globalThis.localStorage?.setItem(UPDATE_DISMISSED_STORAGE_KEY, version);
  } catch {
    // A blocked storage must not break dismissing a banner.
  }
}

const busyStatuses: UpdateStatus[] = [
  "checking",
  "downloading",
  "installing",
];

export const useUpdateStore = create<UpdateState>((set, get) => ({
  status: "idle",
  info: null,
  progress: null,
  error: null,
  dismissedVersion: readDismissedVersion(),

  check: async ({ silent = false } = {}) => {
    const previous = get();
    if (busyStatuses.includes(previous.status)) {
      return false;
    }

    set({ status: "checking", error: null });

    try {
      const info = await checkForUpdate();
      if (!info) {
        set({
          status: "upToDate",
          info: null,
          progress: null,
          error: null,
        });
        return true;
      }

      set({
        status: "available",
        info,
        progress: null,
        error: null,
      });
      return true;
    } catch {
      if (silent) {
        // A background check must not replace what the user already sees.
        set({
          status: previous.status,
          info: previous.info,
          progress: previous.progress,
          error: previous.error,
        });
      } else {
        set({
          status: "error",
          info: previous.info,
          progress: null,
          error: "update_check_failed",
        });
      }
      return false;
    }
  },

  install: async () => {
    const { info, status, error } = get();
    if (!info || busyStatuses.includes(status)) {
      return false;
    }
    if (status === "restartRequired" || status === "upToDate") {
      return false;
    }
    if (status === "error" && error === "update_restart_failed") {
      return false;
    }

    let installing = false;
    set({
      status: "downloading",
      progress: { downloaded: 0, total: null, percent: null },
      error: null,
    });

    try {
      await downloadAndInstall(
        info,
        (progress) => {
          set({ status: installing ? "installing" : "downloading", progress });
        },
        () => {
          installing = true;
          set({ status: "installing" });
        },
      );
      set({ status: "restartRequired", error: null });
      return true;
    } catch {
      set({
        status: "error",
        error: installing ? "update_install_failed" : "update_download_failed",
      });
      return false;
    }
  },

  restart: async () => {
    const { status, error } = get();
    if (status !== "restartRequired" && error !== "update_restart_failed") {
      return false;
    }

    try {
      await relaunchApp();
      return true;
    } catch {
      set({ status: "error", error: "update_restart_failed" });
      return false;
    }
  },

  dismiss: (version) => {
    persistDismissedVersion(version);
    set({ dismissedVersion: version });
  },

  clearError: () => {
    set({
      status: get().info ? "available" : "idle",
      error: null,
    });
  },
}));
