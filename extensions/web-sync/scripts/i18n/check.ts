import { checkGeneratedOutputs, prepareTarget, targets } from "../runtime.ts";
import { reviewManifest } from "../../locales/review-manifest.ts";
import { SUPPORTED_LOCALES } from "../../locales/registry.ts";
import { localeContentHash, validateRegistry } from "./model.ts";
import { validateCopyReview } from "./review-policy.ts";

const errors = validateRegistry();
for (const locale of SUPPORTED_LOCALES) {
  const review = reviewManifest[locale];
  const actualHash = localeContentHash(locale);
  errors.push(...validateCopyReview(locale, review, actualHash, false));
}

if (errors.length > 0) {
  console.error("Localization check failed:");
  for (const error of errors) console.error(`- ${error}`);
  process.exit(1);
}
for (const target of targets) await prepareTarget(target);
await checkGeneratedOutputs();
console.log("Localization schema, review, and generated output checks passed.");
