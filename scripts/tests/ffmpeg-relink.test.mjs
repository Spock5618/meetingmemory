import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";

import { describe, expect, it } from "vitest";

import {
  findEmbeddedPath,
  planRelinkMaterials,
  stageRelinkMaterials,
} from "../lib/ffmpeg-relink.mjs";

const MANIFEST = {
  ffmpeg: {
    version: "7.1.1",
    sourceUrl: "https://ffmpeg.org/releases/ffmpeg-7.1.1.tar.xz",
    sourceSha256: "f".repeat(64),
    configure: ["--disable-gpl", "--disable-network"],
  },
};

const TARGET = "x86_64-unknown-linux-gnu";

function fixture() {
  const root = mkdtempSync(path.join(os.tmpdir(), "mm-relink-"));
  const buildRoot = path.join(root, ".cache", "ffmpeg-build", `7.1.1-${TARGET}`);
  mkdirSync(path.join(buildRoot, "install", "usr", "lib"), { recursive: true });
  mkdirSync(path.join(buildRoot, "install", "usr", "include", "libavutil"), {
    recursive: true,
  });
  mkdirSync(path.join(buildRoot, "ffmpeg-7.1.1", "fftools"), { recursive: true });
  mkdirSync(path.join(buildRoot, "ffmpeg-7.1.1", "ffbuild"), { recursive: true });
  writeFileSync(path.join(buildRoot, "install", "usr", "lib", "libavutil.a"), "lib");
  writeFileSync(
    path.join(buildRoot, "install", "usr", "include", "libavutil", "avutil.h"),
    "#pragma once",
  );
  writeFileSync(path.join(buildRoot, "ffmpeg-7.1.1", "fftools", "ffmpeg.o"), "obj");
  writeFileSync(path.join(buildRoot, "ffmpeg-7.1.1", "fftools", "ffprobe.o"), "obj");
  writeFileSync(path.join(buildRoot, "ffmpeg-7.1.1", "ffbuild", "config.mak"), "prefix=/usr");
  writeFileSync(path.join(buildRoot, "ffmpeg-7.1.1", "config.h"), "#define X 1");
  return root;
}

describe("ffmpeg relink materials", () => {
  it("reports incomplete build cache instead of a partial bundle", () => {
    const root = mkdtempSync(path.join(os.tmpdir(), "mm-relink-empty-"));
    expect(() => planRelinkMaterials({ root, manifest: MANIFEST, target: TARGET })).toThrow(
      /incomplete/,
    );
    rmSync(root, { recursive: true, force: true });
  });

  it("plans libraries, headers, object files and build config", () => {
    const root = fixture();
    const plan = planRelinkMaterials({ root, manifest: MANIFEST, target: TARGET });
    expect(plan.libs).toEqual(["libavutil.a"]);
    expect(plan.objects).toEqual(["ffmpeg.o", "ffprobe.o"]);
    expect(plan.configFiles.map((file) => path.basename(file)).sort()).toEqual([
      "config.h",
      "config.mak",
    ]);
    rmSync(root, { recursive: true, force: true });
  });

  it("detects an embedded local path in staged files", () => {
    const root = fixture();
    const leak = path.join(root, "leak.txt");
    writeFileSync(leak, `built in ${root}`);
    expect(findEmbeddedPath(root, [root])).toEqual([leak]);
    expect(findEmbeddedPath(root, ["/somewhere/else"])).toEqual([]);
    rmSync(root, { recursive: true, force: true });
  });

  it("stages the bundle with a neutral README and removes the staging tree", () => {
    const root = fixture();
    const outDir = path.join(root, "dist");
    const calls = [];
    const run = (args) => {
      calls.push(args);
      writeFileSync(args[1], "archive");
      return { status: 0 };
    };

    const result = stageRelinkMaterials({
      root,
      manifest: MANIFEST,
      target: TARGET,
      outDir,
      run,
    });

    expect(result.fileName).toBe(`ffmpeg-7.1.1-${TARGET}-relink.tar.gz`);
    expect(calls).toHaveLength(1);
    expect(calls[0][0]).toBe("-czf");
    expect(existsSync(result.archive)).toBe(true);
    expect(existsSync(path.join(outDir, `ffmpeg-7.1.1-${TARGET}-relink`))).toBe(false);
    rmSync(root, { recursive: true, force: true });
  });
});
