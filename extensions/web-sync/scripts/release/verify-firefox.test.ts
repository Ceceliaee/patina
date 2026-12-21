import assert from "node:assert/strict";
import { crc32, deflateRawSync } from "node:zlib";
import { verifyReleaseManifest } from "./release-policy.ts";
import { amoFields, verifyFirefox } from "./verify-firefox.ts";
import { MAX_PACKAGE_BYTES } from "./zip.ts";

type File = [string, string];

// Tiny synthetic ZIP32 files exercise the same byte reader as the release, including
// compressed entries, duplicate names and disagreement between local and central names.
function archive(files: File[], compressed = false) {
  const body: Buffer[] = [];
  const directory: Buffer[] = [];
  let offset = 0;
  for (const [name, text] of files) {
    const path = Buffer.from(name);
    const data = Buffer.from(text);
    const encoded = compressed ? deflateRawSync(data) : data;
    const header = Buffer.alloc(30);
    header.writeUInt32LE(0x04034b50);
    header.writeUInt16LE(20, 4);
    header.writeUInt16LE(compressed ? 8 : 0, 8);
    header.writeUInt32LE(crc32(data), 14);
    header.writeUInt32LE(encoded.length, 18);
    header.writeUInt32LE(data.length, 22);
    header.writeUInt16LE(path.length, 26);
    const record = Buffer.alloc(46);
    record.writeUInt32LE(0x02014b50);
    header.copy(record, 6, 4);
    record.writeUInt32LE(offset, 42);
    body.push(header, path, encoded);
    directory.push(record, path);
    offset += header.length + path.length + encoded.length;
  }
  const central = Buffer.concat(directory);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50);
  end.writeUInt16LE(files.length, 8);
  end.writeUInt16LE(files.length, 10);
  end.writeUInt32LE(central.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...body, central, end]);
}

export function checkFirefoxPayload() {
  const version = "1.2.3";
  const url = "https://addons.mozilla.org/firefox/downloads/file/1234/patina-1.2.3.xpi";
  const file = { status: "public", url, hash: "sha256:" + "A".repeat(64) };
  const amo = { version, channel: "listed", file };
  assert.equal(amoFields(JSON.stringify(amo), version), url + "\n" + "a".repeat(64));
  for (const patch of [
    { version: "1.2.4" }, { channel: "unlisted" }, { file: null }, { file: { ...file, status: "disabled" } },
    { file: { ...file, url: url.replace("mozilla.org", "mozilla.org.invalid") } },
    { file: { ...file, url: [url] } }, { file: { ...file, url: url + "\nother" } },
    { file: { ...file, hash: file.hash.slice(1) } }, { file: { ...file, hash: [file.hash] } },
  ]) assert.throws(() => amoFields(JSON.stringify({ ...amo, ...patch }), version));

  const settings = { gecko: { id: "web-sync@patina.local" } };
  const permissions = ["tabs", "storage"];
  const manifest = { version, permissions, browser_specific_settings: settings };
  const background: File = ["background.js", "let value = 1"];
  const local = archive([["manifest.json", JSON.stringify(manifest)], background]);
  const formatted: File = ["manifest.json", JSON.stringify({ browser_specific_settings: settings, permissions, version }, null, 2)];
  const metadata: File[] = ["cose.sig", "manifest.mf", "mozilla.sf", "mozilla.rsa", "cose.manifest"]
    .map((file) => ["META-INF/" + file, "fixture"]);
  const signed = [background, formatted, ...metadata];
  const chromium = archive([["manifest.json", JSON.stringify({ version })]]);
  verifyReleaseManifest(chromium, "chromium", version);
  verifyReleaseManifest(archive(signed, true), "firefox", version);
  assert.throws(() => verifyReleaseManifest(archive([background]), "chromium", version), /Missing root manifest/);
  assert.throws(() => verifyReleaseManifest(chromium, "chromium", "1.2.4"), /version mismatch/);
  assert.throws(() => verifyReleaseManifest(archive(signed, true), "firefox", "1.2.4"), /version mismatch/);
  assert.throws(() => verifyReleaseManifest(chromium, "firefox", version), /Gecko id mismatch/);
  const check = (files: File[]) => verifyFirefox(local, archive(files, true), version);
  assert.equal(check(signed), 2);
  assert.throws(() => check([["background.js", "let value = 2"], formatted, ...metadata]), /differs.*background\.js/);
  assert.throws(() => check([formatted, ...metadata]), /Missing.*background\.js/);
  assert.throws(() => check([...signed, ["extra.js", ""]]), /Unexpected.*extra\.js/);
  assert.throws(() => check([...signed, ["META-INF/extra.sf", ""]]), /Unexpected.*extra\.sf/);
  assert.throws(() => check([...signed, background]), /Duplicate.*background\.js/);
  assert.throws(() => check([...signed, metadata[0]]), /Duplicate.*cose\.sig/);
  assert.throws(() => check(signed.slice(0, -1)), /Missing AMO signing file/);
  assert.throws(() => check([...signed, ["../ignored", ""]]), /Invalid extension ZIP path/);
  const modified = (delta: object) => check([["manifest.json", JSON.stringify({ ...manifest, ...delta })], background, ...metadata]);
  assert.throws(() => modified({ permissions: [...permissions, "history"] }), /differs.*manifest\.json/);
  assert.throws(() => modified({ version: "1.2.4" }), /version mismatch/);
  assert.throws(() => modified({ browser_specific_settings: {} }), /Gecko id mismatch/);
  const alias = archive(signed);
  alias[30] ^= 1;
  assert.throws(() => verifyFirefox(local, alias, version), /local header/);
  const corrupted = archive(signed);
  corrupted[30 + background[0].length] ^= 1;
  assert.throws(() => verifyFirefox(local, corrupted, version), /CRC mismatch/);
  const excessive = archive(signed, true);
  excessive.writeUInt32LE(MAX_PACKAGE_BYTES + 1, excessive.readUInt32LE(excessive.length - 6) + 24);
  assert.throws(() => verifyFirefox(local, excessive, version), /exceeds bounds/);
  assert.throws(() => verifyFirefox(archive([formatted, background], true), archive(signed), version), /compression/);
}
