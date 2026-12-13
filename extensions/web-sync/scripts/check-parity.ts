import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import { prepareTarget } from "./runtime.ts";
import { MANIFEST_LOCALE_FILES } from "../locales/registry.ts";

const CHROMIUM = await prepareTarget("chromium");
const FIREFOX = await prepareTarget("firefox");
const ALLOWED_DIFFERENCES = new Map<string, string>([
  ["background.js", "Browser event, favicon, and Firefox optional-consent APIs differ."],
  ["manifest.json", "Permissions and background entry declarations are target-specific."],
] as const);

async function listFiles(root: string, prefix = ""): Promise<string[]> {
  const entries = await readdir(join(root, prefix), { withFileTypes: true });
  const files: string[] = [];
  for (const entry of entries) {
    const relative = prefix ? `${prefix}/${entry.name}` : entry.name;
    if (entry.isDirectory()) files.push(...await listFiles(root, relative));
    else if (entry.isFile()) files.push(relative);
  }
  return files.sort();
}

const chromiumFiles = await listFiles(CHROMIUM);
const firefoxFiles = await listFiles(FIREFOX);
const errors: string[] = [];
for (const file of new Set([...chromiumFiles, ...firefoxFiles])) {
  if (!chromiumFiles.includes(file)) errors.push(`Chromium target is missing ${file}.`);
  if (!firefoxFiles.includes(file)) errors.push(`Firefox target is missing ${file}.`);
  if (ALLOWED_DIFFERENCES.has(file) || !chromiumFiles.includes(file) || !firefoxFiles.includes(file)) continue;
  const [chromium, firefox] = await Promise.all([
    readFile(join(CHROMIUM, file)),
    readFile(join(FIREFOX, file)),
  ]);
  if (!chromium.equals(firefox)) errors.push(`${file} differs between browser targets without an allowed platform reason.`);
}

for (const required of [
  "background-status.js", "generated/messages.js", "i18n.js", "options.html", "options.js",
  "platform.js", "popup.html", "popup.js", ...MANIFEST_LOCALE_FILES,
]) {
  if (!chromiumFiles.includes(required) || !firefoxFiles.includes(required)) {
    errors.push(`Required shared target file is missing: ${required}.`);
  }
}

if (errors.length > 0) {
  console.error("Browser target parity check failed:");
  for (const error of errors) console.error(`- ${error}`);
  process.exit(1);
}
console.log(`Browser target parity check passed for ${chromiumFiles.length} files.`);
