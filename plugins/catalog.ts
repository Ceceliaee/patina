// Generate discovery metadata from official sources before compilation and signing.
import { lstatSync, readFileSync, readdirSync, renameSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { byId, entry, INDEX_LIMIT, parseJson, type Plugin } from '../.github/scripts/plugin-release/catalog.ts';

export { entry };

function requireFile(path: string) {
  const stat = lstatSync(path, { throwIfNoEntry: false });
  if (!stat?.isFile() || !stat.size) throw new Error('Missing or empty plugin source file: ' + path);
  return path;
}

function sourceFiles(dir: string) {
  const files = readdirSync(dir, { withFileTypes: true });
  for (const file of files) {
    const path = join(dir, file.name);
    if (file.isDirectory()) {
      if (file.name !== 'target') sourceFiles(path);
    } else if (!file.isFile()) {
      throw new Error('Unexpected link or special file: ' + path);
    } else if (/^(?:signature\.json|.*\.(?:wasm|zip|patina-tool))$/i.test(file.name)) {
      throw new Error('Generated plugin file in source tree: ' + path);
    }
  }
  return files;
}

function sourceEntry(dir: string, slug: string) {
  const manifest = parseJson(readFileSync(requireFile(join(dir, 'manifest.json'))));
  const item = entry(slug, manifest);
  if (typeof manifest.entry !== 'string' || !/^[a-z][a-z0-9._-]{0,79}$/.test(manifest.entry) ||
      !Array.isArray(manifest.capabilities) || !manifest.capabilities.includes('panel')) {
    throw new Error('Invalid panel entry or capabilities for ' + item.id);
  }
  requireFile(join(dir, 'src', 'lib.rs'));

  // Official crates declare their own name and version as simple [package] strings.
  // Cargo validates the full manifest and build target during release.
  const toml = readFileSync(requireFile(join(dir, 'Cargo.toml')), 'utf8');
  const pkg = toml.split(/^[ \t]*\[/m).find(section => /^package\]/.test(section)) ?? '';
  const fields = Object.fromEntries([...pkg.matchAll(/^[ \t]*(name|version)[ \t]*=[ \t]*(["'])([a-z0-9.-]+)\2[ \t]*(?:#.*)?$/gm)]
    .map(([, key, , value]) => [key, value]));
  if (fields.name !== 'patina-' + slug || fields.version !== item.version) {
    throw new Error('Cargo package name or version differs for ' + item.id);
  }
  return item;
}

function generate(root: string) {
  const plugins: Plugin[] = [];
  const base = join(root, 'official');
  if (!lstatSync(base).isDirectory()) throw new Error('Expected an official plugin directory');
  for (const file of sourceFiles(base)) {
    if (!file.isDirectory() || file.name === 'target') continue;
    const item = sourceEntry(join(base, file.name), file.name);
    plugins.push(item);
  }
  if (!plugins.length || plugins.length > 256) throw new Error('Expected 1 to 256 official plugins');
  return plugins.sort(byId);
}

export function run(root: string, args: string[]) {
  if (args.length > 1 || (args.length && args[0] !== '--write')) {
    throw new Error('Usage: node plugins/catalog.ts [--write]');
  }
  const path = join(root, 'catalog.json');
  const plugins = generate(root);
  const json = JSON.stringify({ schema: 1, plugins }, null, 2) + '\n';
  if (Buffer.byteLength(json) > INDEX_LIMIT) throw new Error('Catalog exceeds 128 KiB');
  const stat = lstatSync(path, { throwIfNoEntry: false });
  if (stat && !stat.isFile()) throw new Error('Expected catalog.json to be a regular file');
  if (args.length) {
    const tmp = path + '.' + process.pid + '.tmp';
    writeFileSync(tmp, json, { flag: 'wx' });
    renameSync(tmp, path);
  } else if (!stat || stat.size > INDEX_LIMIT || readFileSync(path, 'utf8').replaceAll('\r\n', '\n') !== json) {
    throw new Error('Stale plugin catalog. Run node plugins/catalog.ts --write');
  }
  return plugins;
}

if (import.meta.main ?? fileURLToPath(import.meta.url) === process.argv[1]) {
  run(import.meta.dirname, process.argv.slice(2));
}
