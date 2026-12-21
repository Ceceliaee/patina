import { copyFileSync, lstatSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';

// Keep the deployed directory limited to the files served by the local sandbox.
const assets = ['_headers', '_redirects', 'account.css', 'index.html'];
const output = new URL('./dist/', import.meta.url);

export function build() {
  const source = readFileSync(new URL('./web/account.ts', import.meta.url), 'utf8');
  const script = stripTypeScriptTypes(source);
  mkdirSync(output, { recursive: true });
  if (!lstatSync(output).isDirectory()) throw new Error('Expected a regular account output directory');
  for (const file of readdirSync(output, { withFileTypes: true })) {
    if (!file.isFile() || (file.name !== 'account.js' && !assets.includes(file.name))) {
      throw new Error('Unexpected account page output: ' + file.name);
    }
  }
  for (const file of assets) {
    copyFileSync(new URL('./public/' + file, import.meta.url), new URL(file, output));
  }
  writeFileSync(new URL('account.js', output), script);
  return output;
}

if (import.meta.main) build();
