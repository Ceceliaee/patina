import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { canonicalChecksumText, compareAssetDigests, releaseNotesFor } from "./release/release-policy.ts";
import { runRelease, versionForTag } from "./release/github-release.ts";
import { checkFirefoxPayload } from "./release/verify-firefox.test.ts";

checkFirefoxPayload();

const draft = "## [Unreleased]\n\n- Draft\n";
const notes = "## [1.2.3.4] - 2024-02-29\n\nRelease: Ready\n\n- Item\n";
const prior = "## [1.2.3] - 2023-01-01\nRelease: Earlier\n";
const sample = draft + notes + prior;
assert.equal(releaseNotesFor(sample.replaceAll("\n", "\r\n"), "1.2.3.4", true), "Release: Ready\n\n- Item");
assert.equal(releaseNotesFor(sample, "1.2.3"), "Release: Earlier");
assert.equal(releaseNotesFor(sample, "1.2.4", true), "Candidate 1.2.4 (not yet released)\n\n- Draft");
assert.throws(() => releaseNotesFor(sample, "1.2.4"));
for (const invalid of [prior, "## [Unreleased]\n" + prior, draft + draft + prior]) {
  assert.throws(() => releaseNotesFor(invalid, "1.2.4", true));
}
for (const invalid of [
  notes + notes, notes.replace("2024", "2023"), notes.replace("02-29", "13-01"),
  notes.replace("Ready", "TBD."), notes.replace("Ready", "待定。"), notes.replace("Ready", " "),
  notes.replace("Ready", "Ready\nRelease: Again"), notes.replace("Release:", "## Added\nRelease:"),
]) {
  assert.throws(() => releaseNotesFor(draft + invalid + prior, "1.2.3.4", true));
}

const ROOT = dirname(dirname(fileURLToPath(import.meta.url)));
const workspace = join(ROOT, "../..");
const workflow = (await readFile(join(workspace, ".github/workflows/extension-release.yml"), "utf8")).replaceAll("\r\n", "\n");
const desktop = await readFile(join(workspace, ".github/workflows/desktop-release.yml"), "utf8");
const updater = JSON.parse(await readFile(join(workspace, "crates/updater/config.json"), "utf8"));
const helper = await readFile(join(ROOT, "scripts/release/github-release.ts"), "utf8");
const errors: string[] = [];
for (const required of [
  "permissions:\n  contents: read", "concurrency:", "cancel-in-progress: false",
  "defaults:\n  run:\n    working-directory: extensions/web-sync\n",
  "actions/upload-artifact@cf430e030ddbb5b0abf93d22962f4752f3646cd9",
  "actions/download-artifact@9000827ccba6bdab643e8b6fd33ac0654aef8333",
  "path: extensions/web-sync/dist-release/\n", "path: extensions/web-sync/dist-release\n",
  "subject-path: extensions/web-sync/dist-release/patina-chromium-extension-v${{ needs.build.outputs.version }}.zip",
  "subject-path: extensions/web-sync/dist-release/patina-firefox-extension-v${{ needs.build.outputs.version }}.xpi",
  "SHA256SUMS", "gh release download", "gh attestation verify",
  '--source-digest "$GITHUB_SHA" --source-ref "$GITHUB_REF"',
  '--signer-workflow "$GITHUB_REPOSITORY/.github/workflows/extension-release.yml"',
  'TAG="$GITHUB_REF_NAME"', "Release tag or title mismatch",
  "node scripts/release/github-release.ts version",
  'mapfile -t AMO < "$FIELDS"', 'curl --fail --silent --show-error --location "${AMO[0]}" --output "$XPI"',
  'ACTUAL_NAMES="$(gh release view "$TAG" --repo "$GITHUB_REPOSITORY" --json assets --jq',
]) {
  if (!workflow.includes(required)) errors.push(`extension-release.yml is missing required contract: ${required}`);
}
for (const forbidden of ["overwrite_files: true", "--clobber", "extension:firefox:sign", "workflow_dispatch:", "gh release delete", "releases/tags/", "--latest=true"]) {
  if (workflow.includes(forbidden) || helper.includes(forbidden)) errors.push(`Forbidden release behavior: ${forbidden}`);
}
const gateCommands = [
  'test "$(git rev-parse "${GITHUB_REF}^{commit}")" = "$GITHUB_SHA"',
  'git merge-base --is-ancestor "$GITHUB_SHA" HEAD',
  'cargo xtask release verify-commit extension "$GITHUB_SHA"',
];
const verifyFirefox = 'node scripts/release/verify-firefox.ts "$VERSION"';
const buildCommands = [
  "pnpm install --frozen-lockfile",
  "pnpm run check:versions ${{ steps.release.outputs.version }}",
  "pnpm run check",
  "pnpm run check:i18n:release",
  "pnpm run release:notes ${{ steps.release.outputs.version }}",
  "pnpm run extension:chromium:package",
  "pnpm run extension:firefox:package",
  'node scripts/release/verify-firefox.ts "$VERSION" --metadata "$METADATA" > "$FIELDS"',
  'echo "${AMO[1]}  $XPI" | sha256sum --check --strict',
  verifyFirefox,
  'pnpm run release:checksums dist-release "$VERSION"',
  'pnpm run release:verify-assets dist-release "$VERSION"',
];
const verifyDownload = "node scripts/release-assets.ts verify dist-release ${{ needs.build.outputs.version }}";
const verifyRemote = 'node scripts/release-assets.ts verify remote-verify "$VERSION"';

function checkCommands(source: string) {
  const [gateJob, buildJob, publishJob] = source.split(/\n  (?:build|publish):\n/);
  const commands = (text: string) => text.split("\n").map((line) => line.trim().replace(/^run: /, ""));
  assert.doesNotMatch(source, /\b(?:npm|npx)\b|package-lock\.json|^\s*cache(?:-dependency-path)?:/m);
  assert.doesNotMatch(gateJob, /: write\b|actions\/setup-node@|\bpnpm\b/);
  for (const guard of [
    "  gate:\n", "actions: read", "ref: refs/heads/main", "fetch-depth: 0", "persist-credentials: false",
    "working-directory: .\n        run: rustup toolchain install --no-self-update",
    "working-directory: .\n        env:\n          GH_TOKEN: ${{ github.token }}",
  ]) assert.ok(gateJob.includes(guard), `Missing release gate guard: ${guard}`);
  assert.ok(gateJob.includes(["set -euo pipefail", ...gateCommands].join("\n          ") + "\n"));
  assert.match(buildJob, /^    needs: gate$/m);
  assert.match(publishJob, /^    needs: build$/m);
  assert.deepEqual(commands(buildJob).filter((line) =>
    /^pnpm\b/.test(line) || line.includes("sha256sum --check") || line.includes("scripts/release/verify-firefox.ts")
  ), buildCommands);
  assert.ok(buildJob.indexOf(verifyFirefox) < buildJob.indexOf("Collect and verify release assets"));
  assert.doesNotMatch(publishJob, /\bpnpm\b|actions\/cache@/);
  assert.deepEqual(commands(publishJob).filter((line) => line.startsWith("node scripts/release-assets.ts ")),
    [verifyDownload, verifyRemote]);
  return { build: buildJob, publish: publishJob };
}
const { build, publish } = checkCommands(workflow);
assert.throws(() => checkCommands(workflow.replace("ref: refs/heads/main", "ref: ${{ github.sha }}")));
assert.throws(() => checkCommands(workflow.replace("needs: gate", "")));
assert.throws(() => checkCommands(workflow.replace(verifyFirefox, verifyFirefox + " || true")));
for (const command of [...gateCommands, ...buildCommands, verifyDownload, verifyRemote]) {
  assert.throws(() => checkCommands(workflow.replace(`${command}\n`, "\n")), `Cannot omit ${command}`);
  if (command.startsWith("pnpm run ")) {
    assert.throws(() => checkCommands(workflow.replace(`${command}\n`, `${command.slice(1)}\n`)), command);
  }
}
assert.throws(() => checkCommands(workflow.replace(verifyRemote, 'node scripts/release-assets.ts verify -- remote-verify "$VERSION"')));
assert.throws(() => checkCommands(workflow.replace(verifyDownload, `pnpm install\n        run: ${verifyDownload}`)));
for (const job of [build, publish]) {
  for (const required of [
    "uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1",
    "ref: ${{ github.sha }}", "fetch-depth: 0", "persist-credentials: false",
    'test "$(git rev-parse HEAD)" = "$GITHUB_SHA"', 'test "$(git rev-parse "${GITHUB_REF}^{commit}")" = "$GITHUB_SHA"',
    "node-version-file: extensions/web-sync/.node-version", "package-manager-cache: false",
  ]) assert.ok(job.includes(required), `Missing job guard: ${required}`);
}
assert.doesNotMatch(build, /: write\b/);
assert.deepEqual(publish.match(/[\w-]+: write\b/g), ["contents: write", "id-token: write", "attestations: write", "artifact-metadata: write"]);
assert.equal(publish.split("uses: actions/attest@1e69f48acb82d1966a394da916b4c1698aa569d6").length - 1, 2);
assert.equal(publish.split("DESKTOP_TAG: ${{ steps.preflight.outputs.desktop_tag }}").length - 1, 2);
let previous = -1;
for (const step of [
  verifyDownload, "node scripts/release/github-release.ts preflight",
  "Attest Chromium ZIP", "Attest Firefox XPI", "gh attestation verify", "node scripts/release/github-release.ts upload",
  "Verify published release assets", verifyRemote, "node scripts/release/github-release.ts publish",
]) {
  const index = publish.indexOf(step);
  assert.ok(index > previous, `Missing or out-of-order release step: ${step}`);
  previous = index;
}

// This small matcher covers the two workflows' numeric tag globs only.
function tags(text: string) {
  const patterns = text.match(/    tags:\r?\n((?:      - "[^"]+"\r?\n)+)/)?.[1] ?? "";
  const globs = [...patterns.matchAll(/"([^"]+)"/g)].map((m) =>
    new RegExp(`^${m[1].replaceAll(".", "\\.").replaceAll("*", ".*")}$`));
  return (tag: string) => globs.some((pattern) => pattern.test(tag));
}
const extensionTag = tags(workflow);
const desktopTag = tags(desktop);
for (const version of ["0.2.1", "11.22.33.44"]) {
  const tag = `web-sync-v${version}`;
  assert.ok(extensionTag(tag) && !desktopTag(tag));
  assert.equal(versionForTag(tag), version);
}
for (const tag of ["v2.1.0", "v2.1.0-beta.1"]) assert.ok(desktopTag(tag) && !extensionTag(tag));
for (const tag of ["v0.2.1", "sync-v1.2.3", "web-sync-1.2.3", "web-sync-v1.2", "web-sync-v1.2.3.4.5",
  "web-sync-v1.2.x", "web-sync-v1.2.3-rc.1", "web-sync-v1.2.3+build", "web-sync-v1.2.3/other"]) {
  assert.ok(!extensionTag(tag), tag);
  assert.throws(() => versionForTag(tag));
}

const expected = new Map([["same.zip", "aaa"], ["missing.xpi", "bbb"], ["conflict.zip", "ccc"]]);
const actual = new Map([["same.zip", "AAA"], ["conflict.zip", "ddd"]]);
const comparison = compareAssetDigests(expected, actual);
if (comparison.matching.join() !== "same.zip") errors.push("Release digest policy must recognize byte-identical assets.");
if (comparison.missing.join() !== "missing.xpi") errors.push("Release digest policy must identify missing assets.");
if (comparison.conflicts[0]?.name !== "conflict.zip") errors.push("Release digest policy must reject hash conflicts.");
if (comparison.unexpected.length !== 0) errors.push("Release digest policy reported a false unexpected asset.");

const allSame = compareAssetDigests(new Map([["a.zip", "aaa"]]), new Map([["a.zip", "AAA"]]));
if (allSame.matching.join() !== "a.zip" || allSame.missing.length || allSame.conflicts.length || allSame.unexpected.length) {
  errors.push("Release digest policy must accept an exact byte-identical rerun.");
}
const absentRelease = compareAssetDigests(new Map([["a.zip", "aaa"], ["b.xpi", "bbb"]]), new Map());
if (absentRelease.missing.join() !== "a.zip,b.xpi") errors.push("A missing release must require every expected asset.");
const unexpected = compareAssetDigests(new Map([["a.zip", "aaa"]]), new Map([["a.zip", "aaa"], ["a (1).zip", "aaa"]]));
if (unexpected.unexpected.join() !== "a (1).zip") errors.push("Release digest policy must reject near-name and unexpected assets.");

const canonical = canonicalChecksumText(new Map([["z.xpi", "BBB"], ["a.zip", "AAA"]]));
if (canonical !== "aaa  a.zip\nbbb  z.xpi\n") errors.push("SHA256SUMS must be lowercase and filename-sorted.");
for (const invalid of [
  "aaa  a.zip\n",
  "aaa  a.zip\nbbb  z.xpi\nccc  extra.zip\n",
  "bbb  z.xpi\naaa  a.zip\n",
  "aaa  a.zip\nccc  z.xpi\n",
]) {
  if (invalid === canonical) errors.push("Checksum negative fixture unexpectedly matched canonical content.");
}

// Exercise the same preflight, recovery and publish commands as CI without any network or filesystem writes.
const repo = "Ceceliaee/patina";
const tag = "web-sync-v1.2.3";
const sha = "a".repeat(40);
const desktopVersion = "2.1.0";
const desktopTagName = `v${desktopVersion}`;
const desktopUrl = `https://github.com/${repo}/releases/download/${desktopTagName}/`;
assert.equal(updater.endpoints[0], `https://github.com/${repo}/releases/latest/download/latest.json`);
const binaries = ["patina-chromium-extension-v1.2.3.zip", "patina-firefox-extension-v1.2.3.xpi", "SHA256SUMS"];
const installers = ["Patina_2.1.0_x64-setup.exe", "Patina_2.1.0_arm64-setup.exe"];
const json = (value: unknown) => Buffer.from(JSON.stringify(value));
const readAsset = (name: string) => {
  assert.ok(binaries.includes(name));
  return Buffer.from(`fixture ${name}`);
};

function simulate(start: "new" | "draft" | "public", fault = "") {
  const writes: string[] = [];
  const assets = new Map<string, Buffer>();
  if (start === "draft") assets.set(binaries[0], readAsset(binaries[0]));
  if (start === "public") for (const name of binaries) assets.set(name, readAsset(name));
  if (fault === "hash") assets.set(binaries[0], Buffer.from("different"));
  if (fault === "extra") assets.set("latest.json", Buffer.alloc(1));
  if (fault === "version") assets.set("patina-firefox-extension-v1.2.4.xpi", Buffer.alloc(1));
  let state = start;
  let latest = desktopTagName;
  function gh(...args: string[]) {
    const [command, action, target] = args;
    if (command === "api") {
      if (action === `repos/${repo}/releases/latest`) {
        const names = [...installers, "latest.json", "SHA256SUMS.txt"];
        if (fault === "mixed") names.push(binaries[0]);
        return json({ tag_name: latest, draft: false, prerelease: false, assets: names.map((name) => ({ name })) });
      }
      if (action === `repos/${repo}/commits/refs/tags/${tag}`) return json({ sha: fault === "sha" ? "b".repeat(40) : sha });
      assert.equal(action, `repos/${repo}/releases?per_page=100`);
      assert.ok(args.includes("--paginate") && args.includes("--slurp"));
      if (fault === "listing") throw new Error("listing unavailable");
      if (fault === "malformed") return json({ message: "error" });
      if (fault === "empty") return json([[]]);
      const entry = { tag_name: tag, draft: state === "draft" };
      return json([[{ tag_name: desktopTagName, draft: false }], state === "new" ? [] : fault === "duplicate" ? [entry, entry] : [entry]]);
    }
    assert.equal(command, "release");
    assert.equal(args[args.indexOf("--repo") + 1], repo);
    assert.ok(!args.includes("--clobber"));
    if (target === desktopTagName) {
      assert.equal(action, "download");
      assert.equal(args[args.indexOf("--pattern") + 1], "latest.json");
      return json({
        application: updater.application,
        version: desktopVersion,
        platforms: {
          "windows-x86_64": { url: desktopUrl + (fault === "url" ? binaries[0] : installers[0]) },
          "windows-aarch64": { url: desktopUrl + installers[1] },
        },
      });
    }
    assert.equal(target, tag);
    if (action === "view") {
      if (fault === "view") throw new Error("draft lookup failed");
      assert.notEqual(state, "new");
      return json({ tagName: tag, isDraft: state === "draft", isPrerelease: false, assets: [...assets.keys()].map((name) => ({ name })) });
    }
    if (action === "download") {
      if (fault === "download") throw new Error("download failed");
      return assets.get(args[args.indexOf("--pattern") + 1])!;
    }
    if (action === "upload") {
      assert.notEqual(state, "new");
      const name = args[3].replace(/^dist-release\//, "");
      assert.ok(!assets.has(name));
      assets.set(name, readAsset(name));
      writes.push("upload");
    } else {
      assert.ok(args.includes("--latest=false"));
      if (action === "create") {
        assert.equal(state, "new");
        assert.ok(args.includes("--draft") && args.includes("--verify-tag"));
        state = "draft";
        writes.push("create");
      } else {
        assert.equal(action, "edit");
        assert.notEqual(state, "new");
        if (args.includes("--draft=false")) {
          assert.equal(state, "draft");
          assert.equal(assets.size, binaries.length);
          state = "public";
          writes.push("publish");
        } else {
          writes.push("edit");
        }
      }
      if (fault === `latest-${writes.at(-1)}`) latest = tag;
    }
    return Buffer.alloc(0);
  }
  const ctx = { repo, tag, sha, gh, readAsset };
  const preflight = () => runRelease(ctx, "preflight");
  const full = () => {
    const baseline = preflight();
    assert.equal(writes.length, 0);
    assert.equal(baseline, desktopTagName);
    runRelease(ctx, "upload", baseline);
    assert.equal(runRelease(ctx, "publish", baseline), desktopTagName);
    assert.equal(state, "public");
    assert.equal(latest, desktopTagName);
  };
  return { full, preflight, writes, ctx };
}

for (const [start, operations] of [
  ["new", ["create", "upload", "upload", "upload", "publish"]],
  ["draft", ["edit", "upload", "upload", "publish"]],
  ["public", ["edit"]],
] as const) {
  const mock = simulate(start);
  mock.full();
  assert.deepEqual(mock.writes, operations);
  mock.writes.splice(0);
  mock.full();
  assert.deepEqual(mock.writes, ["edit"]);
}
for (const [fault, reason] of [
  ["mixed", /desktop release assets/], ["url", /desktop update manifest/], ["extra", /unexpected release asset/],
  ["version", /unexpected release asset/], ["hash", /same-name asset hash conflict/], ["sha", /workflow commit/],
  ["listing", /listing unavailable/], ["malformed", /Invalid GitHub release listing/], ["duplicate", /Ambiguous release tag/],
  ["view", /draft lookup failed/], ["download", /download failed/], ["empty", /Incomplete GitHub release listing/],
] as const) {
  const mock = simulate("draft", fault);
  assert.throws(mock.full, reason);
  assert.deepEqual(mock.writes, []);
}
for (const [start, phase] of [["new", "create"], ["draft", "edit"], ["draft", "publish"], ["public", "edit"]] as const) {
  const mock = simulate(start, `latest-${phase}`);
  assert.throws(mock.full, /GitHub Latest/);
  assert.equal(mock.writes.at(-1), phase);
}
const incomplete = simulate("draft");
assert.throws(() => runRelease(incomplete.ctx, "publish", incomplete.preflight()), /incomplete release/);
assert.deepEqual(incomplete.writes, []);

if (errors.length > 0) {
  console.error("Release workflow check failed:");
  for (const error of errors) console.error(`- ${error}`);
  process.exit(1);
}
console.log("Web Sync release isolation, immutability and recovery checks passed.");
