import { readFile, stat } from "node:fs/promises";
import { isDeepStrictEqual } from "node:util";
import { readManifest } from "./release-policy.ts";
import { MAX_PACKAGE_BYTES, zipEntries } from "./zip.ts";

// The preceding AMO lookup binds the exact XPI digest to the public listed version.
// Keep the exact signing envelopes observed in the published Firefox 0.2.1 XPI.
const signingFiles = new Set([
  "META-INF/manifest.mf", "META-INF/mozilla.sf", "META-INF/mozilla.rsa",
  "META-INF/cose.manifest", "META-INF/cose.sig",
]);

export function amoFields(text: string, version: string) {
  const metadata: {
    version?: unknown;
    channel?: unknown;
    file?: { status?: unknown; url?: unknown; hash?: unknown };
  } | null = JSON.parse(text);
  if (metadata?.version !== version) throw new Error("AMO version mismatch.");
  if (metadata.channel !== "listed" || metadata.file?.status !== "public") {
    throw new Error("The Firefox version is not public and listed.");
  }
  const { url, hash } = metadata.file;
  if (typeof url !== "string" ||
      !/^https:\/\/addons\.mozilla\.org\/firefox\/downloads\/file\/\d+\/[A-Za-z0-9._+-]+\.xpi$/.test(url)) {
    throw new Error("AMO returned an unexpected XPI URL.");
  }
  if (typeof hash !== "string" || !/^sha256:[0-9a-f]{64}$/i.test(hash)) throw new Error("AMO returned an invalid SHA-256.");
  return `${url}\n${hash.slice(7).toLowerCase()}`;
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
      ? isDeepStrictEqual(readManifest(data, "firefox", version), readManifest(actual, "firefox", version))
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
  const [version, flag, metadata] = process.argv.slice(2);
  if (!/^\d+\.\d+\.\d+(?:\.\d+)?$/.test(version)) {
    throw new Error("Expected a Firefox extension version.");
  }
  if (process.argv.length === 5 && flag === "--metadata") {
    console.log(amoFields(await readFile(metadata, "utf8"), version));
  } else if (process.argv.length === 3) {
    const base = "dist/extensions/firefox/patina-firefox-extension-v" + version;
    const count = verifyFirefox(await packageBytes(base + ".zip"), await packageBytes(base + ".xpi"), version);
    console.log("AMO Firefox XPI matches all " + count + " files in the tagged package.");
  } else {
    throw new Error("Expected VERSION [--metadata FILE].");
  }
}
