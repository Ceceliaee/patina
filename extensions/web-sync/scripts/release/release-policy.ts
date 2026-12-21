import type { Target } from "../runtime.ts";
import { zipEntries } from "./zip.ts";

export function readManifest(bytes: Buffer, target: Target, version: string) {
  const manifest: {
    version?: unknown;
    browser_specific_settings?: { gecko?: { id?: unknown } };
  } | null = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  if (manifest?.version !== version) throw new Error(`${target} manifest version mismatch.`);
  if (target === "firefox" && manifest.browser_specific_settings?.gecko?.id !== "web-sync@patina.local") {
    throw new Error("Firefox Gecko id mismatch.");
  }
  return manifest;
}

export function verifyReleaseManifest(bytes: Buffer, target: Target, version: string) {
  const entries = zipEntries(bytes, target === "firefox" ? "amo" : "unsigned");
  const root = entries.find(({ name }) => name === "manifest.json");
  if (!root) throw new Error(`Missing root manifest in ${target} package.`);
  readManifest(root.data, target, version);
}

export type AssetComparison = {
  matching: string[];
  missing: string[];
  conflicts: Array<{ name: string; expected: string; actual: string }>;
  unexpected: string[];
};

export function compareAssetDigests(
  expected: ReadonlyMap<string, string>,
  actual: ReadonlyMap<string, string>,
): AssetComparison {
  const result: AssetComparison = { matching: [], missing: [], conflicts: [], unexpected: [] };
  for (const [name, expectedHash] of expected) {
    const actualHash = actual.get(name);
    if (!actualHash) result.missing.push(name);
    else if (actualHash.toLowerCase() === expectedHash.toLowerCase()) result.matching.push(name);
    else result.conflicts.push({ name, expected: expectedHash, actual: actualHash });
  }
  for (const name of actual.keys()) {
    if (!expected.has(name)) result.unexpected.push(name);
  }
  result.matching.sort();
  result.missing.sort();
  result.conflicts.sort((left, right) => left.name.localeCompare(right.name));
  result.unexpected.sort();
  return result;
}

export function canonicalChecksumText(digests: ReadonlyMap<string, string>) {
  return `${[...digests]
    .sort(([left], [right]) => left < right ? -1 : left > right ? 1 : 0)
    .map(([name, digest]) => `${digest.toLowerCase()}  ${name}`)
    .join("\n")}\n`;
}

export function releaseNotesFor(changelog: string, version: string, allowUnreleased = false) {
  const sections = changelog.replaceAll("\r\n", "\n").split(/^## \[/m).slice(1);
  const matches = sections.filter((section) => section.startsWith(version + "]"));
  if (matches.length === 0 && allowUnreleased) {
    const drafts = sections.filter((section) => /^Unreleased\][ \t]*\n/.test(section));
    if (drafts.length !== 1) throw new Error("Expected one [Unreleased] section.");
    const body = drafts[0].split("\n").slice(1).join("\n").trim();
    if (!body) throw new Error("[Unreleased] must describe the local release candidate.");
    return `Candidate ${version} (not yet released)\n\n${body}`;
  }
  if (matches.length !== 1) throw new Error(`Expected one [${version}] section.`);
  const [heading, ...lines] = matches[0].split("\n");
  const date = /^\] - (\d{4}-\d{2}-\d{2})[ \t]*$/.exec(heading.slice(version.length))?.[1];
  if (!date || !Number.isFinite(Date.parse(date)) || new Date(date).toISOString().slice(0, 10) !== date) {
    throw new Error(`Invalid date for [${version}].`);
  }
  const body = lines.join("\n").trim();
  const summary = /^Release:[ \t]*(.*)/.exec(body)?.[1].trim();
  if (!summary || /^(?:待定|TBD|TODO)[.。]*$/i.test(summary) || body.match(/^Release:/gm)?.length !== 1) {
    throw new Error(`Expected one finished Release summary at the start of [${version}].`);
  }
  return body;
}
