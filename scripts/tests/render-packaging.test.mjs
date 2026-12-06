import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";

import { describe, expect, it } from "vitest";

import {
  defaultTemplates,
  renderPackaging,
  validateReport,
} from "../lib/packaging.mjs";
import { REPO_ROOT } from "../lib/runtime-assets.mjs";
import { buildReleaseReport } from "../build-release-report.mjs";

const ARM_URL =
  "https://github.com/Spock5618/meetingmemory/releases/download/v0.1.0/MeetingMemory_0.1.0_aarch64.dmg";
const INTEL_URL =
  "https://github.com/Spock5618/meetingmemory/releases/download/v0.1.0/MeetingMemory_0.1.0_x64.dmg";
const WINDOWS_URL =
  "https://github.com/Spock5618/meetingmemory/releases/download/v0.1.0/MeetingMemory_0.1.0_x64-setup.exe";

function report(overrides = {}) {
  return {
    version: "0.1.0",
    releaseDate: "2026-12-06",
    artifacts: {
      "windows-x86_64": { url: WINDOWS_URL, sha256: "1".repeat(64) },
      "darwin-aarch64": { url: ARM_URL, sha256: "2".repeat(64) },
      "darwin-x86_64": { url: INTEL_URL, sha256: "3".repeat(64) },
    },
    ...overrides,
  };
}

function templates() {
  return defaultTemplates(REPO_ROOT).map(([file, output]) => [
    readFileSync(file, "utf8"),
    output,
  ]);
}

describe("release report", () => {
  it("accepts a complete report", () => {
    expect(validateReport(report()).ok).toBe(true);
  });

  it("rejects a leading v, bad hashes and identical macOS artifacts", () => {
    const value = report({
      version: "v0.1.0",
      artifacts: {
        "windows-x86_64": { url: WINDOWS_URL, sha256: "zz" },
        "darwin-aarch64": { url: ARM_URL, sha256: "2".repeat(64) },
        "darwin-x86_64": { url: INTEL_URL, sha256: "2".repeat(64) },
      },
    });
    const result = validateReport(value);
    expect(result.ok).toBe(false);
    expect(result.errors.join("\n")).toMatch(/SemVer/);
    expect(result.errors.join("\n")).toMatch(/sha256/);
    expect(result.errors.join("\n")).toMatch(/different SHA-256/);
  });

  it("rejects non-HTTPS artifact URLs and unsafe names", () => {
    const value = report();
    value.artifacts["windows-x86_64"].url = "http://example.test/a.exe";
    value.artifacts["darwin-aarch64"].name = "../escape.dmg";
    const result = validateReport(value);
    expect(result.ok).toBe(false);
  });
});

describe("packaging templates", () => {
  it("renders winget and cask values from the report", () => {
    const rendered = renderPackaging({ report: report(), templates: templates() });
    const installer = rendered.get("winget/Spock5618.MeetingMemory.installer.yaml");
    expect(installer).toContain("PackageVersion: 0.1.0");
    expect(installer).toContain(WINDOWS_URL);
    expect(installer).toContain(`InstallerSha256: ${"1".repeat(64)}`);
    expect(installer).toContain("Architecture: x64");

    const locale = rendered.get("winget/Spock5618.MeetingMemory.locale.en-US.yaml");
    expect(locale).toContain("License: AGPL-3.0-only");
    expect(locale).toContain("PackageIdentifier: Spock5618.MeetingMemory");

    const cask = rendered.get("homebrew/Casks/meetingmemory.rb");
    expect(cask).toContain(ARM_URL);
    expect(cask).toContain(INTEL_URL);
    expect(cask).toContain(`sha256 "${"2".repeat(64)}"`);
    expect(cask).toContain(`sha256 "${"3".repeat(64)}"`);
    expect(cask).not.toContain("{{");
    expect(cask).not.toMatch(/\/home\//);
  });

  it("keeps the rendered file list limited to safe relative paths", () => {
    const rendered = renderPackaging({ report: report(), templates: templates() });
    for (const key of rendered.keys()) {
      expect(path.isAbsolute(key)).toBe(false);
      expect(key).not.toContain("..");
    }
  });
});

describe("release report from artifacts", () => {
  it("finds the NSIS installer and both dmgs", () => {
    const directory = mkdtempSync(path.join(os.tmpdir(), "mm-report-"));
    for (const name of [
      "MeetingMemory_0.1.0_x64-setup.exe",
      "MeetingMemory_0.1.0_aarch64.dmg",
      "MeetingMemory_0.1.0_x64.dmg",
      "MeetingMemory_0.1.0_x64-setup.exe.sig",
      "latest.json",
    ]) {
      writeFileSync(path.join(directory, name), "asset");
    }
    const value = buildReleaseReport({
      releaseDir: directory,
      version: "0.1.0",
      releaseDate: "2026-12-06",
    });
    expect(value.artifacts["windows-x86_64"].name).toBe(
      "MeetingMemory_0.1.0_x64-setup.exe",
    );
    expect(value.artifacts["darwin-aarch64"].url).toContain("aarch64");
    expect(value.artifacts["darwin-x86_64"].sha256).toHaveLength(64);
  });

  it("fails when an artifact is missing or duplicated", () => {
    const directory = mkdtempSync(path.join(os.tmpdir(), "mm-report-bad-"));
    writeFileSync(path.join(directory, "MeetingMemory_0.1.0_x64-setup.exe"), "a");
    expect(() =>
      buildReleaseReport({
        releaseDir: directory,
        version: "0.1.0",
        releaseDate: "2026-12-06",
      }),
    ).toThrow(/macOS/);
  });
});
