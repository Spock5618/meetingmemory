#!/usr/bin/env node
// Verify a draft release before it is published.
//
// `latest.json` must list all five supported platforms with non-empty HTTPS
// URLs and updater signatures, and every referenced asset must be present in
// the downloaded release directory.

import { existsSync, readFileSync, statSync } from "node:fs";
import path from "node:path";

import { sha256File, loadManifest } from "./lib/runtime-assets.mjs";

export const PLATFORMS = [
  "windows-x86_64",
  "linux-x86_64",
  "linux-aarch64",
  "darwin-aarch64",
  "darwin-x86_64",
];

export const PLATFORM_TARGETS = {
  "windows-x86_64": "x86_64-pc-windows-msvc",
  "linux-x86_64": "x86_64-unknown-linux-gnu",
  "linux-aarch64": "aarch64-unknown-linux-gnu",
  "darwin-aarch64": "aarch64-apple-darwin",
  "darwin-x86_64": "x86_64-apple-darwin",
};

function isHttpsUrl(value) {
  if (typeof value !== "string") {
    return false;
  }
  try {
    return new URL(value).protocol === "https:";
  } catch {
    return false;
  }
}

export function checkRelease({ releaseDir, reportPath = null, requireRelink = false }) {
  const errors = [];
  const latestPath = path.join(releaseDir, "latest.json");
  if (!existsSync(latestPath)) {
    return { ok: false, errors: ["latest.json is missing"] };
  }
  let latest;
  try {
    latest = JSON.parse(readFileSync(latestPath, "utf8"));
  } catch {
    return { ok: false, errors: ["latest.json is not valid JSON"] };
  }
  if (typeof latest.version !== "string" || latest.version.length === 0) {
    errors.push("latest.json has no version");
  }
  const platforms = latest.platforms;
  if (!platforms || typeof platforms !== "object") {
    return { ok: false, errors: ["latest.json has no platforms object"] };
  }
  const keys = Object.keys(platforms).sort();
  const expected = [...PLATFORMS].sort();
  if (keys.join(",") !== expected.join(",")) {
    errors.push(`latest.json platforms must be exactly: ${PLATFORMS.join(", ")}`);
  }
  for (const platform of PLATFORMS) {
    const entry = platforms[platform];
    if (!entry || typeof entry !== "object") {
      errors.push(`${platform} is missing`);
      continue;
    }
    if (!isHttpsUrl(entry.url)) {
      errors.push(`${platform} has no HTTPS url`);
      continue;
    }
    if (typeof entry.signature !== "string" || entry.signature.trim().length === 0) {
      errors.push(`${platform} has an empty signature`);
    }
    let assetName;
    try {
      assetName = decodeURIComponent(new URL(entry.url).pathname.split("/").pop() ?? "");
    } catch {
      errors.push(`${platform} url is malformed`);
      continue;
    }
    if (assetName.length === 0) {
      errors.push(`${platform} url has no asset name`);
      continue;
    }
    const asset = path.join(releaseDir, assetName);
    if (!existsSync(asset)) {
      errors.push(`${platform} asset is missing from the release directory: ${assetName}`);
    } else if (statSync(asset).size === 0) {
      errors.push(`${platform} asset is empty: ${assetName}`);
    }
  }

  if (reportPath) {
    const report = JSON.parse(readFileSync(reportPath, "utf8"));
    const artifacts = report.artifacts ?? {};
    for (const [key, value] of Object.entries(artifacts)) {
      const file = path.join(releaseDir, path.basename(new URL(value.url).pathname));
      if (!existsSync(file)) {
        errors.push(`report artifact ${key} is missing from the release directory`);
      } else if (sha256File(file) !== value.sha256) {
        errors.push(`report artifact ${key} has a different SHA-256`);
      }
    }
  }

  if (requireRelink) {
    const version = loadManifest().ffmpeg.version;
    for (const platform of PLATFORMS) {
      const name = `ffmpeg-${version}-${PLATFORM_TARGETS[platform]}-relink.tar.gz`;
      const archive = path.join(releaseDir, name);
      if (!existsSync(archive)) {
        errors.push(`LGPL relink materials are missing: ${name}`);
      } else if (statSync(archive).size === 0) {
        errors.push(`LGPL relink materials are empty: ${name}`);
      }
    }
  }

  return { ok: errors.length === 0, errors, latest };
}

export function main(argv = process.argv.slice(2)) {
  let releaseDir = null;
  let reportPath = null;
  let requireRelink = false;
  for (let index = 0; index < argv.length; index += 1) {
    switch (argv[index]) {
      case "--release-dir":
        releaseDir = argv[++index];
        break;
      case "--report":
        reportPath = argv[++index];
        break;
      case "--relink":
        requireRelink = true;
        break;
      default:
        throw new Error(`unknown argument: ${argv[index]}`);
    }
  }
  if (!releaseDir) {
    throw new Error("--release-dir is required");
  }
  const result = checkRelease({ releaseDir, reportPath, requireRelink });
  if (!result.ok) {
    console.error(`check-release failed:\n  ${result.errors.join("\n  ")}`);
    process.exit(1);
  }
  console.log(`release ${result.latest.version} contains all five platforms`);
}

const isDirectRun =
  process.argv[1] !== undefined &&
  path.resolve(process.argv[1]) === path.resolve(new URL(import.meta.url).pathname);

if (isDirectRun) {
  try {
    main();
  } catch (error) {
    console.error(`check-release failed: ${error.message}`);
    process.exit(1);
  }
}
