import { appendFileSync, lstatSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import { run as checkCatalog } from '../../../plugins/catalog.ts';
import { parseSource, parseTag } from './catalog.ts';

export function candidate({ GITHUB_REF_NAME, GITHUB_OUTPUT, RUNNER_TEMP }: NodeJS.ProcessEnv, root = process.cwd()) {
  if (!GITHUB_OUTPUT || !RUNNER_TEMP) throw new Error('Missing GitHub runner paths');
  const { name, id, version } = parseTag(GITHUB_REF_NAME);
  const plugins = join(root, 'plugins');
  if (!lstatSync(plugins).isDirectory()) throw new Error('Expected a plugin directory');
  const release = checkCatalog(plugins, []).find(item => item.id === id);
  if (release?.version !== version) throw new Error('Plugin differs from tag');
  const main = join(RUNNER_TEMP, 'main-catalog.json');
  if (!lstatSync(main).isFile()) throw new Error('Expected a regular main catalog file');
  const source = parseSource(readFileSync(main));
  if (!isDeepStrictEqual(source.plugins.find(item => item.id === id), release)) {
    throw new Error('Expected one matching release in both the tagged and main catalogs');
  }
  const directory = 'plugins/official/' + name;
  appendFileSync(GITHUB_OUTPUT, 'name=' + name + '\nentry=' + JSON.stringify(release) +
    '\ndirectory=' + directory + '\n');
}

if (import.meta.main) candidate(process.env);
