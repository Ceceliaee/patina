import { readFile, stat } from "node:fs/promises";
import { isDeepStrictEqual } from "node:util";
import { MAX_PACKAGE_BYTES, zipEntries } from "./zip.ts";

// The preceding AMO lookup binds the exact XPI digest to the public listed version.
// Keep the exact signing envelopes observed in the published Firefox 0.2.1 XPI.
const signingFiles = new Set([
  "META-INF/manifest.mf", "META-INF/mozilla.sf", "META-INF/mozilla.rsa",
  "META-INF/cose.manifest", "META-INF/cose.sig",
]);

function manifest(bytes: Buffer, version: string) {
  const parsed = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  if (parsed?.version !== version) throw new Error("Firefox manifest version mismatch.");
  if (parsed?.browser_specific_settings?.gecko?.id !== "web-sync@patina.local") {
    throw new Error("Firefox Gecko id mismatch.");
  }
  return parsed;
}

export function verifyFirefox(unsigned: Buffer, signed: Buffer, version: string) {
  const built = zipEntries(unsigned);
  const fromAmo = new Map(zipEntries(signed, "amo").map(({ name, data }) => [name, data]));
  if (!built.some(({ name }) => name === "manifest.json") || built.some(({ name }) => signingFiles.has(name))) {
    throw new Error("Expected an unsigned Firefox package with a root manifest.");
  }
  for (const name of signingFiles) {
    if (!fromAmo.get(name)?.length) throw new Error("Missing AMO signing file: " + name);
    fromAmo.delete(name);
  }
  for (const { name, data } of built) {
    const actual = fromAmo.get(name);
    if (!actual) throw new Error("Missing Firefox XPI file: " + name);
    const matches = name === "manifest.json"
      ? isDeepStrictEqual(manifest(data, version), manifest(actual, version))
      : data.equals(actual);
    if (!matches) throw new Error("Firefox XPI differs from the tagged package: " + name);
    fromAmo.delete(name);
  }
  if (fromAmo.size) throw new Error("Unexpected Firefox XPI file: " + fromAmo.keys().next().value);
  return built.length;
}

async function packageBytes(path: string) {
  if ((await stat(path)).size > MAX_PACKAGE_BYTES) throw new Error("Firefox package exceeds 16 MiB.");
  return readFile(path);
}

if (import.meta.main) {
  const version = process.argv[2];
  if (process.argv.length !== 3 || !/^\d+\.\d+\.\d+(?:\.\d+)?$/.test(version)) {
    throw new Error("Expected a Firefox extension version.");
  }
  const base = "dist/extensions/firefox/patina-firefox-extension-v" + version;
  const count = verifyFirefox(await packageBytes(base + ".zip"), await packageBytes(base + ".xpi"), version);
  console.log("AMO Firefox XPI matches all " + count + " files in the tagged package.");
}
