#!/usr/bin/env node
// Package the static libraries, headers, object files and build configuration
// needed to relink the bundled LGPL ffmpeg/ffprobe pair.

import path from "node:path";

import { stageRelinkMaterials } from "./lib/ffmpeg-relink.mjs";
import { REPO_ROOT, hostTarget, loadManifest } from "./lib/runtime-assets.mjs";

export async function main(argv = process.argv.slice(2)) {
  let target = hostTarget();
  let outDir = path.join(REPO_ROOT, "dist", "ffmpeg-relink");
  for (let index = 0; index < argv.length; index += 1) {
    switch (argv[index]) {
      case "--target":
        target = argv[++index];
        break;
      case "--out":
        outDir = path.resolve(argv[++index]);
        break;
      default:
        throw new Error(`unknown argument: ${argv[index]}`);
    }
  }
  const manifest = loadManifest();
  const result = stageRelinkMaterials({
    root: REPO_ROOT,
    manifest,
    target,
    outDir,
  });
  console.log(
    `ffmpeg relink materials: ${path.relative(REPO_ROOT, result.archive)} ` +
      `(${result.files} files, ${(result.size / (1024 * 1024)).toFixed(1)} MiB)`,
  );
}

const isDirectRun =
  process.argv[1] !== undefined &&
  path.resolve(process.argv[1]) === path.resolve(new URL(import.meta.url).pathname);

if (isDirectRun) {
  main().catch((error) => {
    console.error(`package-ffmpeg-relink failed: ${error.message}`);
    process.exit(1);
  });
}
