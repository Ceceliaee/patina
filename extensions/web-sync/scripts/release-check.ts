import pkg from "../package.json" with { type: "json" };
import { check, runScript } from "./check.ts";

const version = (process.argv[2] ?? pkg.version).replace(/^v/, "");
if (process.argv.length > 3 || !/^\d+\.\d+\.\d+(?:\.\d+)?$/.test(version)) {
  console.error("Release check failed. Expected pnpm run release:check [X.Y.Z or X.Y.Z.N].");
  process.exit(1);
}

runScript("check:versions", version);
check();
runScript("release:notes:candidate", version);
runScript("extension:chromium:package");
runScript("extension:firefox:package");
runScript("check:package-determinism");
console.log(`Local release candidate check passed for ${version}.`);
