import { crc32, inflateRawSync } from "node:zlib";

export type ZipEntry = { name: string; data: Buffer };

// Read the small, flat ZIP32 archives used by the release pipeline, never extract to disk.
export const MAX_PACKAGE_BYTES = 16 * 1024 * 1024;

export function zipEntries(bytes: Buffer, format: "unsigned" | "amo" = "unsigned"): ZipEntry[] {
  if (bytes.length > MAX_PACKAGE_BYTES) throw new Error("Extension package exceeds 16 MiB.");
  let end = -1;
  for (let i = bytes.length - 22; i >= Math.max(0, bytes.length - 65_557); i -= 1) {
    if (bytes.readUInt32LE(i) === 0x06054b50 && i + 22 + bytes.readUInt16LE(i + 20) === bytes.length) {
      end = i;
      break;
    }
  }
  if (end < 0) throw new Error("ZIP end record is missing.");
  const count = bytes.readUInt16LE(end + 10);
  const directory = bytes.readUInt32LE(end + 16);
  if (bytes.readUInt32LE(end + 4) !== 0 || bytes.readUInt16LE(end + 8) !== count
    || directory + bytes.readUInt32LE(end + 12) !== end) throw new Error("Invalid ZIP directory bounds.");

  let offset = directory;
  let remaining = MAX_PACKAGE_BYTES;
  const names = new Set<string>();
  const entries: ZipEntry[] = [];
  for (let entry = 0; entry < count; entry += 1) {
    if (offset + 46 > end || bytes.readUInt32LE(offset) !== 0x02014b50) throw new Error("Invalid ZIP directory entry.");
    const flags = bytes.readUInt16LE(offset + 8);
    const method = bytes.readUInt16LE(offset + 10);
    const checksum = bytes.readUInt32LE(offset + 16);
    const compressed = bytes.readUInt32LE(offset + 20);
    const size = bytes.readUInt32LE(offset + 24);
    const nameLength = bytes.readUInt16LE(offset + 28);
    const rawName = bytes.subarray(offset + 46, offset + 46 + nameLength);
    const name = rawName.toString("utf8");
    const local = bytes.readUInt32LE(offset + 42);
    offset += 46 + nameLength + bytes.readUInt16LE(offset + 30) + bytes.readUInt16LE(offset + 32);
    if (offset > end || !/^[\w./-]+$/.test(name) || name.split("/").some((part) => !part || part === "." || part === "..")) {
      throw new Error("Invalid extension ZIP path.");
    }
    if (names.has(name)) throw new Error("Duplicate ZIP entry: " + name);
    names.add(name);
    if ((flags & 1) || (method !== 0 && !(format === "amo" && method === 8))) {
      throw new Error("Unsupported ZIP compression or encryption: " + name);
    }
    if (local + 30 > directory || bytes.readUInt32LE(local) !== 0x04034b50
      || bytes.readUInt16LE(local + 6) !== flags || bytes.readUInt16LE(local + 8) !== method
      || bytes.readUInt16LE(local + 26) !== nameLength
      || !rawName.equals(bytes.subarray(local + 30, local + 30 + nameLength))) {
      throw new Error("ZIP local header does not match the directory: " + name);
    }
    const start = local + 30 + nameLength + bytes.readUInt16LE(local + 28);
    if (size > remaining || start + compressed > directory) throw new Error("ZIP entry exceeds bounds: " + name);
    remaining -= size;
    const encoded = bytes.subarray(start, start + compressed);
    const data = method === 0 ? encoded : inflateRawSync(encoded, { maxOutputLength: Math.max(size, 1) });
    if (data.length !== size || crc32(data) !== checksum) throw new Error("ZIP entry size or CRC mismatch: " + name);
    entries.push({ name, data });
  }
  if (offset !== end) throw new Error("Unexpected ZIP directory data.");
  return entries;
}
