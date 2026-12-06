import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const rootDir = path.resolve(scriptDir, "..");

const SEMVER =
  /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$/;

function fail(message) {
  console.error(`version:check failed: ${message}`);
  process.exit(1);
}

function normalize(value, source) {
  if (typeof value !== "string" || value.length === 0) {
    fail(`${source} does not contain a version`);
  }
  const version = value.startsWith("v") ? value.slice(1) : value;
  if (!SEMVER.test(version)) {
    fail(`${source} does not contain a valid SemVer version`);
  }
  return version;
}

function readJson(relativePath, label) {
  try {
    return JSON.parse(
      readFileSync(path.join(rootDir, relativePath), "utf8"),
    );
  } catch {
    fail(`${label} could not be read`);
  }
}

function readCargoVersion() {
  let text;
  try {
    text = readFileSync(path.join(rootDir, "src-tauri/Cargo.toml"), "utf8");
  } catch {
    fail("src-tauri/Cargo.toml could not be read");
  }

  let inPackage = false;
  for (const line of text.split(/\r?\n/)) {
    const section = line.match(/^\s*\[([^\]]+)\]\s*$/);
    if (section) {
      inPackage = section[1] === "package";
      continue;
    }
    if (!inPackage) {
      continue;
    }
    const match = line.match(/^\s*version\s*=\s*"([^"]+)"/);
    if (match) {
      return match[1];
    }
  }

  fail("src-tauri/Cargo.toml does not contain a package version");
}

const versions = {
  "package.json": normalize(readJson("package.json", "package.json").version, "package.json"),
  "src-tauri/Cargo.toml": normalize(readCargoVersion(), "src-tauri/Cargo.toml"),
  "src-tauri/tauri.conf.json": normalize(
    readJson("src-tauri/tauri.conf.json", "src-tauri/tauri.conf.json").version,
    "src-tauri/tauri.conf.json",
  ),
};

const expected = versions["package.json"];
for (const [source, version] of Object.entries(versions)) {
  if (version !== expected) {
    fail(`${source} has ${version}, expected ${expected}`);
  }
}

const refName = process.env.GITHUB_REF_NAME;
const refType = process.env.GITHUB_REF_TYPE;
const ref = process.env.GITHUB_REF ?? "";
const isTag =
  refType === "tag" ||
  ref.startsWith("refs/tags/") ||
  Boolean(refName && refName.startsWith("v"));

if (isTag) {
  const expectedTag = `v${expected}`;
  if (refName !== expectedTag) {
    fail(`tag ${refName ?? "(unknown)"} does not match ${expectedTag}`);
  }
}

console.log(`version ${expected} is consistent`);
