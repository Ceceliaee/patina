// Shared by the source catalog, release validation and published R2 catalog.
// This module is loaded in isolated CI jobs, so it uses only built-in APIs.
export const INDEX_LIMIT = 128 * 1024;
const U64_MAX = 0xffff_ffff_ffff_ffffn;
const utf8 = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });

export type Plugin = { id: string; version: string; name: string; api: number; requires_service?: boolean };
export type Release = Plugin & { sha256: string };
export type Withdrawal = { id: string; through: string };
export type Snapshot = { schema: 2; revision: bigint; plugins: Release[]; withdrawn: Withdrawal[] };

// Keep generated and published catalogs in the same locale-independent order.
export function byId(a: { id: string }, b: { id: string }) {
  return a.id === b.id ? 0 : a.id < b.id ? -1 : 1;
}

// Node 24 supports lossless JSON numbers ahead of the ES2024 library types.
declare const JSON: {
  parse(text: string, reviver: (key: string, value: unknown, context: { source?: string }) => unknown): unknown;
  rawJSON(text: string): unknown;
  stringify: typeof globalThis.JSON.stringify;
};

function record(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === 'object' && !Array.isArray(value);
}

// A reviver alone sees the last occurrence of a duplicate field. Once the
// grammar is checked, each colon outside a string must correspond to one key.
export function parseJson(raw: string | Uint8Array) {
  const text = typeof raw === 'string' ? raw : utf8.decode(raw);
  let keys = 0;
  const value = JSON.parse(text, (key, item, context) => {
    if (record(item)) keys += Object.keys(item).length;
    if (typeof item !== 'number') return item;
    if (context.source === undefined) throw new Error('Missing JSON number source');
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
  if (!record(value)) throw new Error('Expected a JSON object');
  return value;
}

function slugOf(id: unknown) {
  const slug = typeof id === 'string' && /^patina\.([a-z][a-z0-9-]{0,47})$/.exec(id)?.[1];
  if (!slug || slug.endsWith('-') || /^(con|prn|aux|nul|com[1-9]|lpt[1-9])$/.test(slug)) {
    throw new Error('Invalid plugin ID');
  }
  return slug;
}

function components(version: unknown) {
  if (typeof version === 'string' && version.length <= 40 &&
      /^(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}$/.test(version)) {
    const parts = version.split('.').map(BigInt);
    if (parts.every(n => n <= U64_MAX)) return parts;
  }
  throw new Error('Invalid stable version');
}

export function compareVersions(a: string, b: string) {
  const left = components(a);
  const right = components(b);
  for (let i = 0; i < 3; i++) {
    if (left[i] !== right[i]) return left[i] < right[i] ? -1 : 1;
  }
  return 0;
}

export function parseTag(tag: string | undefined) {
  const match = typeof tag === 'string' && /^plugin-([a-z][a-z0-9-]{0,47})-v([0-9.]+)$/.exec(tag);
  if (!match) throw new Error('Invalid plugin release tag');
  const [, name, version] = match;
  const id = 'patina.' + name;
  slugOf(id);
  components(version);
  return { name, id, version };
}

export function entry(slug: string, { id, version, name, api, requires_service = false }: Record<string, unknown>): Plugin {
  if (typeof id !== 'string' || slugOf(id) !== slug) throw new Error('Invalid plugin ID for directory');
  if (typeof version !== 'string') throw new Error('Invalid stable version');
  components(version);
  if (typeof name !== 'string' || !name.trim() || Buffer.byteLength(name) > 100 ||
      /[\p{Cc}\p{Cs}\p{Bidi_Control}]/u.test(name)) {
    throw new Error('Invalid name for ' + id);
  }
  if (typeof api !== 'number' || !Number.isInteger(api) || api < 1 || api > 255) throw new Error('Invalid API for ' + id);
  if (typeof requires_service !== 'boolean') throw new Error('Invalid requires_service for ' + id);
  // Match the signed manifest's default and keep free catalog entries unchanged.
  const item: Plugin = { id, version, name, api };
  if (requires_service) item.requires_service = true;
  return item;
}

function fields(item: unknown, expected: string[]): asserts item is Record<string, unknown> {
  if (!record(item) ||
      Object.keys(item).length !== expected.length || !expected.every(k => Object.hasOwn(item, k))) {
    throw new Error('Unexpected catalog fields');
  }
}

function rows(items: unknown, expected: string[], optional: string[] = []) {
  if (!Array.isArray(items) || items.length > 256) throw new Error('Invalid catalog list');
  const result = new Map<string, Record<string, unknown>>();
  for (const item of items) {
    if (!record(item)) throw new Error('Unexpected catalog fields');
    fields(item, [...expected, ...optional.filter(key => item[key] !== undefined)]);
    if (typeof item.id !== 'string') throw new Error('Invalid plugin ID');
    slugOf(item.id);
    if (result.has(item.id)) throw new Error('Duplicate plugin entry');
    result.set(item.id, item);
  }
  return result;
}

function read(raw: string | Uint8Array) {
  if (Buffer.byteLength(raw) > INDEX_LIMIT) throw new Error('Catalog exceeds 128 KiB');
  return parseJson(raw);
}

function validateSource(data: unknown): asserts data is { schema: 1; plugins: Plugin[] } {
  fields(data, ['schema', 'plugins']);
  if (data.schema !== 1) throw new Error('Invalid source catalog');
  for (const item of rows(data.plugins, ['id', 'version', 'name', 'api'], ['requires_service']).values()) {
    entry(slugOf(item.id), item);
  }
}

export function parseSource(raw: string | Uint8Array) {
  const data = read(raw);
  validateSource(data);
  return data;
}

function validate(data: unknown): asserts data is Snapshot {
  fields(data, ['schema', 'revision', 'plugins', 'withdrawn']);
  if (data.schema !== 2 || typeof data.revision !== 'bigint' || data.revision < 1n || data.revision > U64_MAX) {
    throw new Error('Invalid published catalog revision or schema');
  }
  const blocked = new Map<string, string>();
  for (const [id, { through }] of rows(data.withdrawn, ['id', 'through'])) {
    if (typeof through !== 'string') throw new Error('Invalid stable version');
    components(through);
    blocked.set(id, through);
  }
  for (const item of rows(data.plugins, ['id', 'version', 'name', 'api', 'sha256'], ['requires_service']).values()) {
    const { id, version } = entry(slugOf(item.id), item);
    if (typeof item.sha256 !== 'string' || !/^[0-9a-f]{64}$/.test(item.sha256)) {
      throw new Error('Invalid archive digest');
    }
    const floor = blocked.get(id);
    if (floor && compareVersions(version, floor) <= 0) {
      throw new Error('Withdrawn version still listed');
    }
  }
}

export function parseSnapshot(raw: string | Uint8Array) {
  const data = read(raw);
  if (typeof data.revision === 'number' && Number.isSafeInteger(data.revision)) data.revision = BigInt(data.revision);
  validate(data);
  return data;
}

export function encodeSnapshot(data: Snapshot) {
  validate(data);
  // Keep revisions numeric on the wire, including values above JS's safe integer range.
  const copy = { ...data, revision: JSON.rawJSON(data.revision.toString()) };
  const raw = Buffer.from(JSON.stringify(copy, null, 2) + '\n');
  if (raw.length > INDEX_LIMIT) throw new Error('Catalog exceeds 128 KiB');
  return raw;
}
