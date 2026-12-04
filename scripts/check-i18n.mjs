import { readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const localesDir = path.resolve(scriptDir, "../src/i18n/locales");
const languages = ["ru", "en"];

/**
 * @param {Record<string, unknown>} value
 * @param {string} prefix
 * @param {Set<string>} keys
 */
function collectKeys(value, prefix, keys) {
  for (const [key, child] of Object.entries(value)) {
    const fullKey = prefix ? `${prefix}.${key}` : key;
    if (child !== null && typeof child === "object" && !Array.isArray(child)) {
      collectKeys(/** @type {Record<string, unknown>} */ (child), fullKey, keys);
    } else {
      keys.add(fullKey);
    }
  }
}

const keySets = new Map(
  languages.map((language) => {
    const file = path.join(localesDir, `${language}.json`);
    const catalog = JSON.parse(readFileSync(file, "utf8"));
    const keys = new Set();
    collectKeys(catalog, "", keys);
    return [language, keys];
  }),
);

const allKeys = new Set([...keySets.values()].flatMap((keys) => [...keys]));
let failed = false;

for (const language of languages) {
  const keys = keySets.get(language);
  if (!keys) {
    continue;
  }

  const missing = [...allKeys].filter((key) => !keys.has(key)).sort();
  const extra = [...keys].filter((key) => !allKeys.has(key)).sort();

  if (missing.length > 0) {
    failed = true;
    console.error(`${language}.json is missing keys:\n  ${missing.join("\n  ")}`);
  }

  if (extra.length > 0) {
    failed = true;
    console.error(`${language}.json has unknown keys:\n  ${extra.join("\n  ")}`);
  }
}

if (failed) {
  process.exit(1);
}

console.log(
  `i18n: ${allKeys.size} keys match across ${languages.join(", ")}`,
);
