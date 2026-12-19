// Shared by the source catalog, release validation and published R2 catalog.
// This module is loaded in isolated CI jobs, so it uses only built-in APIs.
export const INDEX_LIMIT = 128 * 1024;
const U64_MAX = 0xffff_ffff_ffff_ffffn;
const utf8 = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });

// A reviver alone sees the last occurrence of a duplicate field. Once the
// grammar is checked, each colon outside a string must correspond to one key.
export function parseJson(raw) {
  const text = typeof raw === 'string' ? raw : utf8.decode(raw);
  let keys = 0;
  const value = JSON.parse(text, (key, item, context) => {
    if (item && typeof item === 'object' && !Array.isArray(item)) keys += Object.keys(item).length;
    if (typeof item !== 'number') return item;
    if (!/^-?\d+$/.test(context.source)) {
      if (['api', 'schema', 'revision'].includes(key)) throw new Error('Expected integer field');
      return item;
    }
    return Number.isSafeInteger(item) ? item : BigInt(context.source);
  });
  for (const token of text.matchAll(/"(?:[^"\\]|\\.)*"|:/g)) {
    if (token[0] === ':') keys--;
  }
  if (keys !== 0) throw new Error('Duplicate JSON field');
  return value;
}

function slugOf(id) {
  const slug = typeof id === 'string' && /^patina\.([a-z][a-z0-9-]{0,47})$/.exec(id)?.[1];
  if (!slug || slug.endsWith('-') || /^(con|prn|aux|nul|com[1-9]|lpt[1-9])$/.test(slug)) {
    throw new Error('Invalid plugin ID');
  }
  return slug;
}

function components(version) {
  if (typeof version === 'string' && version.length <= 40 &&
      /^(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}$/.test(version)) {
    const parts = version.split('.').map(BigInt);
    if (parts.every(n => n <= U64_MAX)) return parts;
  }
  throw new Error('Invalid stable version');
}

export function compareVersions(a, b) {
  const left = components(a);
  const right = components(b);
  for (let i = 0; i < 3; i++) {
    if (left[i] !== right[i]) return left[i] < right[i] ? -1 : 1;
  }
  return 0;
}

export function parseTag(tag) {
  const match = typeof tag === 'string' && /^plugin-([a-z][a-z0-9-]{0,47})-v([0-9.]+)$/.exec(tag);
  if (!match) throw new Error('Invalid plugin release tag');
  const [, name, version] = match;
  const id = 'patina.' + name;
  slugOf(id);
  components(version);
  return { name, id, version };
}

export function entry(slug, { id, version, name, api, requires_service = false }) {
  if (slugOf(id) !== slug) throw new Error('Invalid plugin ID for directory');
  components(version);
  if (typeof name !== 'string' || !name.trim() || Buffer.byteLength(name) > 100 ||
      /[\p{Cc}\p{Cs}\p{Bidi_Control}]/u.test(name)) {
    throw new Error('Invalid name for ' + id);
  }
  if (!Number.isInteger(api) || api < 1 || api > 255) throw new Error('Invalid API for ' + id);
  if (typeof requires_service !== 'boolean') throw new Error('Invalid requires_service for ' + id);
  // Match the signed manifest's default and keep free catalog entries unchanged.
  const item = { id, version, name, api };
  if (requires_service) item.requires_service = true;
  return item;
}

function fields(item, expected) {
  if (!item || typeof item !== 'object' || Array.isArray(item) ||
      Object.keys(item).length !== expected.length || !expected.every(k => Object.hasOwn(item, k))) {
    throw new Error('Unexpected catalog fields');
  }
}

function rows(items, expected, optional = []) {
  if (!Array.isArray(items) || items.length > 256) throw new Error('Invalid catalog list');
  const result = new Map();
  for (const item of items) {
    fields(item, [...expected, ...optional.filter(key => item?.[key] !== undefined)]);
    slugOf(item.id);
    if (result.has(item.id)) throw new Error('Duplicate plugin entry');
    result.set(item.id, item);
  }
  return result;
}

function read(raw) {
  if (Buffer.byteLength(raw) > INDEX_LIMIT) throw new Error('Catalog exceeds 128 KiB');
  return parseJson(raw);
}

export function parseSource(raw) {
  const data = read(raw);
  fields(data, ['schema', 'plugins']);
  if (data.schema !== 1) throw new Error('Invalid source catalog');
  for (const item of rows(data.plugins, ['id', 'version', 'name', 'api'], ['requires_service']).values()) {
    entry(slugOf(item.id), item);
  }
  return data;
}

function validate(data) {
  fields(data, ['schema', 'revision', 'plugins', 'withdrawn']);
  if (data.schema !== 2 || typeof data.revision !== 'bigint' || data.revision < 1n || data.revision > U64_MAX) {
    throw new Error('Invalid published catalog revision or schema');
  }
  const blocked = rows(data.withdrawn, ['id', 'through']);
  for (const removal of blocked.values()) components(removal.through);
  for (const item of rows(data.plugins, ['id', 'version', 'name', 'api', 'sha256'], ['requires_service']).values()) {
    entry(slugOf(item.id), item);
    if (typeof item.sha256 !== 'string' || !/^[0-9a-f]{64}$/.test(item.sha256)) {
      throw new Error('Invalid archive digest');
    }
    if (blocked.has(item.id) && compareVersions(item.version, blocked.get(item.id).through) <= 0) {
      throw new Error('Withdrawn version still listed');
    }
  }
  return data;
}

export function parseSnapshot(raw) {
  const data = read(raw);
  if (Number.isSafeInteger(data?.revision)) data.revision = BigInt(data.revision);
  return validate(data);
}

export function encodeSnapshot(data) {
  validate(data);
  // Keep revisions numeric on the wire, including values above JS's safe integer range.
  const copy = { ...data, revision: JSON.rawJSON(data.revision.toString()) };
  const raw = Buffer.from(JSON.stringify(copy, null, 2) + '\n');
  if (raw.length > INDEX_LIMIT) throw new Error('Catalog exceeds 128 KiB');
  return raw;
}
