#!/usr/bin/env node
// Start `tauri dev` with the already staged ONNX Runtime and base models.
//
// Release bundles resolve these from the application resources. In dev mode
// Tauri has no such resource directory, so diarization would show
// `model_unavailable`. Explicit environment variables keep the local UX loop
// working without rebuilding or copying files into app data.

import { spawn } from "node:child_process";
import { existsSync } from "node:fs";
import path from "node:path";

import { REPO_ROOT, hostTarget } from "./lib/runtime-assets.mjs";

const resources = path.join(REPO_ROOT, "src-tauri", "resources");
const ortFile =
  {
    win32: "ort/onnxruntime.dll",
    darwin: "ort/libonnxruntime.dylib",
  }[process.platform] ?? "ort/libonnxruntime.so";

const binaries = path.join(REPO_ROOT, "src-tauri", "binaries");
const whisperSuffix = process.platform === "win32" ? ".exe" : "";

const candidates = [
  ["ORT_DYLIB_PATH", path.join(resources, ortFile)],
  [
    "MEETINGMEMORY_DIARIZATION_SEGMENTATION_MODEL",
    path.join(resources, "models", "pyannote-segmentation-3.0.onnx"),
  ],
  [
    "MEETINGMEMORY_DIARIZATION_EMBEDDING_MODEL",
    path.join(resources, "models", "wespeaker-resnet34-lm.onnx"),
  ],
];

const env = { ...process.env };
const missing = [];
for (const [name, file] of candidates) {
  if (env[name]) {
    continue;
  }
  if (existsSync(file)) {
    env[name] = file;
  } else {
    missing.push(name);
  }
}

if (missing.length > 0) {
  console.log(
    `dev:local: ${missing.join(", ")} not staged; the app opens, ` +
      "but diarization will be unavailable. Run `npm run assets:fetch` first.",
  );
}

if (!env.MEETINGMEMORY_WHISPER) {
  const whisper = path.join(
    binaries,
    `meetingmemory-whisper-${hostTarget()}${whisperSuffix}`,
  );
  if (existsSync(whisper)) {
    env.MEETINGMEMORY_WHISPER = whisper;
  } else {
    console.log(
      "dev:local: whisper engine not staged; run " +
        "`npm run assets:fetch -- --only whisper`; local ASR will be unavailable.",
    );
  }
}

const npm = process.platform === "win32" ? "npm.cmd" : "npm";
const child = spawn(npm, ["run", "tauri", "dev"], {
  cwd: REPO_ROOT,
  env,
  stdio: "inherit",
});

child.on("exit", (code, signal) => {
  if (signal) {
    process.kill(process.pid, signal);
    return;
  }
  process.exit(code ?? 1);
});
