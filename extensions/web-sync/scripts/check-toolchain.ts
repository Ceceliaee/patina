import assert from "node:assert/strict";
import { readFile, readdir } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const REPO_ROOT = dirname(dirname(fileURLToPath(import.meta.url)));
const EXPECTED_WORKFLOWS = [
  ".github/workflows/extension-verify.yml",
  ".github/workflows/extension-packages.yml",
  ".github/workflows/extension-release.yml",
] as const;

function fail(message: string): never {
  console.error(`Toolchain check failed. ${message}`);
  process.exit(1);
}

const nodeVersion = (await readFile(join(REPO_ROOT, ".node-version"), "utf8")).trim();
if (!/^\d+\.\d+\.\d+$/.test(nodeVersion)) {
  fail(`.node-version must contain an exact X.Y.Z version; found ${nodeVersion || "(empty)"}.`);
}

const packageJson = JSON.parse(await readFile(join(REPO_ROOT, "package.json"), "utf8")) as {
  private?: boolean;
  packageManager?: string;
  engines?: { node?: string; pnpm?: string };
  devEngines?: {
    runtime?: { name?: string; version?: string; onFail?: string };
    packageManager?: { name?: string; version?: string; onFail?: string };
  };
  devDependencies?: Record<string, string>;
  dependencies?: Record<string, string>;
  optionalDependencies?: Record<string, string>;
  scripts?: Record<string, string>;
};

if (packageJson.private !== true) fail("package.json must keep the extension private.");
if (packageJson.engines?.node !== nodeVersion || process.versions.node !== nodeVersion) {
  fail(`Node and package.json engines.node must equal ${nodeVersion}. Running ${process.versions.node}.`);
}
const pnpmVersion = packageJson.engines.pnpm;
if (!pnpmVersion || !/^\d+\.\d+\.\d+$/.test(pnpmVersion) || packageJson.packageManager !== `pnpm@${pnpmVersion}`) {
  fail("packageManager and engines.pnpm must agree on the exact pnpm X.Y.Z version.");
}
const actualManager = process.env.npm_config_user_agent?.split(" ")[0];
if (actualManager !== `pnpm/${pnpmVersion}`) {
  fail(`Run this check through pnpm ${pnpmVersion}. Found ${actualManager ?? "no package manager"}.`);
}
if (
  packageJson.devEngines?.runtime?.name !== "node"
  || packageJson.devEngines.runtime.version !== nodeVersion
  || packageJson.devEngines.runtime.onFail !== "error"
) {
  fail("package.json devEngines.runtime must enforce the exact .node-version value.");
}
if (
  packageJson.devEngines?.packageManager?.name !== "pnpm"
  || packageJson.devEngines.packageManager.version !== pnpmVersion
  || packageJson.devEngines.packageManager.onFail !== "error"
) {
  fail("package.json devEngines.packageManager must enforce engines.pnpm.");
}

const files = await readdir(REPO_ROOT);
for (const folder of ["src", "scripts", "locales"]) {
  const paths = await readdir(join(REPO_ROOT, folder), { recursive: true });
  const script = paths.find((path) => /\.[cm]?jsx?$/.test(path));
  if (script) fail(`Use TypeScript in ${folder}. JavaScript belongs in dist/ only: ${script}.`);
}
if (!files.includes("pnpm-lock.yaml")) fail("Missing pnpm-lock.yaml.");
for (const oldLock of ["package-lock.json", "npm-shrinkwrap.json"]) {
  if (files.includes(oldLock)) fail(`Remove the obsolete ${oldLock}.`);
}
const config = await readFile(join(REPO_ROOT, "pnpm-workspace.yaml"), "utf8");
if (!/^verifyDepsBeforeRun: false$/m.test(config) || !/^engineStrict: true$/m.test(config)) {
  fail("pnpm-workspace.yaml must enforce engines and keep installs explicit.");
}

// The no-install packaging job has no YAML dependency. Compare the direct
// specifiers in pnpm's root importers. Frozen installs verify the full graph.
const lock = (await readFile(join(REPO_ROOT, "pnpm-lock.yaml"), "utf8")).replaceAll("\r\n", "\n");
const importers = [...lock.matchAll(/^importers:\n+  \.:\n((?: {4}.*\n)+)/gm)].map((m) => m[1]).join("");
for (const group of ["packageManagerDependencies", "dependencies", "devDependencies", "optionalDependencies"] as const) {
  const section = importers.match(new RegExp(`^    ${group}:\\n((?: {6}.+\\n)+)`, "m"))?.[1] ?? "";
  const specs = [...section.matchAll(/^      '?([^' :\n]+)'?:\n        specifier: (.+)$/gm)];
  const actual = Object.fromEntries(specs.map((m) => [m[1], m[2]]));
  const expected: Record<string, string> = group === "packageManagerDependencies" ? { pnpm: pnpmVersion } : packageJson[group] ?? {};
  assert.deepEqual(actual, expected, `pnpm-lock.yaml ${group} must match package.json`);
}

const nodeTypes = packageJson.devDependencies?.["@types/node"] ?? "";
const nodeMajor = nodeVersion.split(".")[0];
if (!new RegExp(`^\\^?${nodeMajor}(?:\\.|$)`).test(nodeTypes)) {
  fail(`@types/node must use Node ${nodeMajor}; found ${nodeTypes || "(missing)"}.`);
}

for (const [name, command] of Object.entries(packageJson.scripts ?? {})) {
  if (/\b(?:npm|npx)\b/.test(command)) fail(`package script ${name} still invokes npm or npx.`);
  if (command.includes("--experimental-strip-types")) {
    fail(`package script ${name} still uses --experimental-strip-types.`);
  }
}

const bootstrapPath = ".github/scripts/setup-web-sync-pnpm.mjs";
const bootstrap = await readFile(join(REPO_ROOT, "../..", bootstrapPath), "utf8");
if (!bootstrap.split(/\r?\n/).includes(`const version = "${pnpmVersion}";`)
  || !bootstrap.includes('npm, "install", "--prefix", prefix, "--no-save", "--no-package-lock", "--ignore-scripts", "--no-audit", "--no-fund"')
  || !bootstrap.includes('`@pnpm/exe.${target}@${version}`')) {
  fail("The isolated CI bootstrap must install the pinned native pnpm CLI.");
}

function checkWorkflow(workflow: string, content: string) {
  const verify = workflow.endsWith("/extension-verify.yml");
  const release = workflow.endsWith("/extension-release.yml");
  const steps = content.split(/\n      - name:/);
  const setup = steps.filter((step) => step.includes("uses: actions/setup-node@"));
  assert.equal(setup.length, release ? 2 : 1, `${workflow}: Web Sync Node setup count`);
  assert.doesNotMatch(content, /\b(?:npm|npx)\b|package-lock\.json|^\s*cache(?:-dependency-path)?:/m, workflow);
  for (const step of setup) {
    assert.ok(step.includes("uses: actions/setup-node@820762786026740c76f36085b0efc47a31fe5020 # v7\n")
      && step.includes("package-manager-cache: false\n"), workflow);
    assert.ok(step.includes("node-version-file: extensions/web-sync/.node-version\n") && !/node-version:/.test(step), workflow);
  }
  const install = steps.filter((step) => step.includes(`run: node "$GITHUB_WORKSPACE/${bootstrapPath}"\n`));
  assert.equal(install.length, 1, `${workflow}: pnpm bootstrap count`);
  assert.ok(install[0].includes("shell: bash\n        working-directory: ${{ runner.temp }}\n"), workflow);
  const commands = content.split("\n").map((line) => line.trim().replace(/^run: /, "")).filter((line) => /^pnpm\b/.test(line));
  if (verify) {
    assert.match(content, /^  workflow_call:$/m, workflow);
    assert.doesNotMatch(content, /^  (?:push|pull_request|workflow_run|workflow_dispatch):|^ +if:/m, workflow);
    assert.deepEqual(commands, ["pnpm install --frozen-lockfile", "pnpm run check"], workflow);
    for (const step of steps.filter((s) => s.includes("run: pnpm "))) {
      assert.ok(step.includes("working-directory: extensions/web-sync\n"), workflow);
    }
  } else if (release) {
    assert.ok(content.includes("defaults:\n  run:\n    working-directory: extensions/web-sync\n"), workflow);
    assert.equal(commands[0], "pnpm install --frozen-lockfile", workflow);
  } else {
    assert.match(content, /^  workflow_call:\n  workflow_dispatch:$/m, workflow);
    assert.doesNotMatch(content, /^  (?:push|pull_request|workflow_run):/m, workflow);
    assert.deepEqual(commands, ["pnpm run check:toolchain", "pnpm run i18n:generate", "pnpm run check:package-determinism"], workflow);
    assert.ok(content.includes("working-directory: extensions/web-sync\n")
      && content.includes("pnpm_config_verify_deps_before_run: 'false'\n"), workflow);
  }
}

for (const workflow of EXPECTED_WORKFLOWS) {
  const content = (await readFile(join(REPO_ROOT, "../..", workflow), "utf8")).replaceAll("\r\n", "\n");
  checkWorkflow(workflow, content);
  for (const [from, to] of [
    ["node-version-file: extensions/web-sync/.node-version", "node-version: 24"],
    ["  workflow_call:", "  push:"],
    ["pnpm run ", "npm run "],
    ["package-manager-cache: false", "cache-dependency-path: extensions/web-sync/package-lock.json"],
    ["pnpm install --frozen-lockfile", "npm ci"],
    ["pnpm install --frozen-lockfile", "pnpm install"],
    ["working-directory: ${{ runner.temp }}", "working-directory: ."],
    [`node "$GITHUB_WORKSPACE/${bootstrapPath}"`, `node $GITHUB_WORKSPACE/${bootstrapPath}`],
  ]) {
    if (content.includes(from)) {
      assert.throws(() => checkWorkflow(workflow, content.replace(from, to)), { name: "AssertionError" });
    }
  }
}

for (const readmePath of ["README.md", "README.zh-CN.md"]) {
  const readme = await readFile(join(REPO_ROOT, readmePath), "utf8");
  const expectedNode = `[Node.js](https://nodejs.org/) ${nodeVersion}`;
  const expectedPnpm = `pnpm ${pnpmVersion}`;
  if (!readme.includes(expectedNode) || !readme.includes(expectedPnpm)) {
    fail(`${readmePath} must document the exact ${expectedNode} / ${expectedPnpm} toolchain.`);
  }
}

console.log(`Toolchain check passed: Node ${nodeVersion}, pnpm ${pnpmVersion}.`);
