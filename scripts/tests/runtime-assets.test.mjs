import { mkdtempSync, readFileSync, writeFileSync, mkdirSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawnSync } from "node:child_process";

import { describe, expect, it } from "vitest";

import {
  assetPath,
  extractExpectedFile,
  isSafeFileName,
  isSafeRelativePath,
  loadManifest,
  readArchiveMember,
  REPO_ROOT,
  sha256Buffer,
  validateManifest,
} from "../lib/runtime-assets.mjs";
import {
  parseCrateApiFeature,
  validateOrtCompatibility,
} from "../verify-runtime-assets.mjs";

const manifest = loadManifest();

function clone() {
  return JSON.parse(JSON.stringify(manifest));
}

describe("runtime asset manifest", () => {
  it("accepts the pinned manifest", () => {
    const result = validateManifest(manifest);
    expect(result.errors).toEqual([]);
    expect(result.ok).toBe(true);
  });

  it("rejects duplicate model ids and file names", () => {
    const value = clone();
    value.models.push({ ...value.models[0] });
    const result = validateManifest(value);
    expect(result.ok).toBe(false);
    expect(result.errors.join("\n")).toMatch(/duplicates/);
  });

  it("rejects bad hashes, insecure URLs and missing licenses", () => {
    const value = clone();
    value.models[0].sha256 = "abc";
    value.models[1].url = "http://example.test/model.onnx";
    delete value.models[2].license;
    const result = validateManifest(value);
    const text = result.errors.join("\n");
    expect(text).toMatch(/sha256/);
    expect(text).toMatch(/HTTPS/);
    expect(text).toMatch(/license/);
  });

  it("rejects absolute paths, traversal and unsafe file names", () => {
    const value = clone();
    value.onnxruntime.targets["x86_64-unknown-linux-gnu"].dest = "../libonnxruntime.so";
    value.models[0].fileName = "../model.onnx";
    const result = validateManifest(value);
    expect(result.ok).toBe(false);
    expect(isSafeRelativePath("a/../b")).toBe(false);
    expect(isSafeRelativePath("/etc/passwd")).toBe(false);
    expect(isSafeFileName("a/b")).toBe(false);
    expect(isSafeFileName("model.onnx")).toBe(true);
  });

  it("rejects a manifest that enables GPL ffmpeg features", () => {
    const value = clone();
    value.ffmpeg.configure = ["--enable-static"];
    const result = validateManifest(value);
    expect(result.ok).toBe(false);
    expect(result.errors.join("\n")).toMatch(/GPL/);
  });

  it("does not let staging escape src-tauri", () => {
    expect(() => assetPath("/tmp/repo", "../escape", "ort/")).toThrow();
    expect(() => assetPath("/tmp/repo", "ort/libonnxruntime.so", "ort/")).not.toThrow();
  });
});

describe("ONNX Runtime and ort crate compatibility", () => {
  const cargoToml = readFileSync(
    path.join(REPO_ROOT, "src-tauri", "Cargo.toml"),
    "utf8",
  );

  it("parses the api feature of the ort dependency", () => {
    expect(parseCrateApiFeature(cargoToml)).toBe(manifest.onnxruntime.apiVersion);
  });

  it("accepts the pinned manifest with the current Cargo.toml", () => {
    expect(validateOrtCompatibility(manifest, cargoToml)).toEqual([]);
  });

  it("rejects a runtime api that does not match the crate feature", () => {
    const value = clone();
    value.onnxruntime.apiVersion = 24;
    value.onnxruntime.version = "1.24.0";
    const errors = validateOrtCompatibility(value, cargoToml).join("\n");
    expect(errors).toMatch(/api-23/);
    expect(errors).toMatch(/same API version/);
  });

  it("rejects a runtime version that does not map to its apiVersion", () => {
    const value = clone();
    value.onnxruntime.version = "1.22.0";
    const errors = validateOrtCompatibility(value, cargoToml).join("\n");
    expect(errors).toMatch(/maps to API 22/);
  });

  it("rejects a Cargo.toml without an api feature", () => {
    const errors = validateOrtCompatibility(
      manifest,
      'ort = { version = "=2.0.0-rc.15", features = ["std"] }\n',
    ).join("\n");
    expect(errors).toMatch(/api-NN/);
  });
});

describe("archive extraction", () => {
  it("extracts a matching zip member and rejects a wrong digest", () => {
    const directory = mkdtempSync(path.join(os.tmpdir(), "mm-assets-"));
    const archive = path.join(directory, "sample.zip");
    const source = path.join(directory, "payload.txt");
    writeFileSync(source, "synthetic payload");
    const zip = spawnSync("zip", ["-q", "-j", archive, source]);
    if (zip.status !== 0) {
      return; // zip is not installed on this runner
    }
    const output = readArchiveMember(archive, "zip", "payload.txt");
    expect(output.toString()).toBe("synthetic payload");
    expect(sha256Buffer(output)).toBe(sha256Buffer(Buffer.from("synthetic payload")));

    const destination = path.join(directory, "out", "payload.txt");
    expect(() =>
      extractExpectedFile({
        archive,
        type: "zip",
        member: "payload.txt",
        sha256: "0".repeat(64),
        size: output.length,
        destination,
      }),
    ).toThrow(/SHA-256/);
  });

  it("rejects traversal and links in tar archives", () => {
    const directory = mkdtempSync(path.join(os.tmpdir(), "mm-tar-"));
    const payload = path.join(directory, "payload.txt");
    writeFileSync(payload, "hello");
    mkdirSync(path.join(directory, "links"));
    const link = path.join(directory, "links", "evil");
    spawnSync("ln", ["-s", "../../etc/passwd", link]);
    const archive = path.join(directory, "bad.tar");
    const result = spawnSync("tar", ["-cf", archive, "-C", directory, "payload.txt", "links/evil"]);
    if (result.status !== 0) {
      return;
    }
    expect(() => readArchiveMember(archive, "tar", "payload.txt")).toThrow(/link/);
  });

  it("uses verified local fixture bytes for direct files", () => {
    const directory = mkdtempSync(path.join(os.tmpdir(), "mm-direct-"));
    const direct = path.join(directory, "model.onnx");
    const bytes = Buffer.from("synthetic onnx");
    writeFileSync(direct, bytes);
    const destination = path.join(directory, "out", "model.onnx");
    extractExpectedFile({
      archive: direct,
      type: "file",
      sha256: sha256Buffer(bytes),
      size: bytes.length,
      destination,
    });
    expect(readFileSync(destination)).toEqual(bytes);
  });
});
