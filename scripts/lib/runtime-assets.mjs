// Shared validation and archive helpers for the pinned runtime assets.
//
// The manifest is the single source of truth for versions, URLs, sizes and
// SHA-256 digests. Nothing here downloads or writes files unless the caller
// asks for it, which keeps the functions usable from tests.

import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import {
  closeSync,
  mkdirSync,
  openSync,
  readFileSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync,
  writeSync,
} from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { inflateRawSync } from "node:zlib";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
export const REPO_ROOT = path.resolve(scriptDir, "..", "..");
export const DEFAULT_MANIFEST = path.join(REPO_ROOT, "packaging", "runtime-assets.json");

export const TARGETS = [
  "x86_64-pc-windows-msvc",
  "x86_64-unknown-linux-gnu",
  "aarch64-unknown-linux-gnu",
  "aarch64-apple-darwin",
  "x86_64-apple-darwin",
];

const ARCHIVE_TYPES = new Set([
  "zip",
  "tar",
  "tar.gz",
  "tar.xz",
  "tar.bz2",
]);
const HEX64 = /^[0-9a-f]{64}$/;

export function loadManifest(file = DEFAULT_MANIFEST) {
  return JSON.parse(readFileSync(file, "utf8"));
}

export function sha256File(file) {
  return createHash("sha256").update(readFileSync(file)).digest("hex");
}

export function sha256Buffer(buffer) {
  return createHash("sha256").update(buffer).digest("hex");
}

export function isSafeRelativePath(value) {
  if (typeof value !== "string" || value.length === 0) {
    return false;
  }
  if (value.includes("\\") || value.includes("\0")) {
    return false;
  }
  if (value.startsWith("/") || /^[A-Za-z]:/.test(value)) {
    return false;
  }
  return value
    .split("/")
    .every((part) => part !== "" && part !== "." && part !== "..");
}

export function isSafeFileName(value) {
  return (
    typeof value === "string" &&
    value.length > 0 &&
    !value.includes("/") &&
    !value.includes("\\") &&
    value !== "." &&
    value !== ".." &&
    !value.includes("\0")
  );
}

function isHttpsUrl(value) {
  if (typeof value !== "string") {
    return false;
  }
  let url;
  try {
    url = new URL(value);
  } catch {
    return false;
  }
  return (
    url.protocol === "https:" &&
    url.username === "" &&
    url.password === "" &&
    url.search === "" &&
    url.hash === ""
  );
}

function requireString(errors, value, label) {
  if (typeof value !== "string" || value.trim().length === 0) {
    errors.push(`${label} must be a non-empty string`);
    return false;
  }
  return true;
}

function checkUrl(errors, value, label) {
  if (!isHttpsUrl(value)) {
    errors.push(`${label} must be a plain HTTPS URL without credentials, query or fragment`);
  }
}

function checkHash(errors, value, label) {
  if (typeof value !== "string" || !HEX64.test(value)) {
    errors.push(`${label} must be exactly 64 lowercase hexadecimal characters`);
  }
}

function checkPositiveInteger(errors, value, label) {
  if (!Number.isSafeInteger(value) || value <= 0) {
    errors.push(`${label} must be a positive integer`);
  }
}

function checkArchive(errors, entry, label, { optional = false } = {}) {
  if (entry.archive === undefined) {
    if (!optional) {
      errors.push(`${label}.archive is required`);
    }
    return;
  }
  if (!ARCHIVE_TYPES.has(entry.archive)) {
    errors.push(`${label}.archive is not supported`);
  }
  if (!isSafeRelativePath(entry.member ?? "")) {
    errors.push(`${label}.member must be a safe relative path`);
  }
}

export function validateManifest(manifest) {
  const errors = [];
  if (!manifest || typeof manifest !== "object" || Array.isArray(manifest)) {
    return { ok: false, errors: ["manifest must be a JSON object"] };
  }
  if (manifest.schema !== 1) {
    errors.push("manifest schema must be 1");
  }

  const ort = manifest.onnxruntime;
  if (!ort || typeof ort !== "object") {
    errors.push("onnxruntime is required");
  } else {
    requireString(errors, ort.version, "onnxruntime.version");
    checkPositiveInteger(errors, ort.apiVersion, "onnxruntime.apiVersion");
    requireString(errors, ort.license, "onnxruntime.license");
    checkUrl(errors, ort.licenseUrl, "onnxruntime.licenseUrl");
    const targets = ort.targets;
    if (!targets || typeof targets !== "object" || Array.isArray(targets)) {
      errors.push("onnxruntime.targets must be an object");
    } else {
      const keys = Object.keys(targets);
      if (keys.length === 0) {
        errors.push("onnxruntime.targets must not be empty");
      }
      for (const [target, entry] of Object.entries(targets)) {
        if (!TARGETS.includes(target)) {
          errors.push(`onnxruntime target ${target} is not supported`);
        }
        const label = `onnxruntime.targets.${target}`;
        checkUrl(errors, entry.url, `${label}.url`);
        checkHash(errors, entry.sha256, `${label}.sha256`);
        checkPositiveInteger(errors, entry.size, `${label}.size`);
        checkArchive(errors, entry, label);
        checkHash(errors, entry.fileSha256, `${label}.fileSha256`);
        checkPositiveInteger(errors, entry.fileSize, `${label}.fileSize`);
        requireString(errors, entry.license, `${label}.license`);
        checkUrl(errors, entry.licenseUrl, `${label}.licenseUrl`);
        if (!isSafeRelativePath(entry.dest) || !entry.dest.startsWith("ort/")) {
          errors.push(`${label}.dest must be a safe path under ort/`);
        }
      }
    }
  }

  const ffmpeg = manifest.ffmpeg;
  if (!ffmpeg || typeof ffmpeg !== "object") {
    errors.push("ffmpeg is required");
  } else {
    requireString(errors, ffmpeg.version, "ffmpeg.version");
    checkUrl(errors, ffmpeg.sourceUrl, "ffmpeg.sourceUrl");
    checkHash(errors, ffmpeg.sourceSha256, "ffmpeg.sourceSha256");
    checkPositiveInteger(errors, ffmpeg.sourceSize, "ffmpeg.sourceSize");
    requireString(errors, ffmpeg.license, "ffmpeg.license");
    checkUrl(errors, ffmpeg.licenseUrl, "ffmpeg.licenseUrl");
    checkUrl(errors, ffmpeg.sourceOfferUrl, "ffmpeg.sourceOfferUrl");
    if (!Array.isArray(ffmpeg.configure) || ffmpeg.configure.length === 0) {
      errors.push("ffmpeg.configure must be a non-empty array");
    } else if (
      ffmpeg.configure.some(
        (flag) => typeof flag !== "string" || !flag.startsWith("--"),
      )
    ) {
      errors.push("ffmpeg.configure entries must be configure flags");
    } else if (
      !ffmpeg.configure.includes("--disable-gpl") ||
      !ffmpeg.configure.includes("--disable-nonfree")
    ) {
      errors.push("ffmpeg.configure must disable GPL and nonfree components");
    }
  }

  const models = manifest.models;
  if (!Array.isArray(models) || models.length === 0) {
    errors.push("models must be a non-empty array");
  } else {
    const ids = new Set();
    const names = new Set();
    for (const [index, model] of models.entries()) {
      const label = `models[${index}]`;
      if (!model || typeof model !== "object") {
        errors.push(`${label} must be an object`);
        continue;
      }
      requireString(errors, model.id, `${label}.id`);
      if (ids.has(model.id)) {
        errors.push(`${label}.id duplicates ${model.id}`);
      }
      ids.add(model.id);
      if (!isSafeFileName(model.fileName)) {
        errors.push(`${label}.fileName must be a safe file name`);
      } else if (names.has(model.fileName)) {
        errors.push(`${label}.fileName duplicates ${model.fileName}`);
      }
      names.add(model.fileName);
      checkUrl(errors, model.url, `${label}.url`);
      checkHash(errors, model.sha256, `${label}.sha256`);
      checkPositiveInteger(errors, model.size, `${label}.size`);
      checkHash(errors, model.fileSha256, `${label}.fileSha256`);
      checkPositiveInteger(errors, model.fileSize, `${label}.fileSize`);
      requireString(errors, model.license, `${label}.license`);
      checkUrl(errors, model.licenseUrl, `${label}.licenseUrl`);
      checkArchive(errors, model, label, { optional: true });
      if (typeof model.bundled !== "boolean") {
        errors.push(`${label}.bundled must be a boolean`);
      }
      if (typeof model.downloadable !== "boolean") {
        errors.push(`${label}.downloadable must be a boolean`);
      }
      if (model.bundled === false && model.downloadable === false) {
        errors.push(`${label} must be bundled or downloadable`);
      }
    }
  }

  const whisper = manifest.whisper;
  if (!whisper || typeof whisper !== "object") {
    errors.push("whisper is required");
  } else {
    requireString(errors, whisper.version, "whisper.version");
    checkUrl(errors, whisper.sourceUrl, "whisper.sourceUrl");
    checkHash(errors, whisper.sourceSha256, "whisper.sourceSha256");
    checkPositiveInteger(errors, whisper.sourceSize, "whisper.sourceSize");
    requireString(errors, whisper.license, "whisper.license");
    checkUrl(errors, whisper.licenseUrl, "whisper.licenseUrl");
    requireString(errors, whisper.binary, "whisper.binary");
    if (!Array.isArray(whisper.build) || whisper.build.length === 0) {
      errors.push("whisper.build must be a non-empty array");
    } else {
      if (whisper.build.some((flag) => typeof flag !== "string" || !flag.startsWith("-D"))) {
        errors.push("whisper.build entries must be CMake -D flags");
      }
      for (const required of [
        "-DBUILD_SHARED_LIBS=OFF",
        "-DWHISPER_BUILD_TESTS=OFF",
        "-DGGML_OPENMP=OFF",
      ]) {
        if (!whisper.build.includes(required)) {
          errors.push(`whisper.build must include ${required}`);
        }
      }
    }
  }

  const asrModels = manifest.asrModels;
  if (!Array.isArray(asrModels) || asrModels.length === 0) {
    errors.push("asrModels must be a non-empty array");
  } else {
    const ids = new Set();
    const names = new Set();
    for (const [index, model] of asrModels.entries()) {
      const label = `asrModels[${index}]`;
      if (!model || typeof model !== "object") {
        errors.push(`${label} must be an object`);
        continue;
      }
      requireString(errors, model.id, `${label}.id`);
      if (ids.has(model.id)) {
        errors.push(`${label}.id duplicates ${model.id}`);
      }
      ids.add(model.id);
      requireString(errors, model.label, `${label}.label`);
      requireString(errors, model.version, `${label}.version`);
      if (!isSafeFileName(model.fileName)) {
        errors.push(`${label}.fileName must be a safe file name`);
      } else if (names.has(model.fileName)) {
        errors.push(`${label}.fileName duplicates ${model.fileName}`);
      }
      names.add(model.fileName);
      checkUrl(errors, model.url, `${label}.url`);
      checkHash(errors, model.sha256, `${label}.sha256`);
      checkPositiveInteger(errors, model.size, `${label}.size`);
      requireString(errors, model.license, `${label}.license`);
      checkUrl(errors, model.licenseUrl, `${label}.licenseUrl`);
      if (!Array.isArray(model.languages) || model.languages.length === 0) {
        errors.push(`${label}.languages must be a non-empty array`);
      }
      checkPositiveInteger(errors, model.ramMb, `${label}.ramMb`);
      if (typeof model.speedRtf !== "number" || !(model.speedRtf > 0)) {
        errors.push(`${label}.speedRtf must be a positive number`);
      }
      if (model.bundled !== false || model.downloadable !== true) {
        errors.push(`${label} must be downloadable and not bundled`);
      }
    }
  }

  return { ok: errors.length === 0, errors };
}

export function assertValidManifest(manifest) {
  const result = validateManifest(manifest);
  if (!result.ok) {
    throw new Error(`runtime-assets manifest is invalid:\n  ${result.errors.join("\n  ")}`);
  }
  return manifest;
}

export function hostTarget(platform = process.platform, arch = process.arch) {
  if (platform === "win32" && arch === "x64") {
    return "x86_64-pc-windows-msvc";
  }
  if (platform === "linux" && arch === "x64") {
    return "x86_64-unknown-linux-gnu";
  }
  if (platform === "linux" && arch === "arm64") {
    return "aarch64-unknown-linux-gnu";
  }
  if (platform === "darwin" && arch === "arm64") {
    return "aarch64-apple-darwin";
  }
  if (platform === "darwin" && arch === "x64") {
    return "x86_64-apple-darwin";
  }
  throw new Error(`unsupported host platform: ${platform}/${arch}`);
}

export function assetPath(root, relative, expectedPrefix) {
  if (!isSafeRelativePath(relative)) {
    throw new Error("asset destination is not a safe relative path");
  }
  if (expectedPrefix && !relative.startsWith(expectedPrefix)) {
    throw new Error(`asset destination must be under ${expectedPrefix}`);
  }
  const base = path.resolve(root, "src-tauri");
  const resolved = path.resolve(base, relative);
  if (resolved !== base && !resolved.startsWith(base + path.sep)) {
    throw new Error("asset destination escapes src-tauri");
  }
  return resolved;
}

function tarFlag(type) {
  switch (type) {
    case "tar":
      return "f";
    case "tar.gz":
      return "zf";
    case "tar.xz":
      return "Jf";
    case "tar.bz2":
      return "jf";
    default:
      throw new Error(`unsupported tar archive: ${type}`);
  }
}

function validateTarEntries(archive, type) {
  const list = spawnSync("tar", [`-t${tarFlag(type)}`, archive], {
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  if (list.status !== 0) {
    throw new Error("could not list tar archive");
  }
  const names = list.stdout.split(/\r?\n/).filter(Boolean);
  for (const name of names) {
    if (!isSafeRelativePath(name.replace(/\/$/, ""))) {
      throw new Error("tar archive contains an unsafe path");
    }
  }
  const verbose = spawnSync("tar", [`-tv${tarFlag(type)}`, archive], {
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  if (verbose.status !== 0) {
    throw new Error("could not inspect tar archive");
  }
  for (const line of verbose.stdout.split(/\r?\n/).filter(Boolean)) {
    if (line.startsWith("l") || line.startsWith("h")) {
      throw new Error("tar archive contains a link");
    }
  }
}

function findEndOfCentralDirectory(buffer) {
  const minimum = Math.max(0, buffer.length - 0xffff - 22);
  for (let offset = buffer.length - 22; offset >= minimum; offset -= 1) {
    if (buffer.readUInt32LE(offset) === 0x06054b50) {
      return offset;
    }
  }
  return -1;
}

export function readZipMember(buffer, member) {
  if (buffer.length < 22) {
    throw new Error("zip archive is too small");
  }
  const eocd = findEndOfCentralDirectory(buffer);
  if (eocd < 0) {
    throw new Error("zip archive has no central directory");
  }
  const count = buffer.readUInt16LE(eocd + 10);
  let offset = buffer.readUInt32LE(eocd + 16);
  for (let index = 0; index < count; index += 1) {
    if (buffer.readUInt32LE(offset) !== 0x02014b50) {
      throw new Error("zip central directory is malformed");
    }
    const method = buffer.readUInt16LE(offset + 10);
    const compressedSize = buffer.readUInt32LE(offset + 20);
    const uncompressedSize = buffer.readUInt32LE(offset + 24);
    const nameLength = buffer.readUInt16LE(offset + 28);
    const extraLength = buffer.readUInt16LE(offset + 30);
    const commentLength = buffer.readUInt16LE(offset + 32);
    const localOffset = buffer.readUInt32LE(offset + 42);
    const name = buffer.toString("utf8", offset + 46, offset + 46 + nameLength);
    if (name === member) {
      if (!isSafeRelativePath(name)) {
        throw new Error("zip member has an unsafe path");
      }
      if (buffer.readUInt32LE(localOffset) !== 0x04034b50) {
        throw new Error("zip local header is malformed");
      }
      const localNameLength = buffer.readUInt16LE(localOffset + 26);
      const localExtraLength = buffer.readUInt16LE(localOffset + 28);
      const start = localOffset + 30 + localNameLength + localExtraLength;
      const compressed = buffer.subarray(start, start + compressedSize);
      if (compressed.length !== compressedSize) {
        throw new Error("zip member is truncated");
      }
      let output;
      if (method === 0) {
        output = compressed;
      } else if (method === 8) {
        output = inflateRawSync(compressed);
      } else {
        throw new Error("zip compression method is not supported");
      }
      if (output.length !== uncompressedSize) {
        throw new Error("zip member has an unexpected size");
      }
      return output;
    }
    offset += 46 + nameLength + extraLength + commentLength;
  }
  throw new Error("zip member was not found");
}

export function readArchiveMember(archive, type, member) {
  if (!isSafeRelativePath(member)) {
    throw new Error("archive member is not a safe path");
  }
  if (type === "zip") {
    return readZipMember(readFileSync(archive), member);
  }
  validateTarEntries(archive, type);
  const result = spawnSync("tar", [`-xO${tarFlag(type)}`, archive, member], {
    maxBuffer: 256 * 1024 * 1024,
  });
  if (result.status !== 0) {
    throw new Error("archive member could not be extracted");
  }
  if (!result.stdout || result.stdout.length === 0) {
    throw new Error("archive member is empty");
  }
  return result.stdout;
}

async function fetchOnce(url, timeoutMs) {
  const response = await fetch(url, {
    redirect: "manual",
    signal: AbortSignal.timeout(timeoutMs),
    headers: { "user-agent": "meetingmemory-assets/1" },
  });
  return response;
}

export async function fetchHttps(
  url,
  { timeoutMs = 120_000, retries = 3, maxRedirects = 5 } = {},
) {
  let current = url;
  for (let attempt = 0; attempt <= retries; attempt += 1) {
    try {
      let redirects = 0;
      let response = await fetchOnce(current, timeoutMs);
      while ([301, 302, 303, 307, 308].includes(response.status)) {
        redirects += 1;
        if (redirects > maxRedirects) {
          throw new Error("too many redirects");
        }
        const location = response.headers.get("location");
        if (!location) {
          throw new Error("redirect without location");
        }
        const next = new URL(location, current);
        if (next.protocol !== "https:") {
          throw new Error("redirect is not HTTPS");
        }
        current = next.toString();
        response = await fetchOnce(current, timeoutMs);
      }
      if (!response.ok) {
        throw new Error(`HTTP status ${response.status}`);
      }
      return Buffer.from(await response.arrayBuffer());
    } catch (error) {
      if (attempt === retries) {
        throw new Error(`download failed after ${retries + 1} attempts: ${error.message}`, {
          cause: error,
        });
      }
      await new Promise((resolve) => setTimeout(resolve, 1000 * (attempt + 1)));
    }
  }
  throw new Error("download failed");
}

export function writeFileAtomic(file, data) {
  mkdirSync(path.dirname(file), { recursive: true });
  const temporary = `${file}.part`;
  rmSync(temporary, { force: true });
  const handle = openSync(temporary, "wx", 0o644);
  try {
    writeSync(handle, data);
  } finally {
    closeSync(handle);
  }
  // Windows rename does not replace an existing destination. Removing the
  // staging file first is safe: it is only a verified runtime artifact, and a
  // symlink is removed rather than followed.
  rmSync(file, { force: true });
  renameSync(temporary, file);
}

export function verifyFile(file, { sha256, size }) {
  let metadata;
  try {
    metadata = statSync(file);
  } catch {
    return { ok: false, reason: "missing" };
  }
  if (!metadata.isFile()) {
    return { ok: false, reason: "not a regular file" };
  }
  if (size !== undefined && metadata.size !== size) {
    return { ok: false, reason: "size mismatch" };
  }
  if (sha256 !== undefined && sha256File(file) !== sha256) {
    return { ok: false, reason: "sha256 mismatch" };
  }
  return { ok: true, reason: null };
}

export function ensureFileFromBuffer(file, buffer, expected) {
  const actualSha = sha256Buffer(buffer);
  if (actualSha !== expected.sha256) {
    throw new Error("downloaded file does not match the pinned SHA-256");
  }
  if (buffer.length !== expected.size) {
    throw new Error("downloaded file does not match the pinned size");
  }
  writeFileAtomic(file, buffer);
}

export function extractExpectedFile({
  archive,
  type,
  member,
  sha256,
  size,
  destination,
}) {
  const output =
    type === "file"
      ? readFileSync(archive)
      : readArchiveMember(archive, type, member);
  if (output.length !== size) {
    throw new Error("extracted file does not match the pinned size");
  }
  if (sha256Buffer(output) !== sha256) {
    throw new Error("extracted file does not match the pinned SHA-256");
  }
  writeFileAtomic(destination, output);
}

export function writeJson(file, value) {
  writeFileAtomic(file, `${JSON.stringify(value, null, 2)}\n`);
}

export { writeFileSync };
