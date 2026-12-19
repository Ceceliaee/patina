import { lstatSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { parseTag } from './catalog.mjs';

// Cargo runs in the disposable builder. Trust neither a guessed output name
// nor arbitrary paths from its output when selecting the file to sign.
export function compiled({ RUNNER_TEMP: root, GITHUB_REF_NAME: tag }) {
  const { name, version } = parseTag(tag);
  const crate = 'patina_' + name.replaceAll('-', '_');
  const dir = 'plugins/official/' + name;
  const output = 'wasm32-unknown-unknown/release/' + crate + '.wasm';
  const records = readFileSync(join(root, 'plugin-build.jsonl'), 'utf8').trimEnd().split('\n').map(line => JSON.parse(line));
  const builds = records.filter(row => row.reason === 'compiler-artifact' &&
    row.manifest_path === '/src/' + dir + '/Cargo.toml' &&
    row.package_id === 'path+file:///src/' + dir + '#patina-' + name + '@' + version &&
    row.target?.name === crate && row.target.crate_types.includes('cdylib') &&
    row.filenames.includes('/build/' + output));
  if (builds.length !== 1 || records.at(-1)?.reason !== 'build-finished' || !records.at(-1).success) {
    throw new Error('Expected one successful Cargo build of the tagged plugin');
  }

  let path = join(root, 'plugin-build');
  for (const part of output.split('/')) {
    if (!lstatSync(path).isDirectory()) throw new Error('Unexpected plugin output directory');
    path = join(path, part);
  }
  const bytes = verifyEntry(join(root, 'tagged', dir, 'manifest.json'), path);
  writeFileSync(join(root, 'incoming', 'plugin.wasm'), bytes, { flag: 'wx' });
}

// Inspect the export table without instantiating the module or invoking plugin code.
export function verifyEntry(manifestPath, path) {
  const stat = lstatSync(path);
  if (!stat.isFile() || stat.size > 8 * 1024 * 1024) throw new Error('Invalid plugin output file');
  const bytes = readFileSync(path);
  const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
  const exports = WebAssembly.Module.exports(new WebAssembly.Module(bytes));
  if (!exports.some(item => item.kind === 'function' && item.name === manifest.entry)) {
    throw new Error('Compiled plugin does not export its declared entry');
  }
  return bytes;
}

if (import.meta.main) {
  const args = process.argv.slice(2);
  if (args.length === 0) compiled(process.env);
  else if (args.length === 3 && args[0] === '--check-entry') verifyEntry(args[1], args[2]);
  else throw new Error('Usage: compiled.mjs [--check-entry MANIFEST WASM]');
}
