import { deepEqual, throws } from "node:assert/strict";
import { spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { zipEntries, type ZipEntry } from "./release/zip.ts";
import { buildGeneratedOutputs, outputPrefix, type Target } from "./runtime.ts";

const REPO_ROOT = dirname(dirname(fileURLToPath(import.meta.url)));
const packageJson = JSON.parse(await readFile(join(REPO_ROOT, "package.json"), "utf8")) as { version: string };
const packages = {
  chromium: join(REPO_ROOT, "dist", "extensions", "chromium", `patina-chromium-extension-v${packageJson.version}.zip`),
  firefox: join(REPO_ROOT, "dist", "extensions", "firefox", `patina-firefox-extension-v${packageJson.version}.zip`),
};

function sha256(bytes: Buffer) { return createHash("sha256").update(bytes).digest("hex"); }

const generated = await buildGeneratedOutputs(REPO_ROOT);
const generatedPaths = generated.map((file) => file.relativePath);
deepEqual(generatedPaths, [...generatedPaths].sort(), "Generated paths must use code unit order.");

function checkPackageContents(target: Target, entries: ZipEntry[]) {
  const prefix = outputPrefix(target);
  const outputs = generated.filter(({ relativePath }) => relativePath.startsWith(prefix));
  const expected = [
    ...outputs.map(({ relativePath }) => relativePath.slice(prefix.length)),
    "manifest.json",
    ...[16, 20, 24, 32, 40, 48, 64, 128].map((size) => `icons/icon-${size}.png`),
  ].sort();
  const files = entries.map(({ name }) => name);
  if (files.join("\0") !== expected.join("\0")) {
    const missing = expected.filter((file) => !files.includes(file));
    const extra = files.filter((file) => !expected.includes(file));
    throw new Error(`${target} package file set or order differs. Missing: ${missing.join(", ")}. Extra: ${extra.join(", ")}.`);
  }
  const contents = new Map(entries.map(({ name, data }) => [name, data]));
  for (const { relativePath, content } of outputs) {
    const name = relativePath.slice(prefix.length);
    if (!contents.get(name)?.equals(Buffer.from(content))) {
      throw new Error(`${target} package differs from generated source: ${name}`);
    }
  }
}

function checkNegativeCases(target: Target, entries: ZipEntry[]) {
  const swapped = [entries[1], entries[0], ...entries.slice(2)];
  throws(() => checkPackageContents(target, swapped), /package file set or order/);
  for (const locale of ["ru", "es"]) {
    const file = `_locales/${locale}/messages.json`;
    throws(() => checkPackageContents(target, entries.filter(({ name }) => name !== file)), /package file set/);
  }
  for (const name of ["_locales/es/messages.json", "background.js", "popup.js"]) {
    const changed = entries.map((entry) => entry.name === name ? { ...entry, data: Buffer.from("{}") } : entry);
    throws(() => checkPackageContents(target, changed), /differs from generated source/);
  }
  for (const name of ["extra.js", "background.ts", "browser.d.ts", "popup.js.map"]) {
    throws(() => checkPackageContents(target, [...entries, { name, data: Buffer.alloc(0) }]), /package file set/);
  }
}

async function runPackage(target: Target, locale?: string) {
  await new Promise<void>((resolve, reject) => {
    const child = spawn(process.execPath, [join(REPO_ROOT, "scripts", `${target}-extension.ts`), "package"], {
      cwd: REPO_ROOT,
      env: locale ? { ...process.env, LANG: locale, LC_ALL: locale } : process.env,
      stdio: "ignore",
    });
    child.on("error", reject);
    child.on("close", (code) => code === 0 ? resolve() : reject(new Error(`${target} packaging exited with ${code}.`)));
  });
  return readFile(packages[target]);
}

for (const target of ["chromium", "firefox"] as const) {
  const first = await runPackage(target);
  const second = await runPackage(target);
  const firstHash = sha256(first);
  const secondHash = sha256(second);
  if (firstHash !== secondHash || !first.equals(second)) {
    throw new Error(`Package determinism check failed. ${target} hashes differ: ${firstHash} vs ${secondHash}.`);
  }
  // ICU's Thai collation moves _locales after background.js. Windows can ignore
  // LANG, so check the exact path order independently on every platform.
  for (const locale of ["en_US.UTF-8", "zh_CN.UTF-8", "th_TH.UTF-8"]) {
    if (!first.equals(await runPackage(target, locale))) {
      throw new Error(`${target} package bytes changed under ${locale}.`);
    }
  }
  const entries = zipEntries(second);
  const files = entries.map((entry) => entry.name);
  if (!files.includes("manifest.json")) throw new Error(`${target} package must contain root manifest.json.`);
  for (const forbidden of ["node_modules/", ".git/", "docs/working/", ".ts", ".map", ".secrets", "WEB_EXT_API_SECRET"]) {
    if (files.some((file) => file.includes(forbidden))) throw new Error(`${target} package contains forbidden entry: ${forbidden}`);
  }
  checkPackageContents(target, entries);
  checkNegativeCases(target, entries);
  const manifestEntry = entries.find((entry) => entry.name === "manifest.json");
  const manifest = JSON.parse(manifestEntry?.data.toString("utf8") || "null");
  if (manifest.version !== packageJson.version || manifest.manifest_version !== 3) {
    throw new Error(`${target} packaged manifest version contract is invalid.`);
  }
  if (target === "firefox" && (
    manifest.browser_specific_settings?.gecko?.id !== "web-sync@patina.local"
    || manifest.browser_specific_settings?.gecko?.strict_min_version !== "142.0"
  )) throw new Error("Firefox packaged Gecko identity contract is invalid.");
  const text = entries
    .filter((entry) => /\.(?:html|js|json)$/.test(entry.name))
    .map((entry) => entry.data.toString("utf8"))
    .join("\n");
  for (const [label, pattern] of [
    ["private key", /-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----/],
    ["GitHub token", /\b(?:ghp_|github_pat_)[A-Za-z0-9_]{16,}/],
    ["AMO secret", /\bWEB_EXT_API_(?:KEY|SECRET)\b/],
    ["developer absolute path", /[A-Za-z]:\\Users\\[^\\\r\n]+/],
    ["source map", /sourceMappingURL=/],
    ["remote script", /<script[^>]+src=["']https?:\/\//i],
  ] as const) {
    if (pattern.test(text)) throw new Error(`${target} package contains forbidden ${label}.`);
  }
  console.log(`${target} package is deterministic: ${secondHash} (${files.length} files).`);
}
