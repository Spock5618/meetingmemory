#!/usr/bin/env node
// Thin CLI wrapper around the pinned LGPL ffmpeg build.

import path from "node:path";

import { buildFfmpeg } from "./lib/ffmpeg.mjs";
import { REPO_ROOT, hostTarget, loadManifest } from "./lib/runtime-assets.mjs";

export async function main(argv = process.argv.slice(2)) {
  let target = hostTarget();
  let check = false;
  for (let index = 0; index < argv.length; index += 1) {
    switch (argv[index]) {
      case "--target":
        target = argv[++index];
        break;
      case "--check":
        check = true;
        break;
      default:
        throw new Error(`unknown argument: ${argv[index]}`);
    }
  }
  const manifest = loadManifest();
  await buildFfmpeg({ root: REPO_ROOT, manifest, target, check });
  console.log(check ? `ffmpeg verified for ${target}` : `ffmpeg built for ${target}`);
}

const isDirectRun =
  process.argv[1] !== undefined &&
  path.resolve(process.argv[1]) === path.resolve(new URL(import.meta.url).pathname);

if (isDirectRun) {
  main().catch((error) => {
    console.error(`build-ffmpeg failed: ${error.message}`);
    process.exit(1);
  });
}
