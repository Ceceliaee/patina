import { mkdir, readFile, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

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
const headingPattern = new RegExp(`^## \\[${version.replaceAll(".", "\\.")}\\] - \\d{4}-\\d{2}-\\d{2}\\s*$`, "m");
const headingMatch = headingPattern.exec(changelog);
let releaseNotes = "";
if (headingMatch) {
  const bodyStart = headingMatch.index + headingMatch[0].length;
  const nextVersionStart = changelog.indexOf("\n## [", bodyStart);
  releaseNotes = changelog.slice(bodyStart, nextVersionStart === -1 ? undefined : nextVersionStart).trim();
  if (!/^Release:[ \t]*\S/.test(releaseNotes)) {
    fail(`The [${version}] version section must start with a Release: summary.`);
  }
} else if (allowUnreleased) {
  const unreleasedHeading = "## [Unreleased]";
  const bodyStart = changelog.indexOf(unreleasedHeading) + unreleasedHeading.length;
  const nextVersionStart = changelog.indexOf("\n## [", bodyStart);
  const body = changelog.slice(bodyStart, nextVersionStart === -1 ? undefined : nextVersionStart).trim();
  if (!body) fail("[Unreleased] must describe the local release candidate.");
  releaseNotes = `Candidate ${version} (not yet released)\n\n${body}`;
} else {
  fail(`CHANGELOG.md is missing a formal [${version}] version section.`);
}

const outputPath = join(REPO_ROOT, "dist", "release-notes.md");
await mkdir(dirname(outputPath), { recursive: true });
await writeFile(outputPath, `${releaseNotes}\n`, "utf8");
console.log(`Release notes written to ${outputPath.slice(REPO_ROOT.length + 1)}.`);
