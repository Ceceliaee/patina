import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test, { type TestContext } from 'node:test';
import { entry, run } from './catalog.ts';

const note = { id: 'patina.note', version: '1.2.3', name: '便签', api: 8 };

test('the checked-in index matches the official source directories', () => {
  run(import.meta.dirname, []);
});

test('only safe paths, stable versions and displayable metadata are indexed', () => {
  assert.deepEqual(entry('note', { ...note, url: 'unused' }), note);
  assert.deepEqual(entry('note', { ...note, requires_service: false }), note);
  const paid = { ...note, requires_service: true };
  assert.deepEqual(entry('note', paid), paid);
  assert.throws(() => entry('note', { ...note, requires_service: 'false' }), /requires_service/);
  const slug = 'a'.repeat(48);
  entry(slug, { ...note, id: 'patina.' + slug, version: '18446744073709551615.0.0', api: 255 });
  for (const bad of ['', 'Bad', '1x', 'note-', '../other', 'a_b', 'com1', 'nul', slug + 'x']) {
    assert.throws(() => entry(bad, { ...note, id: 'patina.' + bad }), /Invalid plugin ID/);
  }
  assert.throws(() => entry('other', note), /Invalid plugin ID/);
  for (const version of ['0.01.2', '1.2', '0.1.0-rc', '1.2.3+meta', '18446744073709551616.0.0', '1'.repeat(19) + '.0.' + '1'.repeat(19)]) {
    assert.throws(() => entry('note', { ...note, version }), /Invalid stable version/);
  }
  for (const name of ['  ', '\u202enote', '\u2066note', 'note\n', '便'.repeat(34), '\ud800']) {
    assert.throws(() => entry('note', { ...note, name }), /Invalid name/);
  }
  for (const api of [0, 1.5, 256, '8']) {
    assert.throws(() => entry('note', { ...note, api }), /Invalid API/);
  }
});

function sourceTree(t: TestContext) {
  const root = mkdtempSync(join(tmpdir(), 'patina-catalog-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const output = join(root, 'catalog.json');
  function add(slug: string, group = 'official') {
    const path = join(root, group, slug);
    mkdirSync(join(path, 'src'), { recursive: true });
    writeFileSync(join(path, 'manifest.json'), JSON.stringify({
      ...note, id: 'patina.' + slug, entry: 'panel', capabilities: ['panel'],
    }));
    writeFileSync(join(path, 'Cargo.toml'), '[package]\nname = "patina-' + slug + '"\nversion = "1.2.3"\n');
    writeFileSync(join(path, 'src/lib.rs'), 'pub fn panel() {}\n');
    return path;
  }
  return { root, output, add };
}

test('generation indexes only official sources, independently of local Cargo outputs', t => {
  const { root, output, add } = sourceTree(t);
  add('counter', 'examples');
  const target = join(root, 'official/target/wasm32-unknown-unknown/release');
  mkdirSync(target, { recursive: true });
  writeFileSync(join(target, 'patina_note.wasm'), 'local build');
  add('tasks');
  run(root, ['--write']);
  const before = readFileSync(output, 'utf8');
  add('note');
  assert.throws(() => run(root, []), /Stale/);
  assert.equal(readFileSync(output, 'utf8'), before);
  run(root, ['--write']);
  run(root, []);
  assert.deepEqual(JSON.parse(readFileSync(output, 'utf8')), {
    schema: 1, plugins: [note, { ...note, id: 'patina.tasks' }],
  });
});

test('mismatched crates, incomplete sources and published files cannot overwrite the catalog', t => {
  const { root, output, add } = sourceTree(t);
  const dir = add('note');
  run(root, ['--write']);
  const valid = readFileSync(output, 'utf8');
  for (const path of ['plugin.wasm', 'signature.json', 'patina.note.zip', 'src/extra.WASM']) {
    writeFileSync(join(dir, path), 'unexpected');
    assert.throws(() => run(root, ['--write']), /Generated plugin file/);
    rmSync(join(dir, path));
  }
  const cargo = readFileSync(join(dir, 'Cargo.toml'), 'utf8');
  for (const bad of [cargo.replace('patina-note', 'other'), cargo.replace('1.2.3', '1.0.0'),
    cargo.replace('[package]', '[dependencies]')]) {
    writeFileSync(join(dir, 'Cargo.toml'), bad);
    assert.throws(() => run(root, ['--write']), /Cargo package/);
  }
  writeFileSync(join(dir, 'Cargo.toml'), cargo);
  const manifest: Record<string, unknown> = JSON.parse(readFileSync(join(dir, 'manifest.json'), 'utf8'));
  for (const patch of [{ entry: '' }, { capabilities: ['timer'] }]) {
    writeFileSync(join(dir, 'manifest.json'), JSON.stringify({ ...manifest, ...patch }));
    assert.throws(() => run(root, ['--write']), /panel entry/);
  }
  writeFileSync(join(dir, 'manifest.json'), JSON.stringify(manifest));
  for (const path of ['src/lib.rs', 'Cargo.toml', 'manifest.json']) {
    const file = join(dir, path);
    const contents = readFileSync(file);
    rmSync(file);
    assert.throws(() => run(root, ['--write']), /Missing or empty/);
    writeFileSync(file, contents);
  }
  assert.equal(readFileSync(output, 'utf8'), valid);
});
