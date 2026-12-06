#!/usr/bin/env node
// Download and verify pinned runtime assets.
//
// Binary assets never live in git. This script downloads only from HTTPS URLs
// listed in packaging/runtime-assets.json, verifies size and SHA-256, extracts
// one member safely and writes the result atomically.

import path from "node:path";

import { buildFfmpeg } from "./lib/ffmpeg.mjs";
import { buildWhisper } from "./lib/whisper.mjs";
import {
  REPO_ROOT,
  assetPath,
  ensureFileFromBuffer,
  extractExpectedFile,
  fetchHttps,
  hostTarget,
  loadManifest,
  sha256Buffer,
  verifyFile,
} from "./lib/runtime-assets.mjs";
import { rmSync } from "node:fs";

function usage() {
  console.log(
    [
      "Usage: node scripts/fetch-runtime-assets.mjs [options]",
      "",
      "Options:",
      "  --target <triple>   target triple (default: host)",
      "  --only <list>       comma separated: models,ort,ffmpeg,whisper",
      "  --all-models        also fetch downloadable (not bundled) models",
      "  --check             verify outputs without downloading anything",
      "  --clean             remove caches and staged runtime assets",
      "  --manifest <path>   alternative manifest (tests)",
      "  --root <path>       repository root (tests)",
    ].join("\n"),
  );
}

export function parseArgs(argv) {
  const options = {
    target: null,
    only: null,
    allModels: false,
    check: false,
    clean: false,
    manifest: null,
    root: REPO_ROOT,
  };
  for (let index = 0; index < argv.length; index += 1) {
    const argument = argv[index];
    switch (argument) {
      case "--target":
        options.target = argv[++index];
        break;
      case "--only":
        options.only = argv[++index];
        break;
      case "--all-models":
        options.allModels = true;
        break;
      case "--check":
        options.check = true;
        break;
      case "--clean":
        options.clean = true;
        break;
      case "--manifest":
        options.manifest = argv[++index];
        break;
      case "--root":
        options.root = argv[++index];
        break;
      case "--help":
      case "-h":
        usage();
        process.exit(0);
        break;
      default:
        throw new Error(`unknown argument: ${argument}`);
    }
  }
  return options;
}

function selected(options) {
  if (!options.only) {
    return new Set(["models", "ort", "ffmpeg", "whisper"]);
  }
  const values = options.only.split(",").map((value) => value.trim());
  for (const value of values) {
    if (!["models", "ort", "ffmpeg", "whisper"].includes(value)) {
      throw new Error(`unknown asset group: ${value}`);
    }
  }
  return new Set(values);
}

function clean(root) {
  rmSync(path.join(root, ".cache", "runtime-assets"), { recursive: true, force: true });
  rmSync(path.join(root, ".cache", "ffmpeg-build"), { recursive: true, force: true });
  rmSync(path.join(root, ".cache", "whisper-build"), { recursive: true, force: true });
  rmSync(path.join(root, "src-tauri", "resources", "models"), { recursive: true, force: true });
  rmSync(path.join(root, "src-tauri", "resources", "ort"), { recursive: true, force: true });
  rmSync(path.join(root, "src-tauri", "resources", "ffmpeg-build-info.json"), { force: true });
  const binaries = path.join(root, "src-tauri", "binaries");
  for (const target of [
    "x86_64-pc-windows-msvc",
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
  ]) {
    for (const name of ["ffmpeg", "ffprobe", "meetingmemory-whisper"]) {
      rmSync(path.join(binaries, `${name}-${target}`), { force: true });
      rmSync(path.join(binaries, `${name}-${target}.exe`), { force: true });
    }
  }
}

async function ensureDownload(entry, cacheDir) {
  const fileName = path.basename(new URL(entry.url).pathname);
  const cache = path.join(cacheDir, fileName);
  const existing = verifyFile(cache, { sha256: entry.sha256, size: entry.size });
  if (existing.ok) {
    return cache;
  }
  rmSync(cache, { force: true });
  const buffer = await fetchHttps(entry.url, { timeoutMs: 300_000 });
  if (buffer.length !== entry.size || sha256Buffer(buffer) !== entry.sha256) {
    throw new Error("downloaded archive does not match the pinned size or SHA-256");
  }
  ensureFileFromBuffer(cache, buffer, entry);
  return cache;
}

async function fetchModel({ root, model, cacheDir, check }) {
  const destination = assetPath(root, `resources/models/${model.fileName}`, "resources/models/");
  if (check) {
    const result = verifyFile(destination, {
      sha256: model.fileSha256,
      size: model.fileSize,
    });
    if (!result.ok) {
      throw new Error(`model ${model.id} is not ready: ${result.reason}`);
    }
    return;
  }
  const archive = await ensureDownload(model, cacheDir);
  extractExpectedFile({
    archive,
    type: model.archive ?? "file",
    member: model.member,
    sha256: model.fileSha256,
    size: model.fileSize,
    destination,
  });
  console.log(`model ${model.id} -> resources/models/${model.fileName}`);
}

async function fetchOrt({ root, manifest, target, cacheDir, check }) {
  const entry = manifest.onnxruntime.targets[target];
  if (!entry) {
    throw new Error(`ONNX Runtime is not pinned for ${target}`);
  }
  const destination = assetPath(root, `resources/${entry.dest}`, "resources/ort/");
  if (check) {
    const result = verifyFile(destination, {
      sha256: entry.fileSha256,
      size: entry.fileSize,
    });
    if (!result.ok) {
      throw new Error(`ONNX Runtime is not ready for ${target}: ${result.reason}`);
    }
    return;
  }
  const archive = await ensureDownload(entry, cacheDir);
  extractExpectedFile({
    archive,
    type: entry.archive,
    member: entry.member,
    sha256: entry.fileSha256,
    size: entry.fileSize,
    destination,
  });
  console.log(`onnxruntime ${manifest.onnxruntime.version} -> resources/${entry.dest}`);
}

export async function main(argv = process.argv.slice(2)) {
  const options = parseArgs(argv);
  const manifest =
    options.manifest === null ? loadManifest() : loadManifest(options.manifest);
  const groups = selected(options);
  const target = options.target ?? hostTarget();
  const cacheDir = path.join(options.root, ".cache", "runtime-assets");

  if (options.clean) {
    clean(options.root);
    console.log("runtime assets cleaned");
    return;
  }

  if (groups.has("models")) {
    for (const model of manifest.models) {
      if (!model.bundled && !options.allModels) {
        continue;
      }
      await fetchModel({
        root: options.root,
        model,
        cacheDir,
        check: options.check,
      });
    }
  }

  if (groups.has("ort")) {
    await fetchOrt({
      root: options.root,
      manifest,
      target,
      cacheDir,
      check: options.check,
    });
  }

  if (groups.has("whisper")) {
    await buildWhisper({
      root: options.root,
      manifest,
      target,
      check: options.check,
    });
  }

  if (groups.has("ffmpeg")) {
    await buildFfmpeg({
      root: options.root,
      manifest,
      target,
      check: options.check,
    });
  }

  console.log(options.check ? "runtime assets verified" : "runtime assets downloaded");
}

const isDirectRun =
  process.argv[1] !== undefined &&
  path.resolve(process.argv[1]) === path.resolve(new URL(import.meta.url).pathname);

if (isDirectRun) {
  main().catch((error) => {
    console.error(`assets:fetch failed: ${error.message}`);
    process.exit(1);
  });
}
