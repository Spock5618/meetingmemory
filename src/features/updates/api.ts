import { relaunch } from "@tauri-apps/plugin-process";
import { check } from "@tauri-apps/plugin-updater";

import {
  MAX_RELEASE_NOTES_LENGTH,
  type UpdateInfo,
  type UpdateProgress,
} from "./types";

type PendingUpdate = NonNullable<Awaited<ReturnType<typeof check>>>;

// The raw updater handle holds a resource on the Rust side and must never be
// stored in zustand or exposed to components. Only this module keeps it.
let pendingUpdate: PendingUpdate | null = null;
let pendingVersion: string | null = null;

function stripControlCharacters(value: string): string {
  let result = "";
  for (const character of value) {
    const code = character.charCodeAt(0);
    const isControl =
      (code >= 0 && code <= 8) ||
      code === 11 ||
      code === 12 ||
      (code >= 14 && code <= 31) ||
      code === 127;
    if (!isControl) {
      result += character;
    }
  }
  return result;
}

/** Release notes are untrusted: keep plain text, drop control characters. */
export function sanitizeReleaseNotes(value: string | undefined): string | null {
  if (!value) {
    return null;
  }

  const normalized = stripControlCharacters(value.replace(/\r\n?/g, "\n")).trim();

  if (!normalized) {
    return null;
  }

  return normalized.slice(0, MAX_RELEASE_NOTES_LENGTH);
}

function toUpdateInfo(update: PendingUpdate): UpdateInfo {
  return {
    version: update.version.slice(0, 64),
    currentVersion: update.currentVersion.slice(0, 64),
    date:
      typeof update.date === "string" && update.date.length <= 64
        ? update.date
        : null,
    notes: sanitizeReleaseNotes(update.body),
  };
}

async function releasePending(): Promise<void> {
  const current = pendingUpdate;
  pendingUpdate = null;
  pendingVersion = null;
  if (current) {
    try {
      await current.close();
    } catch {
      // Closing a stale handle is best effort; never surface plugin text.
    }
  }
}

export async function checkForUpdate(): Promise<UpdateInfo | null> {
  const update = await check();

  if (!update) {
    await releasePending();
    return null;
  }

  await releasePending();
  pendingUpdate = update;
  pendingVersion = update.version;
  return toUpdateInfo(update);
}

export async function downloadAndInstall(
  update: UpdateInfo,
  onProgress: (progress: UpdateProgress) => void,
  onInstalling?: () => void,
): Promise<void> {
  const target = pendingUpdate;
  if (!target || pendingVersion !== update.version) {
    throw new Error("update resource is not available");
  }

  let downloaded = 0;
  let total: number | null = null;

  await target.downloadAndInstall((event) => {
    if (event.event === "Started") {
      downloaded = 0;
      total = event.data.contentLength ?? null;
      onProgress({
        downloaded,
        total,
        percent: total !== null && total > 0 ? 0 : null,
      });
      return;
    }

    if (event.event === "Progress") {
      downloaded += event.data.chunkLength;
      onProgress({
        downloaded,
        total,
        percent:
          total && total > 0
            ? Math.min(100, Math.floor((downloaded / total) * 100))
            : null,
      });
      return;
    }

    onInstalling?.();
    onProgress({
      downloaded,
      total,
      percent: total && total > 0 ? 100 : null,
    });
  });

  pendingUpdate = null;
  pendingVersion = null;
}

export async function relaunchApp(): Promise<void> {
  await relaunch();
}
