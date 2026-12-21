import { crc32, inflateRawSync } from 'node:zlib';

// pack-tool writes a seekable, single-disk ZIP with at most 64 entries.
// Only inspect a digest-pinned archive. Never extract paths or run a plugin.
export function readManifest(zip: Buffer, id: string, limit: number): Buffer {
  function invalid(): never { throw new Error('Invalid plugin ZIP or manifest'); }
  const end = zip.length - 22;
  if (end < 0 || zip.readUInt32LE(end) !== 0x06054b50 ||
      zip.readUInt32LE(end + 4) !== 0 || zip.readUInt16LE(end + 20) !== 0) invalid();
  const count = zip.readUInt16LE(end + 10);
  const directory = zip.readUInt32LE(end + 16);
  if (count > 64 || count !== zip.readUInt16LE(end + 8) ||
      directory + zip.readUInt32LE(end + 12) !== end) invalid();

  let cursor = directory;
  let nextLocal = 0;
  let manifest: Buffer | undefined;
  const names = new Set<string>();
  for (let i = 0; i < count; ++i) {
    const header = cursor;
    if (header + 46 > end || zip.readUInt32LE(header) !== 0x02014b50) invalid();
    const local = zip.readUInt32LE(header + 42);
    const length = zip.readUInt16LE(header + 28);
    cursor += 46 + length + zip.readUInt16LE(header + 30) + zip.readUInt16LE(header + 32);
    // The producer writes entries in order, with no encryption or data descriptors.
    if (cursor > end || local !== nextLocal || local + 30 > directory ||
        zip.readUInt32LE(local) !== 0x04034b50 || (zip.readUInt16LE(local + 6) & ~0x806) ||
        !zip.subarray(header + 8, header + 30).equals(zip.subarray(local + 6, local + 28))) invalid();
    const path = zip.subarray(header + 46, header + 46 + length);
    if (!path.equals(zip.subarray(local + 30, local + 30 + length))) invalid();
    const name = path.toString('utf8');
    if (names.has(name) || name.includes('\\') || name.includes('\0')) invalid();
    names.add(name);
    const start = local + 30 + length + zip.readUInt16LE(local + 28);
    nextLocal = start + zip.readUInt32LE(header + 20);
    if (nextLocal > directory) invalid();
    if (name !== id + '/manifest.json') continue;

    const method = zip.readUInt16LE(header + 10);
    const size = zip.readUInt32LE(header + 24);
    if (size > limit || ![0, 8].includes(method)) invalid();
    const bytes = zip.subarray(start, nextLocal);
    manifest = method === 8 ? inflateRawSync(bytes, { maxOutputLength: limit }) : bytes;
    if (manifest.length !== size || crc32(manifest) !== zip.readUInt32LE(header + 16)) invalid();
  }
  if (cursor !== end || nextLocal !== directory || !manifest) invalid();
  return manifest;
}
