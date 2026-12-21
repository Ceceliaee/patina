import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import test, { type TestContext } from 'node:test';
import { compiled, verifyEntry } from './compiled.ts';

function fixture(t: TestContext) {
  const root = mkdtempSync(join(tmpdir(), 'patina-compiled-'));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const src = 'plugins/official/test-panel';
  const target = 'wasm32-unknown-unknown/release';
  const module = target + '/patina_test_panel.wasm';
  const plugin = join(root, 'plugin-build', module);
  const output = join(root, 'incoming/plugin.wasm');
  const manifest = join(root, 'tagged', src, 'manifest.json');
  mkdirSync(join(root, 'tagged', src), { recursive: true });
  mkdirSync(join(root, 'plugin-build', target), { recursive: true });
  mkdirSync(join(root, 'incoming'));
  writeFileSync(manifest, JSON.stringify({ entry: 'panel' }));
  // (module (func (export "panel")))
  writeFileSync(plugin, Buffer.from('0061736d01000000010401600000030201000709010570616e656c00000a040102000b', 'hex'));
  const artifact = {
    reason: 'compiler-artifact', manifest_path: '/src/' + src + '/Cargo.toml',
    package_id: 'path+file:///src/' + src + '#patina-test-panel@1.0.0',
    target: { name: 'patina_test_panel', crate_types: ['cdylib'] }, filenames: ['/build/' + module],
  };
  function run(artifacts = [artifact], success = true) {
    const records = [{ reason: 'build-script-executed' }, ...artifacts, { reason: 'build-finished', success }];
    writeFileSync(join(root, 'plugin-build.jsonl'), records.map(row => JSON.stringify(row)).join('\n') + '\n');
    compiled({ RUNNER_TEMP: root, GITHUB_REF_NAME: 'plugin-test-panel-v1.0.0' });
  }
  return { artifact, manifest, plugin, output, run };
}

test('only the selected Cargo module is passed to signing, once', t => {
  const { run, output, plugin } = fixture(t);
  run();
  assert.deepEqual(readFileSync(output), readFileSync(plugin));
  assert.throws(() => run(), /EEXIST/);
});

test('daily checks verify the entry without preparing a signing input', t => {
  const { manifest, plugin, output } = fixture(t);
  assert.deepEqual(verifyEntry(manifest, plugin), readFileSync(plugin));
  writeFileSync(manifest, JSON.stringify({ entry: 'wrong' }));
  assert.throws(() => verifyEntry(manifest, plugin), /declared entry/);
  assert.ok(!existsSync(output));
});

test('reject failed, missing, duplicate or mismatched Cargo output', t => {
  const { run, artifact, output } = fixture(t);
  assert.throws(() => run([artifact], false), /Cargo/);
  assert.throws(() => run([]), /Cargo/);
  assert.throws(() => run([artifact, artifact]), /Cargo/);
  for (const change of [
    { package_id: artifact.package_id.replace('1.0.0', '1.0.1') },
    { manifest_path: '/src/plugins/examples/counter/Cargo.toml' },
    { filenames: ['/build/other.wasm'] },
    { target: { ...artifact.target, crate_types: ['rlib'] } },
  ]) assert.throws(() => run([{ ...artifact, ...change }]), /Cargo/);
  assert.ok(!existsSync(output));
});

test('reject malformed modules and missing entry functions before signing', t => {
  const { run, manifest, plugin, output } = fixture(t);
  writeFileSync(manifest, JSON.stringify({ entry: 'missing' }));
  assert.throws(() => run(), /declared entry/);
  writeFileSync(plugin, 'broken');
  assert.throws(() => run(), WebAssembly.CompileError);
  assert.ok(!existsSync(output));
});
