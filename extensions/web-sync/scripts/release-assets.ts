import { createHash } from "node:crypto";
import { readdir, readFile, writeFile } from "node:fs/promises";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { canonicalChecksumText, verifyReleaseManifest } from "./release/release-policy.ts";

const REPO_ROOT = dirname(dirname(fileURLToPath(import.meta.url)));
const packageJson = JSON.parse(await readFile(join(REPO_ROOT, "package.json"), "utf8")) as { version: string };
const command = process.argv[2];
const directory = resolve(REPO_ROOT, process.argv[3] ?? "dist-release");
const version = process.argv[4] ?? packageJson.version;
if (process.argv.length > 5 || process.argv[3] === "--" || !/^\d+\.\d+\.\d+(?:\.\d+)?$/.test(version)) {
  fail("Expected [directory] [X.Y.Z or X.Y.Z.N] without a -- separator.");
}
const binaries = [
  `patina-chromium-extension-v${version}.zip`,
  `patina-firefox-extension-v${version}.xpi`,
].sort();

function fail(message: string): never {
  console.error(`Release asset check failed. ${message}`);
  process.exit(1);
}

async function assetChecksums(verifyManifests: boolean) {
  const digests = new Map<string, string>();
  for (const file of binaries) {
    const bytes = await readFile(join(directory, file));
    if (verifyManifests) verifyReleaseManifest(bytes, file.endsWith(".xpi") ? "firefox" : "chromium", version);
    digests.set(file, createHash("sha256").update(bytes).digest("hex"));
  }
  return canonicalChecksumText(digests);
}

async function checksums() {
  await writeFile(join(directory, "SHA256SUMS"), await assetChecksums(false), "utf8");
  console.log(`Wrote SHA256SUMS for ${binaries.length} release assets.`);
}

async function verify() {
  const expectedFiles = [...binaries, "SHA256SUMS"].sort();
  const actualFiles = (await readdir(directory, { withFileTypes: true }))
    .filter((entry) => entry.isFile())
    .map((entry) => entry.name)
    .filter((name) => name !== "release-notes.md")
    .sort();
  if (actualFiles.join("\0") !== expectedFiles.join("\0")) {
    fail(`Expected exactly ${expectedFiles.join(", ")}; found ${actualFiles.join(", ") || "(none)"}.`);
  }
  const checksum = await readFile(join(directory, "SHA256SUMS"), "utf8");
  const expected = await assetChecksums(true);
  if (checksum !== expected) fail("SHA256SUMS does not match the final ZIP/XPI bytes or canonical ordering.");
  console.log(`Release asset verification passed for ${version}.`);
}

if (command === "checksums") await checksums();
else if (command === "verify") await verify();
else fail(`Unknown command ${command || "(missing)"}; use checksums or verify.`);
