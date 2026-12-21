import { lstatSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { parseTag } from './catalog.ts';

type CargoRecord = {
  reason: string;
  manifest_path?: string;
  package_id?: string;
  target?: { name: string; crate_types: string[] };
  filenames?: string[];
  success?: boolean;
};

// Cargo runs in the disposable builder. Trust neither a guessed output name
// nor arbitrary paths from its output when selecting the file to sign.
export function compiled({ RUNNER_TEMP: root, GITHUB_REF_NAME: tag }: NodeJS.ProcessEnv) {
  if (!root) throw new Error('Missing RUNNER_TEMP');
  const { name, version } = parseTag(tag);
  const crate = 'patina_' + name.replaceAll('-', '_');
  const dir = 'plugins/official/' + name;
  const output = 'wasm32-unknown-unknown/release/' + crate + '.wasm';
  const records: CargoRecord[] = readFileSync(join(root, 'plugin-build.jsonl'), 'utf8')
    .trimEnd().split('\n').map(line => JSON.parse(line));
  const builds = records.filter(row => row.reason === 'compiler-artifact' &&
    row.manifest_path === '/src/' + dir + '/Cargo.toml' &&
    row.package_id === 'path+file:///src/' + dir + '#patina-' + name + '@' + version &&
    row.target?.name === crate && Array.isArray(row.target.crate_types) && row.target.crate_types.includes('cdylib') &&
    Array.isArray(row.filenames) && row.filenames.includes('/build/' + output));
  const result = records.at(-1);
  if (builds.length !== 1 || result?.reason !== 'build-finished' || result.success !== true) {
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
export function verifyEntry(manifestPath: string, path: string) {
  const stat = lstatSync(path);
  if (!stat.isFile() || stat.size > 8 * 1024 * 1024) throw new Error('Invalid plugin output file');
  const bytes = readFileSync(path);
  const manifest: { entry?: unknown } = JSON.parse(readFileSync(manifestPath, 'utf8'));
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
  else throw new Error('Usage: compiled.ts [--check-entry MANIFEST WASM]');
}
