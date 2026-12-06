// Generate winget manifests and a Homebrew cask from real release artifacts.
//
// Values are never copied from build logs: the caller supplies a JSON report
// with the final HTTPS URLs and SHA-256 digests of the published installers.

import path from "node:path";

import { isSafeFileName, isSafeRelativePath } from "./runtime-assets.mjs";

const SEMVER = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/;
const HEX64 = /^[0-9a-f]{64}$/;
const DATE = /^\d{4}-\d{2}-\d{2}$/;

function isHttpsUrl(value) {
  if (typeof value !== "string") {
    return false;
  }
  try {
    const url = new URL(value);
    return (
      url.protocol === "https:" &&
      url.username === "" &&
      url.password === "" &&
      url.hash === ""
    );
  } catch {
    return false;
  }
}

function artifact(errors, artifacts, key) {
  const value = artifacts?.[key];
  if (!value || typeof value !== "object") {
    errors.push(`missing artifact: ${key}`);
    return null;
  }
  if (!isHttpsUrl(value.url)) {
    errors.push(`${key}.url must be a plain HTTPS URL`);
  }
  if (!HEX64.test(value.sha256 ?? "")) {
    errors.push(`${key}.sha256 must be 64 lowercase hexadecimal characters`);
  }
  if (value.name !== undefined && !isSafeFileName(value.name)) {
    errors.push(`${key}.name must be a safe file name`);
  }
  return value;
}

export function validateReport(report) {
  const errors = [];
  if (!report || typeof report !== "object") {
    return { ok: false, errors: ["report must be an object"] };
  }
  if (!SEMVER.test(report.version ?? "")) {
    errors.push("version must be SemVer without a leading v");
  }
  if (!DATE.test(report.releaseDate ?? "")) {
    errors.push("releaseDate must be YYYY-MM-DD");
  }
  const artifacts = report.artifacts;
  const windows = artifact(errors, artifacts, "windows-x86_64");
  const arm = artifact(errors, artifacts, "darwin-aarch64");
  const intel = artifact(errors, artifacts, "darwin-x86_64");
  if (arm && intel && arm.sha256 === intel.sha256) {
    errors.push("arm64 and x64 dmg artifacts must have different SHA-256 values");
  }
  if (windows && !/\.exe$/i.test(windows.url)) {
    errors.push("windows-x86_64.url must point to an NSIS .exe installer");
  }
  const expected = ["windows-x86_64", "darwin-aarch64", "darwin-x86_64"];
  for (const key of Object.keys(artifacts ?? {})) {
    if (!expected.includes(key)) {
      const value = artifacts[key];
      if (!isHttpsUrl(value?.url) || !HEX64.test(value?.sha256 ?? "")) {
        errors.push(`${key} artifact is invalid`);
      }
    }
  }
  return { ok: errors.length === 0, errors };
}

function replace(template, values) {
  let output = template;
  for (const [key, value] of Object.entries(values)) {
    output = output.split(`{{${key}}}`).join(String(value));
  }
  if (/\{\{[A-Z0-9_]+\}\}/.test(output)) {
    throw new Error("template still contains unresolved placeholders");
  }
  if (/(?:^|[\s"'])\/(?:Users|home|Volumes|private|tmp)\//m.test(output)) {
    throw new Error("rendered output contains an absolute local path");
  }
  return output;
}

export function renderPackaging({ report, templates }) {
  const validation = validateReport(report);
  if (!validation.ok) {
    throw new Error(`release report is invalid:\n  ${validation.errors.join("\n  ")}`);
  }
  const windows = report.artifacts["windows-x86_64"];
  const arm = report.artifacts["darwin-aarch64"];
  const intel = report.artifacts["darwin-x86_64"];
  const versions = {
    VERSION: report.version,
    RELEASE_DATE: report.releaseDate,
    INSTALLER_URL: windows.url,
    INSTALLER_SHA256: windows.sha256,
    ARM_URL: arm.url,
    ARM_SHA256: arm.sha256,
    INTEL_URL: intel.url,
    INTEL_SHA256: intel.sha256,
  };

  const rendered = new Map();
  for (const [templatePath, outputPath] of templates) {
    if (!isSafeRelativePath(outputPath)) {
      throw new Error(`output path is not safe: ${outputPath}`);
    }
    rendered.set(outputPath, replace(templatePath, versions));
  }
  return rendered;
}

export function defaultTemplates(root) {
  return [
    [
      path.join(root, "packaging", "winget", "Spock5618.MeetingMemory.yaml"),
      "winget/Spock5618.MeetingMemory.yaml",
    ],
    [
      path.join(root, "packaging", "winget", "Spock5618.MeetingMemory.installer.yaml"),
      "winget/Spock5618.MeetingMemory.installer.yaml",
    ],
    [
      path.join(root, "packaging", "winget", "Spock5618.MeetingMemory.locale.en-US.yaml"),
      "winget/Spock5618.MeetingMemory.locale.en-US.yaml",
    ],
    [
      path.join(root, "packaging", "winget", "Spock5618.MeetingMemory.locale.ru-RU.yaml"),
      "winget/Spock5618.MeetingMemory.locale.ru-RU.yaml",
    ],
    [
      path.join(root, "packaging", "homebrew", "Casks", "meetingmemory.rb.template"),
      "homebrew/Casks/meetingmemory.rb",
    ],
  ];
}
