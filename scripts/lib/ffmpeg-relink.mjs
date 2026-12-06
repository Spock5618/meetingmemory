// Collect the LGPL relink materials for the bundled ffmpeg/ffprobe pair.
//
// LGPL-2.1-or-later requires that a user who received the binaries can
// relink them against a modified version of the library. The pinned source
// tarball alone is a valid source offer, but the release also publishes the
// static libraries, headers, ffmpeg/ffprobe object files and the exact build
// configuration for each target. Everything is copied out of the local build
// cache; nothing is committed to git.

import { spawnSync } from "node:child_process";
import {
  cpSync,
  existsSync,
  mkdirSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import path from "node:path";

import { localPathNeedles } from "./ffmpeg.mjs";

function list(dir, predicate) {
  if (!existsSync(dir)) {
    return [];
  }
  return readdirSync(dir)
    .filter((name) => predicate(name))
    .sort();
}

export function relinkBuildRoot({ root, manifest, target }) {
  return path.join(
    root,
    ".cache",
    "ffmpeg-build",
    `${manifest.ffmpeg.version}-${target}`,
  );
}

// Validate the build cache and describe what will be packaged. Throws with a
// short list of missing groups instead of copying a partial bundle.
export function planRelinkMaterials({ root, manifest, target }) {
  const version = manifest.ffmpeg.version;
  const buildRoot = relinkBuildRoot({ root, manifest, target });
  const installRoot = path.join(buildRoot, "install", "usr");
  const libDir = path.join(installRoot, "lib");
  const includeDir = path.join(installRoot, "include");
  const sourceDir = path.join(buildRoot, `ffmpeg-${version}`);
  const fftoolsDir = path.join(sourceDir, "fftools");
  const configDir = path.join(sourceDir, "ffbuild");

  const libs = list(libDir, (name) => name.endsWith(".a"));
  const objects = list(fftoolsDir, (name) => name.endsWith(".o"));
  const configMak = path.join(configDir, "config.mak");
  const configHeader = path.join(sourceDir, "config.h");
  const configFiles = [
    configMak,
    configHeader,
    path.join(sourceDir, "config_components.h"),
  ].filter((file) => existsSync(file));

  const missing = [];
  if (libs.length === 0) {
    missing.push("static libraries (install/usr/lib/*.a)");
  }
  if (!existsSync(includeDir)) {
    missing.push("installed headers (install/usr/include)");
  }
  if (!objects.some((name) => name.startsWith("ffmpeg"))) {
    missing.push("ffmpeg object files (fftools/*.o)");
  }
  if (!objects.some((name) => name.startsWith("ffprobe"))) {
    missing.push("ffprobe object files (fftools/*.o)");
  }
  if (!existsSync(configMak) || !existsSync(configHeader)) {
    missing.push("build configuration (ffbuild/config.mak, config.h)");
  }
  if (missing.length > 0) {
    throw new Error(
      `ffmpeg relink materials for ${target} are incomplete: ${missing.join(", ")}; ` +
        "run assets:fetch -- --only ffmpeg first",
    );
  }

  return {
    version,
    target,
    buildRoot,
    installRoot,
    libDir,
    includeDir,
    sourceDir,
    fftoolsDir,
    libs,
    objects,
    configFiles,
  };
}

// Returns files whose bytes contain a local build path. Used as a guard so a
// changed prefix or toolchain cannot silently ship the maintainer's home
// directory inside the release.
export function findEmbeddedPath(directory, needles) {
  const patterns = [...new Set(needles)].map((value) => Buffer.from(value));
  const leaks = [];
  const walk = (current) => {
    for (const entry of readdirSync(current, { withFileTypes: true })) {
      const full = path.join(current, entry.name);
      if (entry.isDirectory()) {
        walk(full);
      } else if (entry.isFile()) {
        const data = readFileSync(full);
        if (patterns.some((pattern) => data.includes(pattern))) {
          leaks.push(full);
        }
      }
    }
  };
  walk(directory);
  return leaks;
}

function readme({ manifest, plan }) {
  return [
    `ffmpeg ${plan.version} relink materials for ${plan.target}`,
    "",
    "These files were produced by the official MeetingMemory build for this",
    "target. They are provided to satisfy LGPL-2.1-or-later section 6: a user",
    "may modify the library and relink ffmpeg/ffprobe without replacing the",
    "rest of the application.",
    "",
    "Contents:",
    "  lib/*.a        static libraries (libav*, libsw*)",
    "  include/       installed public headers",
    "  fftools/*.o    ffmpeg/ffprobe front-end object files",
    "  config/        config.mak, config.h and config_components.h",
    "",
    "Source offer:",
    `  ${manifest.ffmpeg.sourceUrl}`,
    `  SHA-256 ${manifest.ffmpeg.sourceSha256}`,
    `  configure: --prefix=/usr ${manifest.ffmpeg.configure.join(" ")}`,
    "",
    "Relink outline (run from this directory):",
    "  $CC -o ffmpeg fftools/ffmpeg*.o fftools/cmdutils.o fftools/opt_common.o \\",
    "      lib/libavdevice.a lib/libavfilter.a lib/libavformat.a \\",
    "      lib/libavcodec.a lib/libswresample.a lib/libswscale.a \\",
    "      lib/libavutil.a -lm -lpthread",
    "  $CC -o ffprobe fftools/ffprobe.o fftools/cmdutils.o fftools/opt_common.o \\",
    "      lib/libavformat.a lib/libavcodec.a lib/libswresample.a \\",
    "      lib/libavutil.a -lm -lpthread",
    "",
    "Add the flags from config/config.mak when the platform needs them.",
    "The build is native: Windows uses MSYS2/MINGW64, Linux and macOS use the",
    "system C compiler. No local build path is embedded in these files.",
    "",
    "The matching sources and build instructions are in the project",
    "repository: scripts/lib/ffmpeg.mjs and packaging/runtime-assets.json.",
    "",
  ].join("\n");
}

export function stageRelinkMaterials({
  root,
  manifest,
  target,
  outDir,
  run = (args) => spawnSync("tar", args, { stdio: "inherit" }),
}) {
  const plan = planRelinkMaterials({ root, manifest, target });
  const name = `ffmpeg-${plan.version}-${target}-relink`;
  const staging = path.join(outDir, name);
  rmSync(staging, { recursive: true, force: true });
  mkdirSync(staging, { recursive: true });

  mkdirSync(path.join(staging, "lib"));
  for (const lib of plan.libs) {
    cpSync(path.join(plan.libDir, lib), path.join(staging, "lib", lib));
  }

  cpSync(plan.includeDir, path.join(staging, "include"), { recursive: true });

  mkdirSync(path.join(staging, "fftools"));
  for (const object of plan.objects) {
    cpSync(path.join(plan.fftoolsDir, object), path.join(staging, "fftools", object));
  }

  mkdirSync(path.join(staging, "config"));
  for (const file of plan.configFiles) {
    cpSync(file, path.join(staging, "config", path.basename(file)));
  }

  writeFileSync(path.join(staging, "README.txt"), readme({ manifest, plan }));

  const leaks = findEmbeddedPath(staging, localPathNeedles(root));
  if (leaks.length > 0) {
    rmSync(staging, { recursive: true, force: true });
    throw new Error(
      `ffmpeg relink materials embed the local build path (${leaks.length} file(s))`,
    );
  }

  const archive = path.join(outDir, `${name}.tar.gz`);
  rmSync(archive, { force: true });
  const result = run(["-czf", archive, "-C", staging, "."]);
  if (result.error) {
    throw result.error;
  }
  if (result.status !== 0) {
    throw new Error(`tar exited with status ${result.status}`);
  }
  rmSync(staging, { recursive: true, force: true });

  return {
    archive,
    fileName: path.basename(archive),
    files: plan.libs.length + plan.objects.length + plan.configFiles.length,
    size: statSync(archive).size,
  };
}
