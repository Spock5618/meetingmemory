#!/usr/bin/env node
// Validate the pinned runtime-assets manifest and any files already staged.
//
// This script never downloads anything. It is used by `npm run assets:verify`
// and by CI before a release build.

import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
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

const CARGO_ORT_ENTRY = /^\s*ort\s*=\s*\{([^}]*)\}/m;
const CARGO_FEATURES = /features\s*=\s*\[([^\]]*)\]/;
const CARGO_API_FEATURE = /"api-(\d+)"/;
const SEMVER = /^(\d+)\.(\d+)\.(\d+)$/;

// Read the `api-NN` feature from the `ort` dependency in `Cargo.toml`.
export function parseCrateApiFeature(cargoToml) {
  const entry = cargoToml.match(CARGO_ORT_ENTRY);
  if (!entry) {
    return null;
  }
  const features = entry[1].match(CARGO_FEATURES);
  if (!features) {
    return null;
  }
  const api = features[1].match(CARGO_API_FEATURE);
  return api ? Number(api[1]) : null;
}

// The pinned ONNX Runtime library and the `ort` crate feature are compiled
// against the same API version: `api-23` only accepts a 1.23 runtime, and a
// 1.23 runtime rejects sessions built by an older `api-*` feature. A mismatch
// here is a model load failure at runtime, so it is checked before shipping.
export function validateOrtCompatibility(manifest, cargoToml) {
  const errors = [];
  const ort = manifest?.onnxruntime;
  if (!ort || typeof ort !== "object") {
    return errors;
  }
  const apiVersion = ort.apiVersion;
  const feature = parseCrateApiFeature(cargoToml);
  if (feature === null) {
    errors.push(
      "src-tauri/Cargo.toml: could not find `api-NN` in the `ort` dependency features; " +
        "the crate feature must match onnxruntime.apiVersion",
    );
  } else if (feature !== apiVersion) {
    errors.push(
      `ONNX Runtime apiVersion ${apiVersion} does not match the "api-${feature}" feature ` +
        "of the `ort` crate in src-tauri/Cargo.toml: the runtime library and the crate " +
        "feature must use the same API version (update both together)",
    );
  }

  const version = SEMVER.exec(String(ort.version ?? ""));
  if (!version) {
    errors.push(
      `onnxruntime.version "${ort.version}" is not SemVer; cannot map it to an ONNX API version`,
    );
  } else {
    const major = Number(version[1]);
    const minor = Number(version[2]);
    // ONNX Runtime convention: 1.23.2 exposes API 23, 1.22.0 exposes API 22.
    const expected = major === 1 ? minor : major * 100 + minor;
    if (expected !== apiVersion) {
      errors.push(
        `ONNX Runtime ${ort.version} maps to API ${expected}, but onnxruntime.apiVersion is ` +
          `${apiVersion}: the pinned runtime and the \`ort\` crate feature must match ` +
          "(a mismatched runtime fails with `graph_optimization_level is not valid`)",
      );
    }
  }
  return errors;
}

export function verifyRuntimeAssets({
  root = REPO_ROOT,
  manifestPath = path.join(root, "packaging", "runtime-assets.json"),
  cargoPath = path.join(root, "src-tauri", "Cargo.toml"),
  host = null,
} = {}) {
  const errors = [];
  const manifest = loadManifest(manifestPath);
  let cargoToml = "";
  try {
    cargoToml = readFileSync(cargoPath, "utf8");
  } catch {
    errors.push(`could not read ${path.relative(root, cargoPath)} to check the \`ort\` feature`);
  }
  if (cargoToml) {
    errors.push(...validateOrtCompatibility(manifest, cargoToml));
  }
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
    // The staged library must match the host target exactly. Several targets
    // share a destination name (for example libonnxruntime.so on x64 and arm64
    // Linux, libonnxruntime.dylib on both macOS architectures), so accepting
    // any target with the same `dest` would let a library for another CPU
    // architecture pass verification.
    const target = host ?? hostTarget();
    const hostEntry = manifest.onnxruntime.targets[target];
    if (hostEntry) {
      const file = assetPath(root, `resources/${hostEntry.dest}`, "resources/ort/");
      const result = verifyFile(file, {
        sha256: hostEntry.fileSha256,
        size: hostEntry.fileSize,
      });
      if (result.reason !== "missing" && !result.ok) {
        errors.push(`staged ONNX Runtime ${target}: ${result.reason}`);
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
