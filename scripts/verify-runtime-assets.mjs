#!/usr/bin/env node
// Validate the pinned runtime-assets manifest and any files already staged.
//
// This script never downloads anything. It is used by `npm run assets:verify`
// and by CI before a release build.

import { spawnSync } from "node:child_process";
import path from "node:path";

import {
  REPO_ROOT,
  assetPath,
  hostTarget,
  loadManifest,
  validateManifest,
  verifyFile,
} from "./lib/runtime-assets.mjs";

const FORBIDDEN_TRACKED = /\.(onnx|bin|dll|dylib|so|exe|appimage|dmg|deb|rpm|zip|tar|tgz|bz2|xz|gz)$/i;

export function verifyRuntimeAssets({
  root = REPO_ROOT,
  manifestPath = path.join(root, "packaging", "runtime-assets.json"),
} = {}) {
  const errors = [];
  const manifest = loadManifest(manifestPath);
  const validation = validateManifest(manifest);
  errors.push(...validation.errors);

  if (validation.ok) {
    for (const model of manifest.models) {
      const file = assetPath(root, `resources/models/${model.fileName}`, "resources/models/");
      const result = verifyFile(file, {
        sha256: model.fileSha256,
        size: model.fileSize,
      });
      if (result.reason !== "missing" && !result.ok) {
        errors.push(`staged model ${model.id}: ${result.reason}`);
      }
    }
    // Targets share a destination name (for example libonnxruntime.so on
    // x64 and arm64 Linux), so accept the staged file when it matches any
    // target that uses the same destination.
    const host = hostTarget();
    const entries = Object.entries(manifest.onnxruntime.targets);
    const hostEntry = manifest.onnxruntime.targets[host];
    if (hostEntry) {
      const file = assetPath(root, `resources/${hostEntry.dest}`, "resources/ort/");
      const candidates = entries.filter(([, entry]) => entry.dest === hostEntry.dest);
      const present = candidates.some(
        ([, entry]) =>
          verifyFile(file, { sha256: entry.fileSha256, size: entry.fileSize }).ok,
      );
      const missing = verifyFile(file, { sha256: hostEntry.fileSha256 }).reason === "missing";
      if (!present && !missing) {
        errors.push(`staged ONNX Runtime ${host}: does not match any pinned target`);
      }
    }
  }

  const tracked = spawnSync("git", ["ls-files"], {
    cwd: root,
    encoding: "utf8",
  });
  if (tracked.status === 0) {
    for (const file of tracked.stdout.split(/\r?\n/).filter(Boolean)) {
      if (FORBIDDEN_TRACKED.test(file)) {
        errors.push(`runtime binary is tracked by git: ${file}`);
      }
    }
  }

  return { ok: errors.length === 0, errors, manifest };
}

export function main(argv = process.argv.slice(2)) {
  let root = REPO_ROOT;
  let manifestPath = null;
  for (let index = 0; index < argv.length; index += 1) {
    switch (argv[index]) {
      case "--root":
        root = argv[++index];
        break;
      case "--manifest":
        manifestPath = argv[++index];
        break;
      default:
        console.error(`assets:verify failed: unknown argument ${argv[index]}`);
        process.exit(1);
    }
  }
  const result = verifyRuntimeAssets({
    root,
    manifestPath: manifestPath ?? path.join(root, "packaging", "runtime-assets.json"),
  });
  if (!result.ok) {
    console.error(`assets:verify failed:\n  ${result.errors.join("\n  ")}`);
    process.exit(1);
  }
  console.log(
    `runtime assets: ${result.manifest.models.length} diarization models, ` +
      `${result.manifest.asrModels.length} ASR models, ` +
      `${Object.keys(result.manifest.onnxruntime.targets).length} ONNX Runtime targets, ` +
      `whisper ${result.manifest.whisper.version}, ffmpeg ${result.manifest.ffmpeg.version}`,
  );
}

const isDirectRun =
  process.argv[1] !== undefined &&
  path.resolve(process.argv[1]) === path.resolve(new URL(import.meta.url).pathname);

if (isDirectRun) {
  main();
}
