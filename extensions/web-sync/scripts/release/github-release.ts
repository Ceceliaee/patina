import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { compareAssetDigests } from "./release-policy.ts";

export function versionForTag(tag: string) {
  const match = /^web-sync-v(\d+\.\d+\.\d+(?:\.\d+)?)$/.exec(tag);
  if (!match) throw new Error("Expected a web-sync-vX.Y.Z or web-sync-vX.Y.Z.N tag.");
  return match[1];
}

type Context = {
  repo: string;
  tag: string;
  sha: string;
  gh: (...args: string[]) => Buffer;
  readAsset: (name: string) => Buffer;
};

function desktopLatest({ repo, gh }: Context, expected?: string) {
  const release = JSON.parse(gh("api", `repos/${repo}/releases/latest`).toString());
  const tag = release.tag_name;
  if (typeof tag !== "string" || !/^v\d+\.\d+\.\d+$/.test(tag) || release.draft !== false
    || release.prerelease !== false || (expected !== undefined && tag !== expected)) {
    throw new Error("GitHub Latest must stay on the original stable desktop tag.");
  }
  const version = tag.slice(1);
  const installers = [`Patina_${version}_x64-setup.exe`, `Patina_${version}_arm64-setup.exe`];
  const names = release.assets.map(({ name }: { name: string }) => name).sort();
  if (JSON.stringify(names) !== JSON.stringify([...installers, "latest.json", "SHA256SUMS.txt"].sort())) {
    throw new Error("Unexpected desktop release assets.");
  }
  const manifest = JSON.parse(gh("release", "download", tag, "--repo", repo, "--pattern", "latest.json", "--output", "-").toString());
  if (manifest.application !== "patina-desktop" || manifest.version !== version
    || ["windows-x86_64", "windows-aarch64"].some((key, index) =>
      manifest.platforms?.[key]?.url !== `https://github.com/${repo}/releases/download/${tag}/${installers[index]}`)) {
    throw new Error("Latest does not provide the desktop update manifest.");
  }
  return tag;
}

function sha256(bytes: Buffer) {
  return createHash("sha256").update(bytes).digest("hex");
}

function inspect(ctx: Context, version: string, desktop: string) {
  const { repo, tag, sha, gh, readAsset } = ctx;
  if (JSON.parse(gh("api", `repos/${repo}/commits/refs/tags/${tag}`).toString()).sha !== sha) {
    throw new Error("The remote tag does not match the workflow commit.");
  }
  // Only a successful, complete listing (including drafts) establishes absence.
  const pages = JSON.parse(gh("api", `repos/${repo}/releases?per_page=100`, "--paginate", "--slurp").toString());
  if (!Array.isArray(pages) || !pages.every(Array.isArray)) {
    throw new Error("Invalid GitHub release listing.");
  }
  const entries = pages.flat();
  if (!entries.every((entry) => typeof entry?.tag_name === "string")
    || !entries.some((entry) => entry.tag_name === desktop && entry.draft === false)) {
    throw new Error("Incomplete GitHub release listing.");
  }
  const releases = entries.filter((entry) => entry.tag_name === tag);
  if (releases.length > 1) throw new Error("Ambiguous release tag.");
  const expected = new Map([
    `patina-chromium-extension-v${version}.zip`,
    `patina-firefox-extension-v${version}.xpi`,
    "SHA256SUMS",
  ].map((name) => [name, sha256(readAsset(name))] as const));
  const actual = new Map<string, string>();
  let state = "new";
  if (releases.length) {
    const remote = JSON.parse(gh("release", "view", tag, "--repo", repo, "--json", "tagName,isDraft,isPrerelease,assets").toString());
    if (remote.tagName !== tag || remote.isPrerelease !== false || typeof remote.isDraft !== "boolean"
      || remote.isDraft !== releases[0].draft || !Array.isArray(remote.assets)) {
      throw new Error("Inconsistent release metadata.");
    }
    state = remote.isDraft ? "draft" : "public";
    for (const { name } of remote.assets) {
      if (!expected.has(name) || actual.has(name)) throw new Error(`unexpected release asset: ${name}`);
      actual.set(name, sha256(gh("release", "download", tag, "--repo", repo, "--pattern", name, "--output", "-")));
    }
  }
  const { conflicts, missing } = compareAssetDigests(expected, actual);
  if (conflicts.length) throw new Error(`same-name asset hash conflict: ${conflicts[0].name}`);
  return { state, missing };
}

export function runRelease(ctx: Context, phase: string, baseline?: string) {
  const { tag, repo, gh } = ctx;
  const version = versionForTag(tag);
  if (phase !== "preflight" && !baseline) throw new Error("Missing desktop Latest baseline.");
  const desktop = desktopLatest(ctx, baseline);
  const { state, missing } = inspect(ctx, version, desktop);
  if (phase === "preflight") return desktop;

  const common = [tag, "--repo", repo, "--latest=false"];
  if (phase === "upload") {
    const metadata = ["--title", `Patina Web Sync v${version}`, "--notes-file", "dist-release/release-notes.md"];
    if (state === "new") gh("release", "create", ...common, "--verify-tag", "--draft", ...metadata);
    else gh("release", "edit", ...common, ...metadata);
    desktopLatest(ctx, desktop);
    for (const name of missing) gh("release", "upload", tag, `dist-release/${name}`, "--repo", repo);
    return desktop;
  } else if (phase === "publish") {
    if (state === "new" || missing.length) throw new Error("Cannot publish an incomplete release.");
    if (state === "draft") gh("release", "edit", ...common, "--draft=false");
    const published = JSON.parse(gh("release", "view", tag, "--repo", repo, "--json", "tagName,isDraft").toString());
    if (published.tagName !== tag || published.isDraft !== false) throw new Error("Release not public.");
  } else {
    throw new Error("Unknown release phase.");
  }
  return desktopLatest(ctx, desktop);
}

if (import.meta.main) {
  const { GITHUB_REPOSITORY: repo, GITHUB_REF_NAME: tag, GITHUB_SHA: sha, GITHUB_REF, GITHUB_ACTIONS, GITHUB_EVENT_NAME } = process.env;
  if (!repo || !sha || !tag || GITHUB_REF !== `refs/tags/${tag}` || GITHUB_ACTIONS !== "true" || GITHUB_EVENT_NAME !== "push") {
    throw new Error("Expected a GitHub Actions tag push.");
  }
  const phase = process.argv[2];
  if (phase === "version") {
    console.log(`version=${versionForTag(tag)}`);
  } else {
    const desktop = runRelease({
      repo, tag, sha,
      gh: (...args) => execFileSync("gh", args, { maxBuffer: 64 * 1024 * 1024 }),
      readAsset: (name) => readFileSync(`dist-release/${name}`),
    }, phase, process.env.DESKTOP_TAG);
    if (phase === "preflight") console.log(`desktop_tag=${desktop}`);
  }
}
