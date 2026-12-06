#!/usr/bin/env node
// Render winget and Homebrew packaging files from a release report.

import { mkdirSync, readFileSync } from "node:fs";
import path from "node:path";

import {
  defaultTemplates,
  renderPackaging,
} from "./lib/packaging.mjs";
import { REPO_ROOT, writeFileAtomic } from "./lib/runtime-assets.mjs";

export function renderToDirectory({ root = REPO_ROOT, report, outDir }) {
  const templates = defaultTemplates(root).map(([templatePath, outputPath]) => [
    readFileSync(templatePath, "utf8"),
    outputPath,
  ]);
  const rendered = renderPackaging({ report, templates });
  for (const [relative, content] of rendered) {
    writeFileAtomic(path.join(outDir, relative), content);
  }
  return [...rendered.keys()];
}

export function main(argv = process.argv.slice(2)) {
  let reportPath = null;
  let outDir = path.join(REPO_ROOT, "dist", "packaging");
  for (let index = 0; index < argv.length; index += 1) {
    switch (argv[index]) {
      case "--report":
        reportPath = argv[++index];
        break;
      case "--out":
        outDir = argv[++index];
        break;
      default:
        throw new Error(`unknown argument: ${argv[index]}`);
    }
  }
  if (!reportPath) {
    throw new Error("--report is required");
  }
  mkdirSync(outDir, { recursive: true });
  const report = JSON.parse(readFileSync(reportPath, "utf8"));
  const files = renderToDirectory({ report, outDir });
  console.log(`packaging files rendered:\n  ${files.join("\n  ")}`);
}

const isDirectRun =
  process.argv[1] !== undefined &&
  path.resolve(process.argv[1]) === path.resolve(new URL(import.meta.url).pathname);

if (isDirectRun) {
  try {
    main();
  } catch (error) {
    console.error(`render-packaging failed: ${error.message}`);
    process.exit(1);
  }
}
