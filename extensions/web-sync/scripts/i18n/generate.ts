import { checkGeneratedOutputs, prepareTarget, targets } from "../runtime.ts";

if (process.argv.includes("--write")) {
  for (const target of targets) await prepareTarget(target);
}
const count = await checkGeneratedOutputs();
console.log(`Verified ${count} generated browser files.`);
