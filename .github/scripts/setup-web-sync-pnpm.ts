import { execFileSync } from "node:child_process";
import { appendFileSync, mkdtempSync } from "node:fs";
import { dirname, join } from "node:path";

const version = "12.30.1";
const target = `${process.platform}-${process.arch}`;
if (!["linux-x64", "win32-x64"].includes(target)) throw new Error(`Unsupported Web Sync runner ${target}`);
const { RUNNER_TEMP, GITHUB_PATH } = process.env;
if (!RUNNER_TEMP || !GITHUB_PATH) throw new Error("Expected RUNNER_TEMP and GITHUB_PATH");

// Run setup-node's bundled npm directly, bypassing cmd.exe and the checkout's npm configuration.
const windows = process.platform === "win32";
const npm = join(dirname(process.execPath), windows ? "." : "../lib", "node_modules/npm/bin/npm-cli.js");
const prefix = mkdtempSync(join(RUNNER_TEMP, "web-sync-pnpm-"));
const env = Object.fromEntries(Object.entries(process.env).filter(([key]) => !/^npm_config_/i.test(key)));
execFileSync(process.execPath, [
  npm, "install", "--prefix", prefix, "--no-save", "--no-package-lock", "--ignore-scripts", "--no-audit", "--no-fund",
  `@pnpm/exe.${target}@${version}`,
], { cwd: prefix, env, stdio: "inherit" });

const bin = join(prefix, "node_modules/@pnpm", `exe.${target}`);
const cli = join(bin, windows ? "pnpm.exe" : "pnpm");
const actual = execFileSync(cli, ["--version"], { cwd: prefix, env, encoding: "utf8" }).trim();
if (actual !== version) throw new Error(`Expected pnpm ${version}, got ${actual}`);
appendFileSync(GITHUB_PATH, `${bin}\n`);
