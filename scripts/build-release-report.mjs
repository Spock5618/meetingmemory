#!/usr/bin/env node
// Build the release report consumed by render-packaging from real assets.

import { readdirSync, statSync } from "node:fs";
import path from "node:path";

import { sha256File, writeJson } from "./lib/runtime-assets.mjs";

const REPOSITORY = "Spock5618/meetingmemory";

function pick(files, predicate, label) {
  const matches = files.filter(predicate);
  if (matches.length !== 1) {
    throw new Error(`expected exactly one ${label} asset, found ${matches.length}`);
  }
  return matches[0];
}

export function buildReleaseReport({
  releaseDir,
  version,
  releaseDate,
  repository = REPOSITORY,
}) {
  if (!/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/.test(version)) {
    throw new Error("version must be SemVer without a leading v");
  }
  const files = readdirSync(releaseDir)
    .filter((name) => statSync(path.join(releaseDir, name)).isFile())
    .filter((name) => !name.endsWith(".sig"))
    .filter((name) => name !== "latest.json");
  const windows = pick(
    files,
    (name) => /\.exe$/i.test(name) && /setup/i.test(name),
    "Windows NSIS",
  );
  const arm = pick(
    files,
    (name) => /\.dmg$/i.test(name) && /aarch64|arm64/i.test(name),
    "macOS arm64 dmg",
  );
  const intel = pick(
    files,
    (name) => /\.dmg$/i.test(name) && /x64|x86_64/i.test(name) && !/aarch64|arm64/i.test(name),
    "macOS x64 dmg",
  );
  const artifact = (name) => ({
    name,
    url: `https://github.com/${repository}/releases/download/v${version}/${encodeURIComponent(name)}`,
    sha256: sha256File(path.join(releaseDir, name)),
  });
  return {
    version,
    releaseDate,
    artifacts: {
      "windows-x86_64": artifact(windows),
      "darwin-aarch64": artifact(arm),
      "darwin-x86_64": artifact(intel),
    },
  };
}

export function main(argv = process.argv.slice(2)) {
  let releaseDir = null;
  let version = null;
  let releaseDate = new Date().toISOString().slice(0, 10);
  let out = null;
  for (let index = 0; index < argv.length; index += 1) {
    switch (argv[index]) {
      case "--release-dir":
        releaseDir = argv[++index];
        break;
      case "--version":
        version = argv[++index];
        break;
      case "--date":
        releaseDate = argv[++index];
        break;
      case "--out":
        out = argv[++index];
        break;
      default:
        throw new Error(`unknown argument: ${argv[index]}`);
    }
  }
  if (!releaseDir || !version || !out) {
    throw new Error("--release-dir, --version and --out are required");
  }
  const report = buildReleaseReport({ releaseDir, version, releaseDate });
  writeJson(out, report);
  console.log(`release report written for ${version}`);
}

const isDirectRun =
  process.argv[1] !== undefined &&
  path.resolve(process.argv[1]) === path.resolve(new URL(import.meta.url).pathname);

if (isDirectRun) {
  try {
    main();
  } catch (error) {
    console.error(`build-release-report failed: ${error.message}`);
    process.exit(1);
  }
}
