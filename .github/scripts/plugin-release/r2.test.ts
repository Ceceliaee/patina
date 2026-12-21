import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test, { type TestContext } from 'node:test';
import { crc32, deflateRawSync } from 'node:zlib';
import type { Release, Withdrawal } from './catalog.ts';
import { publish, type Run } from './r2.ts';
import { readManifest } from './zip.ts';

const CATALOG = 'plugins/catalog.json';
const FOCUS = 'plugins/focus/0.5.0/patina.focus.zip';
const ASSET = 'plugins/quick-note/1.2.3/patina.quick-note.zip';
const BASE = 'https://downloads.ceceliaee.com/';
const ORIGIN = readFileSync(join(import.meta.dirname, '../../../plugins/origin.txt'));
const digest = (bytes: Buffer) => createHash('sha256').update(bytes).digest('hex');
const json = (value: unknown) => Buffer.from(JSON.stringify(value));
const catalog = (plugins: Release[] = [], revision = 2, withdrawn: Withdrawal[] = []) =>
  json({ schema: 2, revision, plugins, withdrawn });

function readCatalog(bytes: Buffer | undefined): { plugins: Release[] } {
  assert.ok(bytes, 'Missing catalog');
  return JSON.parse(bytes.toString());
}

// Minimal seekable ZIP fixtures with local and central records, as written by pack-tool.
function zip(entries: [string, Buffer][], method = 8) {
  const files = [], directory = [];
  let offset = 0;
  for (const [name, bytes] of entries) {
    const path = Buffer.from(name);
    const body = method === 8 ? deflateRawSync(bytes) : bytes;
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(method, 8);
    local.writeUInt32LE(crc32(bytes), 14);
    local.writeUInt32LE(body.length, 18);
    local.writeUInt32LE(bytes.length, 22);
    local.writeUInt16LE(path.length, 26);
    const header = Buffer.alloc(46);
    header.writeUInt32LE(0x02014b50);
    local.copy(header, 6, 4, 30);
    header.writeUInt32LE(offset, 42);
    files.push(local, path, body);
    directory.push(header, path);
    offset += local.length + path.length + body.length;
  }
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50);
  end.writeUInt16LE(entries.length, 8);
  end.writeUInt16LE(entries.length, 10);
  end.writeUInt32LE(Buffer.concat(directory).length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...files, ...directory, end]);
}

function fixture(slug: string, version: string, name: string): [Release, Buffer] {
  const id = 'patina.' + slug;
  const item = { id, version, name, api: 8 };
  const bytes = zip([[id + '/manifest.json', json({ ...item, entry: 'panel' })], [id + '/plugin.wasm', Buffer.from('wasm')]]);
  return [{ ...item, sha256: digest(bytes) }, bytes];
}

const [RELEASE, ZIP] = fixture('quick-note', '1.2.3', '便签');
const [OTHER, OTHER_ZIP] = fixture('focus', '0.5.0', 'Focus');
const REMOVED = { id: RELEASE.id, through: RELEASE.version };

function fixtureR2(t: TestContext) {
  const root = mkdtempSync(join(tmpdir(), 'patina-test-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const { sha256, ...entry } = RELEASE;
  mkdirSync(join(root, 'incoming'));
  const write = (file: string, bytes: string | Buffer) => writeFileSync(join(root, file), bytes);
  write('incoming/' + entry.id + '.zip', ZIP);
  write('origin.txt', ORIGIN);
  write('main-catalog.json', json({ schema: 1, plugins: [entry] }));
  const objects = new Map<string, Buffer>([[CATALOG, catalog([], 1)]]);
  const env = {
    R2_ACCOUNT_ID: 'a'.repeat(32), R2_BUCKET: 'patina-releases',
    AWS_ACCESS_KEY_ID: 'test', AWS_SECRET_ACCESS_KEY: 'test', PATH: '',
  };
  const writes: string[] = [], reads: string[] = [], delays: number[] = [];
  const ok = (data: unknown) => ({ status: 0, stdout: json(data) });
  const fixture = { env, objects, reads, writes, delays, execute, write };
  const mock: typeof fixture & {
    race?: Buffer | null; afterPut?: Buffer; failure?: string | null;
    status?: number; badRead?: string | null; conflicts?: boolean;
  } = fixture;
  function execute(operation = 'publish', changes: NodeJS.ProcessEnv = {}) {
    const tag = ['publish', 'withdraw'].includes(operation) ? 'plugin-quick-note-v1.2.3' : '';
    const push = operation === 'publish';
    return publish({
      ...env, OPERATION: operation, TARGET_TAG: tag,
      GITHUB_EVENT_NAME: push ? 'push' : 'workflow_dispatch',
      GITHUB_REF: push ? 'refs/tags/' + tag : 'refs/heads/main',
      ENTRY: JSON.stringify(entry), SHA256: sha256, ...changes,
    }, { root, run, wait: async ms => { delays.push(ms); } });
  }
  const run: Run = (program, args, options) => {
    const arg = (flag: string) => {
      const index = args.indexOf(flag);
      assert.ok(index >= 0 && index + 1 < args.length, 'Expected argument after ' + flag);
      return args[index + 1];
    };
    const last = args.at(-1);
    assert.ok(last);
    if (program === 'curl') {
      assert.equal(args[0], '--disable');
      assert.deepEqual(options.env, { PATH: '' });
      assert.ok(!args.includes('--location'));
      assert.equal(arg('--proto'), '=https');
      assert.equal(arg('--write-out'), '%{http_code}');
      assert.ok(last.startsWith(BASE));
      const key = last.slice(BASE.length);
      assert.equal(arg('--max-filesize'), key === CATALOG ? '131072' : '8388608');
      reads.push(key);
      const bytes = objects.get(key);
      assert.ok(bytes, key);
      writeFileSync(arg('--output'), key === mock.badRead ? 'wrong' : bytes);
      return ok(mock.status ?? 200);
    }
    assert.equal(program, 'aws');
    assert.equal(arg('--endpoint-url'), 'https://' + env.R2_ACCOUNT_ID + '.r2.cloudflarestorage.com');
    assert.equal(arg('--bucket'), 'patina-releases');
    const action = arg('s3api');
    if (action === 'list-objects-v2') {
      assert.equal(arg('--prefix'), 'plugins/');
      assert.equal(arg('--max-keys'), '1');
      assert.ok(args.includes('--no-paginate'));
      return ok({ KeyCount: objects.size, IsTruncated: false });
    }
    const key = arg('--key');
    assert.ok([CATALOG, ASSET, FOCUS].includes(key));
    if (action === 'get-object') {
      assert.equal(arg('--range'), key.endsWith('.zip') ? 'bytes=0-8388608' : 'bytes=0-131072');
      const bytes = objects.get(key);
      if (!bytes) return { status: 1, stderr: mock.failure ?? '(NoSuchKey)' };
      writeFileSync(last, bytes);
      return ok({ ETag: '"' + digest(bytes) + '"' });
    }
    assert.equal(action, 'put-object');
    assert.equal(arg('--content-type'), key === CATALOG ? 'application/json' : 'application/zip');
    if (key === CATALOG) {
      assert.equal(arg('--cache-control'), 'no-cache');
      if (mock.race) {
        objects.set(key, mock.race);
        mock.race = null;
      }
      if (mock.conflicts) return { status: 1, stderr: 'ConditionalRequestConflict' };
    }
    if (args.includes('--if-none-match')) {
      assert.equal(arg('--if-none-match'), '*');
      if (objects.has(key)) return { status: 1, stderr: 'PreconditionFailed' };
    } else {
      assert.equal(key, CATALOG);
      assert.ok(args.includes('--if-match'));
      const prior = objects.get(key);
      if (!prior || arg('--if-match') !== '"' + digest(prior) + '"') return { status: 1, stderr: '412' };
    }
    objects.set(key, readFileSync(arg('--body')));
    if (key === CATALOG && mock.afterPut) objects.set(key, mock.afterPut);
    writes.push(key);
    return ok({});
  };
  return mock;
}

test('only explicit initialization can create revision one in an empty prefix', async t => {
  const mock = fixtureR2(t);
  const { objects, writes, execute } = mock;
  objects.clear();
  for (const op of ['verify', 'publish', 'withdraw']) await assert.rejects(execute(op), /Missing R2 catalog/);
  mock.failure = '(AccessDenied)';
  await assert.rejects(execute('initialize'), /get-object failed/);
  mock.failure = null;
  objects.set(ASSET, ZIP);
  await assert.rejects(execute('initialize'), /history/);
  assert.deepEqual(writes, []);
  objects.clear();
  assert.equal(await execute('initialize'), 1n);
  assert.deepEqual(readCatalog(objects.get(CATALOG)), readCatalog(catalog([], 1)));
  await execute('initialize');
  assert.deepEqual(writes, [CATALOG]);
});

test('a racing initializer never overwrites an existing catalog', async t => {
  const mock = fixtureR2(t);
  mock.objects.clear();
  mock.race = catalog([OTHER], 3);
  assert.equal(await mock.execute('initialize'), 3n);
  assert.deepEqual(mock.writes, []);
  assert.deepEqual(mock.objects.get(CATALOG), catalog([OTHER], 3));
});

test('publish a ZIP once, then promote the catalog and preserve it on retries', async t => {
  const { execute, writes, reads, objects } = fixtureR2(t);
  assert.equal(await execute(), 2n);
  assert.deepEqual(reads, [ASSET, CATALOG]);
  assert.deepEqual(objects.get(ASSET), ZIP);
  assert.deepEqual(readCatalog(objects.get(CATALOG)), readCatalog(catalog([RELEASE])));
  assert.equal(await execute(), 2n);
  assert.equal(await execute('initialize'), 2n);
  assert.deepEqual(writes, [ASSET, CATALOG]);
});

test('a public ZIP failure keeps the previous catalog and a retry only writes missing objects', async t => {
  const mock = fixtureR2(t);
  mock.badRead = ASSET;
  await assert.rejects(mock.execute(), /readback mismatch/);
  assert.deepEqual(mock.objects.get(CATALOG), catalog([], 1));
  mock.badRead = CATALOG;
  await assert.rejects(mock.execute(), /readback mismatch/);
  mock.badRead = null;
  await mock.execute();
  assert.deepEqual(mock.writes, [ASSET, CATALOG]);
});

test('verification checks every public ZIP and the index without repairing or accepting redirects', async t => {
  const mock = fixtureR2(t);
  mock.objects.set(CATALOG, catalog([OTHER, RELEASE]));
  mock.objects.set(FOCUS, OTHER_ZIP);
  mock.objects.set(ASSET, ZIP);
  await mock.execute('verify');
  assert.deepEqual(mock.reads, [FOCUS, ASSET, CATALOG]);
  mock.status = 302;
  await assert.rejects(mock.execute('verify'), /download failed/);
  mock.status = 200;
  mock.objects.delete(ASSET);
  await assert.rejects(mock.execute('verify'), /Missing published ZIP/);
  assert.deepEqual(mock.writes, []);
  await mock.execute();
  assert.deepEqual(mock.writes, [ASSET]);
});

test('withdrawal works even for missing assets and cannot be reversed by a retry', async t => {
  const { execute, writes, reads, objects } = fixtureR2(t);
  objects.set(CATALOG, catalog([RELEASE]));
  assert.equal(await execute('withdraw'), 3n);
  assert.equal(await execute('withdraw'), 3n);
  assert.deepEqual(readCatalog(objects.get(CATALOG)), readCatalog(catalog([], 3, [REMOVED])));
  await assert.rejects(execute(), /withdrawn/);
  assert.deepEqual(reads, [CATALOG, CATALOG]);
  assert.deepEqual(writes, [CATALOG]);
});

test('concurrent edits are merged on a fresh revision without reviving withdrawn packages', async t => {
  const mock = fixtureR2(t);
  mock.race = catalog([OTHER]);
  assert.equal(await mock.execute(), 3n);
  assert.deepEqual(readCatalog(mock.objects.get(CATALOG)).plugins, [OTHER, RELEASE]);
  assert.deepEqual(mock.delays, [100]);
  const blocked = fixtureR2(t);
  blocked.race = catalog([], 3, [REMOVED]);
  await assert.rejects(blocked.execute(), /withdrawn/);
  assert.deepEqual(blocked.writes, [ASSET]);
  assert.deepEqual(blocked.objects.get(CATALOG), catalog([], 3, [REMOVED]));
});

test('conditional conflicts are bounded, ordinary failures do not retry', async t => {
  const mock = fixtureR2(t);
  mock.conflicts = true;
  await assert.rejects(mock.execute(), /did not settle/);
  assert.deepEqual(mock.delays, [100, 200, 400, 800, 1600]);
  assert.deepEqual(mock.writes, [ASSET]);
});

test('a concurrent publish after PUT must retain our edit and advance the revision', async t => {
  const other = fixtureR2(t);
  other.afterPut = catalog([OTHER, RELEASE], 3);
  assert.equal(await other.execute(), 3n);
  assert.deepEqual(other.writes, [ASSET, CATALOG]);
  assert.deepEqual(other.delays, [100]);
  for (const bad of [catalog([OTHER], 3), catalog([OTHER, RELEASE], 2), catalog([], 1)]) {
    const mock = fixtureR2(t);
    mock.afterPut = bad;
    await assert.rejects(mock.execute(), /readback mismatch/);
    assert.deepEqual(mock.delays, []);
  }
});

test('a different ZIP, changed artifact, or mismatched manifest cannot advance the catalog', async t => {
  const { objects, execute, write, writes } = fixtureR2(t);
  objects.set(ASSET, Buffer.from('wrong'));
  await assert.rejects(execute(), /ZIP digest/);
  await assert.rejects(execute('publish', { SHA256: '0'.repeat(64) }), /ZIP digest/);
  write('incoming/patina.quick-note.zip', OTHER_ZIP);
  await assert.rejects(execute('publish', { SHA256: OTHER.sha256 }), /Invalid plugin ZIP/);
  const [, different] = fixture('quick-note', '1.2.3', 'Other');
  write('incoming/patina.quick-note.zip', different);
  await assert.rejects(execute('publish', { SHA256: digest(different) }), /Manifest differs/);
  assert.deepEqual(writes, []);
});

test('publish and readback require the same purchase flag in the manifest and catalog', async t => {
  const { execute, write, writes, objects } = fixtureR2(t);
  const { sha256, ...free } = RELEASE;
  const paid = { ...free, requires_service: true };
  const bytes = zip([[paid.id + '/manifest.json', json(paid)]]);
  const path = 'incoming/' + paid.id + '.zip';
  write(path, bytes);
  await assert.rejects(execute('publish', { SHA256: digest(bytes) }), /Manifest differs/);
  write('main-catalog.json', json({ schema: 1, plugins: [paid] }));
  write(path, ZIP);
  const ENTRY = JSON.stringify(paid);
  await assert.rejects(execute('publish', { ENTRY, SHA256: sha256 }), /Manifest differs/);
  assert.deepEqual(writes, []);
  write(path, bytes);
  await execute('publish', { ENTRY, SHA256: digest(bytes) });
  assert.deepEqual(readCatalog(objects.get(CATALOG)).plugins, [{ ...paid, sha256: digest(bytes) }]);
  await execute('verify');
  objects.set(CATALOG, catalog([{ ...free, sha256: digest(bytes) }]));
  await assert.rejects(execute('verify'), /Manifest differs/);
});

test('public verification uses the pinned plugin origin even with a desktop mirror in the environment', async t => {
  const { execute, reads, writes } = fixtureR2(t);
  assert.equal(ORIGIN.toString().trimEnd() + '/', BASE);
  await execute('verify', { R2_PUBLIC_BASE_URL: 'https://desktop.r2.dev' });
  assert.deepEqual(reads, [CATALOG]);
  assert.deepEqual(writes, []);
});

test('invalid snapshots and mismatched endpoint configurations never write', async t => {
  const { execute, write, writes, objects } = fixtureR2(t);
  for (const raw of [catalog([RELEASE], 2, [REMOVED]), catalog([], 0), catalog([OTHER, OTHER]),
    json({ schema: 1, plugins: [] }), Buffer.alloc(131073, ' ')]) {
    objects.set(CATALOG, raw);
    await assert.rejects(execute());
  }
  objects.clear();
  await assert.rejects(execute('initialize', { R2_BUCKET: 'wrong-bucket' }), /endpoint mismatch/);
  objects.set(CATALOG, catalog([], 1));
  for (const origin of ['', 'http://downloads.ceceliaee.com', 'https://other.r2.dev', BASE + 'extra',
    'https://downloads.ceceliaee.com.evil.invalid', 'https://example@downloads.ceceliaee.com',
    'https://downloads.ceceliaee.com:443', 'https://bad.path.ceceliaee.com', BASE + '\n' + BASE]) {
    write('origin.txt', origin);
    await assert.rejects(execute(), /endpoint mismatch/);
  }
  assert.deepEqual(writes, []);
});

test('ZIP reader bounds inflation and rejects duplicates, corruption and truncation', () => {
  const id = RELEASE.id;
  const entry: [string, Buffer] = [id + '/manifest.json', json(RELEASE)];
  const read = (bytes: Buffer) => readManifest(bytes, id, 1024);
  assert.deepEqual(read(zip([entry], 0)), entry[1]);
  assert.deepEqual(read(zip([entry])), entry[1]);
  assert.throws(() => read(zip([entry, entry])));
  assert.throws(() => read(zip([entry]).subarray(0, -1)));
  assert.throws(() => read(zip([['other/manifest.json', entry[1]]])));
  const corrupt = zip([entry], 0);
  corrupt[30 + entry[0].length] ^= 1;
  assert.throws(() => read(corrupt));
  const oversized = zip([[entry[0], Buffer.alloc(2048)]]);
  assert.throws(() => read(oversized));
  // Lie in both ZIP headers. The actual decompressor must enforce the limit.
  oversized.writeUInt32LE(42, 22);
  oversized.writeUInt32LE(42, oversized.readUInt32LE(oversized.length - 6) + 24);
  assert.throws(() => read(oversized), { code: 'ERR_BUFFER_TOO_LARGE' });
});
