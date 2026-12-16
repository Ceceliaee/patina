import { mkdir, readFile, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { releaseNotesFor } from "./release/release-policy.ts";

const REPO_ROOT = dirname(dirname(fileURLToPath(import.meta.url)));
const VERSION_PATTERN = /^\d+\.\d+\.\d+(?:\.\d+)?$/;

function fail(message: string): never {
  console.error(`Release notes generation failed. ${message}`);
  process.exit(1);
}

const packageJson = JSON.parse(await readFile(join(REPO_ROOT, "package.json"), "utf8")) as { version?: unknown };
const args = process.argv.slice(2);
const allowUnreleased = args.includes("--allow-unreleased");
if (allowUnreleased) args.splice(args.indexOf("--allow-unreleased"), 1);
const version = args[0]?.trim().replace(/^v/, "") ?? (typeof packageJson.version === "string" ? packageJson.version.trim() : "");
if (args.length > 1 || !VERSION_PATTERN.test(version)) {
  fail("Expected at most one numeric X.Y.Z or X.Y.Z.N version without a -- separator.");
}

const changelog = await readFile(join(REPO_ROOT, "CHANGELOG.md"), "utf8");
let releaseNotes: string;
try {
  releaseNotes = releaseNotesFor(changelog, version, allowUnreleased);
} catch (error) {
  fail(error instanceof Error ? error.message : String(error));
}

const outputPath = join(REPO_ROOT, "dist", "release-notes.md");
await mkdir(dirname(outputPath), { recursive: true });
await writeFile(outputPath, `${releaseNotes}\n`, "utf8");
console.log(`Release notes written to ${outputPath.slice(REPO_ROOT.length + 1)}.`);
