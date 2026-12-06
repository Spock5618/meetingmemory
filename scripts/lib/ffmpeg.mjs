// Build a static LGPL ffmpeg/ffprobe pair from the pinned source tarball.
//
// GPL and nonfree components are disabled in the manifest. The build is
// native to the runner: Windows uses the MSYS2 bash toolchain, Linux and
// macOS use the system compiler. Outputs are named with the target triple so
// Tauri can use them as `externalBin`.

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
  writeJson,
  writeFileAtomic,
} from "./runtime-assets.mjs";

function run(command, args, options = {}) {
  const result = spawnSync(command, args, {
    stdio: "inherit",
    ...options,
  });
  if (result.error) {
    throw result.error;
  }
  if (result.status !== 0) {
    throw new Error(`${command} exited with status ${result.status}`);
  }
}

function posixPath(value) {
  return value.split(path.sep).join("/");
}

function validateSourceTree(archive) {
  const list = spawnSync("tar", ["-tJf", archive], {
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  if (list.status !== 0) {
    throw new Error("ffmpeg source archive could not be listed");
  }
  for (const name of list.stdout.split(/\r?\n/).filter(Boolean)) {
    if (!isSafeRelativePath(name.replace(/\/$/, ""))) {
      throw new Error("ffmpeg source archive contains an unsafe path");
    }
  }
}

export async function fetchFfmpegSource({ root, manifest, check = false }) {
  const ffmpeg = manifest.ffmpeg;
  const cacheDir = path.join(root, ".cache", "runtime-assets");
  mkdirSync(cacheDir, { recursive: true });
  const archive = path.join(cacheDir, `ffmpeg-${ffmpeg.version}.tar.xz`);

  if (check) {
    const result = verifyFile(archive, {
      sha256: ffmpeg.sourceSha256,
      size: ffmpeg.sourceSize,
    });
    if (!result.ok) {
      throw new Error(`ffmpeg source is not available: ${result.reason}`);
    }
    return archive;
  }

  const result = verifyFile(archive, {
    sha256: ffmpeg.sourceSha256,
    size: ffmpeg.sourceSize,
  });
  if (result.ok) {
    return archive;
  }
  rmSync(archive, { force: true });
  const buffer = await fetchHttps(ffmpeg.sourceUrl, { timeoutMs: 300_000 });
  if (buffer.length !== ffmpeg.sourceSize || sha256FileBuffer(buffer) !== ffmpeg.sourceSha256) {
    throw new Error("ffmpeg source does not match the pinned size or SHA-256");
  }
  writeFileAtomic(archive, buffer);
  return archive;
}

function sha256FileBuffer(buffer) {
  return createHash("sha256").update(buffer).digest("hex");
}

// A neutral prefix keeps the local build directory out of the compiled
// `configuration` and datadir strings. `make install` still writes into the
// build cache through DESTDIR, so nothing is installed system-wide.
export const FFMPEG_INSTALL_PREFIX = "/usr";

function buildInfo(manifest, target) {
  return {
    version: manifest.ffmpeg.version,
    target,
    license: manifest.ffmpeg.license,
    sourceUrl: manifest.ffmpeg.sourceUrl,
    sourceSha256: manifest.ffmpeg.sourceSha256,
    installPrefix: FFMPEG_INSTALL_PREFIX,
    configure: manifest.ffmpeg.configure,
  };
}

function binaryNames(target) {
  const suffix = process.platform === "win32" ? ".exe" : "";
  return [
    `ffmpeg-${target}${suffix}`,
    `ffprobe-${target}${suffix}`,
    `meetingmemory-ffmpeg-${target}${suffix}`,
    `meetingmemory-ffprobe-${target}${suffix}`,
  ];
}

function binariesExist(root, target) {
  const binaries = path.join(root, "src-tauri", "binaries");
  return binaryNames(target).every((name) => {
    const file = path.join(binaries, name);
    try {
      return statSync(file).isFile() && statSync(file).size > 0;
    } catch {
      return false;
    }
  });
}

// Build with a neutral --prefix; otherwise ffmpeg compiles the staging path
// into its version banner, datadir and ffbuild/config.mak. This is both a
// privacy leak (user name in the path) and a reproducibility problem.
export function localPathNeedles(root) {
  const resolved = path.resolve(root);
  const needles = [resolved, posixPath(resolved)];
  const drive = /^([A-Za-z]):\/(.*)$/.exec(posixPath(resolved));
  if (drive) {
    needles.push(`/${drive[1].toLowerCase()}/${drive[2]}`);
  }
  return [...new Set(needles)];
}

export function findEmbeddedBuildPath(root, files) {
  const needles = localPathNeedles(root).map((value) => Buffer.from(value));
  const leaks = [];
  for (const file of files) {
    const data = readFileSync(file);
    if (needles.some((needle) => data.includes(needle))) {
      leaks.push(file);
    }
  }
  return leaks;
}

function assertNoEmbeddedBuildPath(root, files) {
  const leaks = findEmbeddedBuildPath(root, files);
  if (leaks.length > 0) {
    throw new Error(
      `ffmpeg output embeds the local build path (${leaks.length} file(s)); ` +
        "check the install prefix and relink materials",
    );
  }
}

export async function buildFfmpeg({ root, manifest, target, check = false }) {
  if (!target) {
    target = hostTarget();
  }
  const expectedHost = hostTarget();
  if (target !== expectedHost) {
    throw new Error(`ffmpeg must be built natively: target ${target} on ${expectedHost}`);
  }

  if (check) {
    if (!binariesExist(root, target)) {
      throw new Error(`ffmpeg binaries for ${target} are missing`);
    }
    const binaries = path.join(root, "src-tauri", "binaries");
    assertNoEmbeddedBuildPath(
      root,
      binaryNames(target)
        .filter((name) => name.startsWith("meetingmemory-"))
        .map((name) => path.join(binaries, name)),
    );
    return;
  }

  const archive = await fetchFfmpegSource({ root, manifest, check });
  validateSourceTree(archive);

  const buildRoot = path.join(root, ".cache", "ffmpeg-build", `${manifest.ffmpeg.version}-${target}`);
  const sourceDir = path.join(buildRoot, `ffmpeg-${manifest.ffmpeg.version}`);
  const infoFile = path.join(buildRoot, "build-info.json");
  const expectedInfo = buildInfo(manifest, target);

  if (
    binariesExist(root, target) &&
    existsSync(infoFile) &&
    readFileSync(infoFile, "utf8") === `${JSON.stringify(expectedInfo, null, 2)}\n`
  ) {
    console.log(`ffmpeg for ${target} is already built`);
    return;
  }

  rmSync(buildRoot, { recursive: true, force: true });
  mkdirSync(buildRoot, { recursive: true });

  if (process.platform === "win32") {
    run("bash", [
      "-lc",
      `tar -xJf "${posixPath(archive)}" -C "${posixPath(buildRoot)}"`,
    ]);
  } else {
    run("tar", ["-xJf", archive, "-C", buildRoot]);
  }

  const jobs = Math.max(1, Math.min(4, os.availableParallelism?.() ?? os.cpus().length));
  const installRoot = path.join(buildRoot, "install");
  const destdir = posixPath(installRoot);
  const configureArgs = [
    `--prefix=${FFMPEG_INSTALL_PREFIX}`,
    ...manifest.ffmpeg.configure,
  ].join(" ");
  const command =
    `cd "${posixPath(sourceDir)}" && ./configure ${configureArgs} && ` +
    `make -j${jobs} && make install DESTDIR="${destdir}"`;

  if (process.platform === "win32") {
    run("bash", ["-lc", command]);
  } else {
    run("sh", ["-c", command]);
  }

  const installed = path.join(installRoot, "usr", "bin");
  const binaries = path.join(root, "src-tauri", "binaries");
  mkdirSync(binaries, { recursive: true });
  const suffix = process.platform === "win32" ? ".exe" : "";
  const destinations = [];
  for (const name of ["ffmpeg", "ffprobe"]) {
    const source = path.join(installed, `${name}${suffix}`);
    if (!existsSync(source)) {
      throw new Error(`ffmpeg build did not produce ${name}`);
    }
    for (const prefix of [name, `meetingmemory-${name}`]) {
      const destination = path.join(binaries, `${prefix}-${target}${suffix}`);
      copyFileSync(source, destination);
      if (process.platform !== "win32") {
        chmodSync(destination, 0o755);
      }
      destinations.push(destination);
    }
  }
  assertNoEmbeddedBuildPath(root, destinations);

  writeJson(infoFile, expectedInfo);
  const resources = path.join(root, "src-tauri", "resources");
  mkdirSync(resources, { recursive: true });
  writeJson(path.join(resources, "ffmpeg-build-info.json"), expectedInfo);
}
