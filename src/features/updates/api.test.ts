import { relaunch } from "@tauri-apps/plugin-process";
import { check } from "@tauri-apps/plugin-updater";
import { beforeEach, describe, expect, it, vi } from "vitest";

import {
  checkForUpdate,
  downloadAndInstall,
  relaunchApp,
  sanitizeReleaseNotes,
} from "./api";
import type { UpdateProgress } from "./types";

vi.mock("@tauri-apps/plugin-updater", () => ({
  check: vi.fn(),
}));

vi.mock("@tauri-apps/plugin-process", () => ({
  relaunch: vi.fn(async () => undefined),
}));

const checkMock = check as unknown as ReturnType<typeof vi.fn>;
const relaunchMock = relaunch as unknown as ReturnType<typeof vi.fn>;

interface FakeUpdate {
  version: string;
  currentVersion: string;
  date?: string;
  body?: string;
  rawJson: Record<string, unknown>;
  close: ReturnType<typeof vi.fn>;
  downloadAndInstall: ReturnType<typeof vi.fn>;
}

function fakeUpdate(overrides: Partial<FakeUpdate> = {}): FakeUpdate {
  return {
    version: "0.2.0",
    currentVersion: "0.1.0",
    date: "2026-12-06T10:00:00Z",
    body: "Release notes",
    rawJson: { private: "secret" },
    close: vi.fn(async () => undefined),
    downloadAndInstall: vi.fn(async () => undefined),
    ...overrides,
  };
}

describe("updates api", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  it("keeps release notes as bounded plain text", () => {
    expect(sanitizeReleaseNotes("  A\u0000B\u0007\r\nC  ")).toBe("AB\nC");
    expect(sanitizeReleaseNotes("\u0000\u0007")).toBeNull();
    expect(sanitizeReleaseNotes(undefined)).toBeNull();
    expect(sanitizeReleaseNotes("x".repeat(9000))).toHaveLength(8000);
  });

  it("returns only safe update fields without the raw manifest", async () => {
    const update = fakeUpdate({
      body: "Line 1\r\nLine 2\u0000",
      rawJson: { private: "secret" },
    });
    checkMock.mockResolvedValue(update as never);

    const info = await checkForUpdate();

    expect(info).toEqual({
      version: "0.2.0",
      currentVersion: "0.1.0",
      date: "2026-12-06T10:00:00Z",
      notes: "Line 1\nLine 2",
    });
    expect(JSON.stringify(info)).not.toContain("secret");
  });

  it("maps download events to bytes, percent and the installing phase", async () => {
    const update = fakeUpdate({
      downloadAndInstall: vi.fn(async (handler) => {
        handler({ event: "Started", data: { contentLength: 200 } });
        handler({ event: "Progress", data: { chunkLength: 50 } });
        handler({ event: "Progress", data: { chunkLength: 150 } });
        handler({ event: "Finished" });
      }),
    });
    checkMock.mockResolvedValue(update as never);

    const info = await checkForUpdate();
    expect(info).not.toBeNull();

    const progress: UpdateProgress[] = [];
    const installing = vi.fn();
    await downloadAndInstall(
      info!,
      (next) => progress.push(next),
      installing,
    );

    expect(progress).toEqual([
      { downloaded: 0, total: 200, percent: 0 },
      { downloaded: 50, total: 200, percent: 25 },
      { downloaded: 200, total: 200, percent: 100 },
      { downloaded: 200, total: 200, percent: 100 },
    ]);
    expect(installing).toHaveBeenCalledTimes(1);
  });

  it("handles a response without a content length", async () => {
    const update = fakeUpdate({
      downloadAndInstall: vi.fn(async (handler) => {
        handler({ event: "Started", data: {} });
        handler({ event: "Progress", data: { chunkLength: 100 } });
        handler({ event: "Finished" });
      }),
    });
    checkMock.mockResolvedValue(update as never);

    const info = await checkForUpdate();
    const progress: UpdateProgress[] = [];
    await downloadAndInstall(info!, (next) => progress.push(next));

    expect(progress).toEqual([
      { downloaded: 0, total: null, percent: null },
      { downloaded: 100, total: null, percent: null },
      { downloaded: 100, total: null, percent: null },
    ]);
  });

  it("rejects installation without a checked update handle", async () => {
    checkMock.mockResolvedValue(null);
    await checkForUpdate();

    await expect(
      downloadAndInstall(
        {
          version: "0.2.0",
          currentVersion: "0.1.0",
          date: null,
          notes: null,
        },
        () => undefined,
      ),
    ).rejects.toThrow();
  });

  it("relaunches through the process plugin", async () => {
    await relaunchApp();
    expect(relaunchMock).toHaveBeenCalledTimes(1);
  });
});
