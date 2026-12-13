import { spawnSync } from "node:child_process";
import { join } from "node:path";
import pkg from "../package.json" with { type: "json" };

// Reuse the individual package scripts without passing pnpm.exe to Node or invoking a shell.
export function runScript(name: keyof typeof pkg.scripts, ...args: string[]) {
  for (const step of pkg.scripts[name].split(" && ")) {
    const [runtime, ...command] = step.split(" ");
    if (runtime === "tsc") command.unshift("node_modules/typescript/bin/tsc");
    else if (runtime !== "node" || !/^scripts\/[\w/-]+\.ts$/.test(command[0])) {
      throw new Error(`Expected a direct Node script for ${name}.`);
    }
    if (command.slice(1).some((arg) => !/^[\w-]+$/.test(arg))) throw new Error(`Invalid arguments for ${name}.`);
    const result = spawnSync(process.execPath, [...command, ...args], {
      cwd: join(import.meta.dirname, ".."),
      stdio: "inherit",
    });
    if (result.error) throw result.error;
    if (result.status !== 0) process.exit(result.status ?? 1);
  }
}

export function check() {
  for (const name of [
    "check:toolchain", "check:types", "check:versions", "check:i18n:self-test", "check:i18n", "check:parity",
    "check:ui-accessibility", "extension:chromium:check", "extension:firefox:check", "extension:firefox:lint",
    "check:runtime-privacy", "check:store-assets", "check:release-workflow",
  ] as const) runScript(name);
}

if (import.meta.main) check();
