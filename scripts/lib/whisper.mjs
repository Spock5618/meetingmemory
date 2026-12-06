// Build the pinned whisper.cpp CLI as a static `externalBin`.
//
// The engine is built natively on each release runner, like ffmpeg. Sources
// are pinned by URL, size and SHA-256 in packaging/runtime-assets.json.

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  chmodSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  readFileSync,
  rmSync,
  statSync,
} from "node:fs";
import os from "node:os";
import path from "node:path";

import {
  fetchHttps,
  hostTarget,
  isSafeRelativePath,
  verifyFile,
  writeFileAtomic,
  writeJson,
} from "./runtime-assets.mjs";
import { findEmbeddedBuildPath } from "./ffmpeg.mjs";

function run(command, args, options = {}) {
  const result = spawnSync(command, args, { stdio: "inherit", ...options });
  if (result.error) {
    throw result.error;
  }
  if (result.status !== 0) {
    throw new Error(`${command} exited with status ${result.status}`);
  }
}

function sha256Buffer(buffer) {
  return createHash("sha256").update(buffer).digest("hex");
}

function validateSourceTree(archive) {
  const list = spawnSync("tar", ["-tzf", archive], {
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  if (list.status !== 0) {
    throw new Error("whisper.cpp source archive could not be listed");
  }
  for (const name of list.stdout.split(/\r?\n/).filter(Boolean)) {
    if (!isSafeRelativePath(name.replace(/\/$/, ""))) {
      throw new Error("whisper.cpp source archive contains an unsafe path");
    }
  }
}

export async function fetchWhisperSource({ root, manifest, check = false }) {
  const whisper = manifest.whisper;
  const cacheDir = path.join(root, ".cache", "runtime-assets");
  const archive = path.join(cacheDir, `whisper.cpp-${whisper.version}.tar.gz`);
  const expected = { sha256: whisper.sourceSha256, size: whisper.sourceSize };

  if (check) {
    const result = verifyFile(archive, expected);
    if (!result.ok) {
      throw new Error(`whisper.cpp source is not available: ${result.reason}`);
    }
    return archive;
  }

  if (verifyFile(archive, expected).ok) {
    return archive;
  }
  mkdirSync(cacheDir, { recursive: true });
  rmSync(archive, { force: true });
  const buffer = await fetchHttps(whisper.sourceUrl, { timeoutMs: 300_000 });
  if (buffer.length !== whisper.sourceSize || sha256Buffer(buffer) !== whisper.sourceSha256) {
    throw new Error("whisper.cpp source does not match the pinned size or SHA-256");
  }
  writeFileAtomic(archive, buffer);
  return archive;
}

function suffix() {
  return process.platform === "win32" ? ".exe" : "";
}

function binaryName(target) {
  return `meetingmemory-whisper-${target}${suffix()}`;
}

function binaryPath(root, target) {
  return path.join(root, "src-tauri", "binaries", binaryName(target));
}

function binariesExist(root, target) {
  try {
    return statSync(binaryPath(root, target)).isFile() && statSync(binaryPath(root, target)).size > 0;
  } catch {
    return false;
  }
}

function buildInfo(manifest, target) {
  return {
    version: manifest.whisper.version,
    target,
    license: manifest.whisper.license,
    sourceUrl: manifest.whisper.sourceUrl,
    sourceSha256: manifest.whisper.sourceSha256,
    build: manifest.whisper.build,
  };
}

function findCli(buildDir) {
  const names = process.platform === "win32" ? ["whisper-cli.exe"] : ["whisper-cli"];
  const roots = [
    path.join(buildDir, "bin"),
    path.join(buildDir, "bin", "Release"),
    path.join(buildDir, "Release", "bin"),
    path.join(buildDir, "examples", "cli"),
    path.join(buildDir, "examples", "cli", "Release"),
  ];
  for (const root of roots) {
    for (const name of names) {
      const candidate = path.join(root, name);
      if (existsSync(candidate)) {
        return candidate;
      }
    }
  }
  throw new Error("whisper.cpp build did not produce whisper-cli");
}

export async function buildWhisper({ root, manifest, target, check = false }) {
  if (!target) {
    target = hostTarget();
  }
  const expectedHost = hostTarget();
  if (target !== expectedHost) {
    throw new Error(`whisper.cpp must be built natively: target ${target} on ${expectedHost}`);
  }

  if (check) {
    if (!binariesExist(root, target)) {
      throw new Error(`whisper.cpp binary for ${target} is missing`);
    }
    return;
  }

  const archive = await fetchWhisperSource({ root, manifest, check });
  validateSourceTree(archive);

  const buildRoot = path.join(
    root,
    ".cache",
    "whisper-build",
    `${manifest.whisper.version}-${target}`,
  );
  const infoFile = path.join(buildRoot, "build-info.json");
  const expectedInfo = buildInfo(manifest, target);
  if (
    binariesExist(root, target) &&
    existsSync(infoFile) &&
    readFileSync(infoFile, "utf8") === `${JSON.stringify(expectedInfo, null, 2)}\n`
  ) {
    console.log(`whisper.cpp for ${target} is already built`);
    return;
  }

  rmSync(buildRoot, { recursive: true, force: true });
  mkdirSync(buildRoot, { recursive: true });
  run("tar", ["-xzf", archive, "-C", buildRoot]);
  const sourceDir = path.join(buildRoot, `whisper.cpp-${manifest.whisper.version}`);
  const buildDir = path.join(buildRoot, "build");
  const prefixMap =
    process.platform === "win32"
      ? `/pathmap:${sourceDir}=/whisper.cpp`
      : `-ffile-prefix-map=${sourceDir}=/whisper.cpp`;
  const flags = [
    ...manifest.whisper.build,
    `-DCMAKE_C_FLAGS=${prefixMap}`,
    `-DCMAKE_CXX_FLAGS=${prefixMap}`,
  ];
  if (process.platform === "win32") {
    // Avoid a separate VC++ redistributable dependency for the CLI.
    flags.push("-DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded");
  }
  const jobs = Math.max(1, Math.min(8, os.availableParallelism?.() ?? os.cpus().length));

  run("cmake", ["-S", sourceDir, "-B", buildDir, ...flags]);
  run("cmake", [
    "--build",
    buildDir,
    "--config",
    "Release",
    "--target",
    "whisper-cli",
    "--parallel",
    String(jobs),
  ]);

  const built = findCli(buildDir);
  const binaries = path.join(root, "src-tauri", "binaries");
  mkdirSync(binaries, { recursive: true });
  const destination = binaryPath(root, target);
  copyFileSync(built, destination);
  if (process.platform !== "win32") {
    chmodSync(destination, 0o755);
  }
  if (findEmbeddedBuildPath(root, [destination]).length > 0) {
    throw new Error("whisper.cpp binary embeds the local build path");
  }
  writeJson(infoFile, expectedInfo);
  console.log(`whisper.cpp ${manifest.whisper.version} -> binaries/${binaryName(target)}`);
}
