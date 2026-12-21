import assert from 'node:assert/strict';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import test from 'node:test';
import { candidate } from './candidate.ts';
import { compareVersions, encodeSnapshot, parseJson, parseSnapshot, parseSource, type Snapshot } from './catalog.ts';

const root = resolve(import.meta.dirname, '../../..');
const { plugins } = parseSource(readFileSync(join(root, 'plugins/catalog.json')));
const empty: Snapshot = { schema: 2, revision: 1n, plugins: [], withdrawn: [] };

function official(slug: string) {
  const item = plugins.find(row => row.id === 'patina.' + slug);
  assert.ok(item, 'Missing official plugin ' + slug);
  return item;
}

test('only plugin rows can opt into individual purchase, with a boolean flag', () => {
  const item = { id: 'patina.note', version: '1.0.0', name: 'Note', api: 8 };
  const source = (extra: Record<string, unknown>) => parseSource(JSON.stringify({ schema: 1, plugins: [{ ...item, ...extra }] }));
  const snapshot = (extra: Record<string, unknown>) => encodeSnapshot({
    ...empty, plugins: [{ ...item, sha256: 'a'.repeat(64), ...extra }],
  });
  for (const requires_service of [true, false]) {
    assert.equal(source({ requires_service }).plugins[0].requires_service, requires_service);
    assert.equal(parseSnapshot(snapshot({ requires_service })).plugins[0].requires_service, requires_service);
  }
  for (const extra of [{ requires_service: null }, { requires_service: 1 }, { requires_service: 'true' },
    { requires_service: true, unknown: true }]) {
    assert.throws(() => source(extra));
    assert.throws(() => snapshot(extra));
  }
  const withdrawal = { id: item.id, through: item.version, requires_service: true };
  assert.throws(() => encodeSnapshot({ ...empty, withdrawn: [withdrawal] }), /Unexpected catalog fields/);
});

test('validate the real sources and reject wrong tags or a stale main catalog before emitting outputs', t => {
  const temp = mkdtempSync(join(tmpdir(), 'patina-candidate-'));
  t.after(() => rmSync(temp, { recursive: true, force: true }));
  const main = join(temp, 'main-catalog.json');
  const out = join(temp, 'output');
  const check = (tag: string) => candidate({ GITHUB_REF_NAME: tag, GITHUB_OUTPUT: out, RUNNER_TEMP: temp }, root);
  writeFileSync(main, JSON.stringify({ schema: 1, plugins }));
  for (const slug of ['focus', 'reminders']) {
    const item = official(slug);
    writeFileSync(out, '');
    check('plugin-' + slug + '-v' + item.version);
    const [name, metadata, path, tail] = readFileSync(out, 'utf8').split('\n');
    assert.equal(name, 'name=' + slug);
    assert.deepEqual(JSON.parse(metadata.slice('entry='.length)), item);
    assert.equal(path, 'directory=plugins/official/' + slug);
    assert.equal(tail, '');
  }
  const { version } = official('focus');
  writeFileSync(out, '');
  for (const tag of ['plugin-focus-v' + version + '-preview', 'plugin-focus-v01.0.0',
    'plugin-../focus-v1.2.3', 'plugin-focus-v999.0.0', 'plugin-aux-v1.0.0', 'plugin-focus-v1.2.3\n']) {
    assert.throws(() => check(tag));
  }
  writeFileSync(main, JSON.stringify({ schema: 1, plugins: plugins.filter(p => p.id !== 'patina.focus') }));
  assert.throws(() => check('plugin-focus-v' + version), /one matching release/);
  assert.equal(readFileSync(out, 'utf8'), '');
});

test('main validates extracted tag data without loading the tagged catalog script', t => {
  const temp = mkdtempSync(join(tmpdir(), 'patina-tagged-'));
  t.after(() => rmSync(temp, { recursive: true, force: true }));
  const tagged = join(temp, 'tagged');
  const dir = join('plugins', 'official', 'focus');
  mkdirSync(join(tagged, dir, 'src'), { recursive: true });
  for (const file of ['manifest.json', 'Cargo.toml', 'src/lib.rs']) {
    copyFileSync(join(root, dir, file), join(tagged, dir, file));
  }
  const focus = official('focus');
  const out = join(temp, 'output');
  const env = { GITHUB_REF_NAME: 'plugin-focus-v' + focus.version, GITHUB_OUTPUT: out, RUNNER_TEMP: temp };
  writeFileSync(join(temp, 'main-catalog.json'), JSON.stringify({ schema: 1, plugins }));
  writeFileSync(join(tagged, 'plugins/catalog.ts'), 'throw new Error("unexpected tagged script")');
  writeFileSync(join(tagged, 'plugins/catalog.json'), JSON.stringify({ schema: 1, plugins: [focus] }, null, 2) + '\n');
  candidate(env, tagged);
  assert.match(readFileSync(out, 'utf8'), /directory=plugins\/official\/focus\n/);
  writeFileSync(out, '');
  writeFileSync(join(tagged, 'plugins/catalog.json'), JSON.stringify({ schema: 1, plugins: [] }, null, 2) + '\n');
  assert.throws(() => candidate(env, tagged), /Stale/);
  writeFileSync(join(tagged, dir, 'plugin.wasm'), 'prebuilt');
  assert.throws(() => candidate(env, tagged), /Generated plugin file/);
  assert.equal(readFileSync(out, 'utf8'), '');
});

test('parse literal and escaped JSON field names without hiding duplicates or malformed UTF-8', () => {
  const data = { name: 'Title: "Test":\\', children: [{ a: 'b:c' }, { a: 'ok' }] };
  assert.deepEqual(parseJson(Buffer.from(JSON.stringify(data))), data);
  for (const input of ['{"k":1,"k":2}', '{"a":{"x":true,"\\u0078":false}}',
    '{"a":1,"a":1,"b":":a:"}', Buffer.from([34, 0xff, 34])]) {
    assert.throws(() => parseJson(input));
  }
});

test('catalog revisions and stable version components retain full unsigned 64-bit precision', () => {
  const max = 0xffff_ffff_ffff_ffffn;
  for (const revision of [1n, 9007199254740993n, max]) {
    const raw = encodeSnapshot({ ...empty, revision });
    assert.ok(raw.toString().includes('"revision": ' + revision + ','));
    assert.deepEqual(parseSnapshot(raw), { ...empty, revision });
  }
  assert.equal(compareVersions('9007199254740992.0.0', '9007199254740993.0.0'), -1);
  assert.equal(compareVersions(max + '.0.0', '10.0.0'), 1);
  assert.throws(() => compareVersions((max + 1n) + '.0.0', '1.2.3'));
  assert.throws(() => encodeSnapshot({ ...empty, revision: max + 1n }));
  const snapshot = encodeSnapshot(empty).toString();
  for (const value of ['0', 'true', '"1"', '1.0', '1e0', (max + 1n).toString()]) {
    assert.throws(() => parseSnapshot(snapshot.replace('"revision": 1', '"revision": ' + value)));
  }
});
