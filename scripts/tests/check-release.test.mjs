import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";

import { describe, expect, it } from "vitest";

import { PLATFORMS, PLATFORM_TARGETS, checkRelease } from "../check-release.mjs";
import { loadManifest } from "../lib/runtime-assets.mjs";

const VERSION = "0.1.0";

function assetName(platform) {
  return {
    "windows-x86_64": "MeetingMemory_0.1.0_x64-setup.exe",
    "linux-x86_64": "MeetingMemory_0.1.0_amd64.AppImage",
    "linux-aarch64": "MeetingMemory_0.1.0_aarch64.AppImage",
    "darwin-aarch64": "MeetingMemory_0.1.0_aarch64.dmg",
    "darwin-x86_64": "MeetingMemory_0.1.0_x64.dmg",
  }[platform];
}

function latest({ omit = null, emptySignature = null } = {}) {
  const platforms = {};
  for (const platform of PLATFORMS) {
    if (platform === omit) {
      continue;
    }
    platforms[platform] = {
      url: `https://github.com/Spock5618/meetingmemory/releases/download/v${VERSION}/${assetName(platform)}`,
      signature: platform === emptySignature ? "" : "signed",
    };
  }
  return { version: VERSION, notes: "notes", pub_date: "2026-12-06T00:00:00Z", platforms };
}

function releaseDir(manifest) {
  const directory = mkdtempSync(path.join(os.tmpdir(), "mm-release-"));
  writeFileSync(path.join(directory, "latest.json"), JSON.stringify(manifest));
  for (const platform of PLATFORMS) {
    if (manifest.platforms[platform]) {
      writeFileSync(path.join(directory, assetName(platform)), "binary");
    }
  }
  return directory;
}

function relinkName(platform) {
  const version = loadManifest().ffmpeg.version;
  return `ffmpeg-${version}-${PLATFORM_TARGETS[platform]}-relink.tar.gz`;
}

function addRelinkAssets(directory, { omit = null } = {}) {
  for (const platform of PLATFORMS) {
    if (platform !== omit) {
      writeFileSync(path.join(directory, relinkName(platform)), "relink");
    }
  }
}

describe("check-release", () => {
  it("accepts all five platforms with assets and signatures", () => {
    const result = checkRelease({ releaseDir: releaseDir(latest()) });
    expect(result.errors).toEqual([]);
    expect(result.ok).toBe(true);
  });

  it("rejects a missing linux-aarch64 entry", () => {
    const result = checkRelease({
      releaseDir: releaseDir(latest({ omit: "linux-aarch64" })),
    });
    expect(result.ok).toBe(false);
    expect(result.errors.join("\n")).toMatch(/linux-aarch64/);
  });

  it("rejects empty signatures and missing assets", () => {
    const directory = releaseDir(latest({ emptySignature: "darwin-x86_64" }));
    const result = checkRelease({ releaseDir: directory });
    expect(result.ok).toBe(false);
    expect(result.errors.join("\n")).toMatch(/empty signature/);

    const missing = releaseDir(latest());
    rmSync(path.join(missing, assetName("linux-aarch64")));
    const missingResult = checkRelease({ releaseDir: missing });
    expect(missingResult.ok).toBe(false);
    expect(missingResult.errors.join("\n")).toMatch(/asset is missing/);
  });

  it("rejects a missing latest.json", () => {
    const directory = mkdtempSync(path.join(os.tmpdir(), "mm-release-empty-"));
    expect(checkRelease({ releaseDir: directory }).ok).toBe(false);
  });

  it("requires LGPL relink materials for every platform when asked", () => {
    const directory = releaseDir(latest());
    expect(checkRelease({ releaseDir: directory, requireRelink: true }).ok).toBe(false);

    addRelinkAssets(directory);
    expect(checkRelease({ releaseDir: directory, requireRelink: true }).ok).toBe(true);

    rmSync(path.join(directory, relinkName("linux-aarch64")));
    const result = checkRelease({ releaseDir: directory, requireRelink: true });
    expect(result.ok).toBe(false);
    expect(result.errors.join("\n")).toMatch(/relink materials are missing/);
  });
});
