#!/usr/bin/env node
// Patina's installed hook is a self-contained copy. It never imports code from a checkout.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { lstatSync, mkdirSync, readFileSync, renameSync, unlinkSync, writeFileSync } from 'node:fs';
import { stripTypeScriptTypes } from 'node:module';
import { basename, join, resolve } from 'node:path';

const rules: [string, RegExp][] = [
  ['private key', /-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY(?: BLOCK)?-----/],
  ['private key', /\bMII[A-Za-z0-9+/]{3,6}IBA(?:AKC|DANBgkqhkiG9w0BAQE)[A-Za-z0-9+/=]{80,}/],
  ['Resend credential', /\bre_[A-Za-z0-9_-]{20,}/],
  ['GitHub credential', /\b(?:gh[pousr]_[A-Za-z0-9]{32,}|github_pat_[A-Za-z0-9_]{40,})/],
  ['Cloudflare credential', /\bcf(?:at|ut|k|s)_[A-Za-z0-9_-]{24,}/i],
  ['AWS access key', /\b(?:AKIA|ASIA)[A-Z0-9]{16}\b/],
  ['bearer credential', /\bBearer[ \t]+[a-z0-9._~+/-]{24,}/i],
  ['authenticated URL', /\b(?:https?|postgres(?:ql)?|mysql|redis):\/\/(?!user:password@(?:host|updates\.invalid)(?=[/\s\x60'"]|$))[^\s:@/]+:[^\s@/]{8,}@/i],
];

// Read the value separately so punctuation inside a secret never ends the match.
// An empty template entry must not consume the next property.
const assignment = /\b(?:AUTH_SECRET|EMAIL_(?:ENCRYPTION|INDEX)_KEY|ALIPAY_PRIVATE_KEY|RESEND_API_KEY|TURNSTILE_SECRET_KEY|(?:CLOUDFLARE|CF)_API_(?:KEY|TOKEN)|(?:R2|AWS)_(?:ACCESS_KEY_ID|SECRET_ACCESS_KEY)|PATINA_PLUGIN_SIGNING_KEY|(?:TAURI_)?SIGNING_PRIVATE_KEY(?:_PASSWORD)?|(?:GH|GITHUB|NPM)_TOKEN|API[_-]?KEY|CLIENT[_-]?SECRET|PRIVATE[_-]?KEY|ACCESS[_-]?TOKEN|SECRET[_-]?ACCESS[_-]?KEY)["']?[ \t]*[:=][ \t]*(?:\r?\n[ \t]*(?=["'\x60]))?/gi;
const stringInitializer = /^string(?:[ \t]*\|[ \t]*(?:undefined|null))*[ \t]*=[ \t]*(?:\r?\n[ \t]*(?=["'\x60]))?/;
const quotedValue = /^(["'\x60])((?:\\.|(?!\1)[^\\\r\n])*)\1/;
const placeholder = /^(?:\$\{[^}]+\}\}?|\$(?:env:)?[a-zA-Z_][\w.]*|<[^<>]+>|REPLACE_ME|YOUR_[A-Z_]+|[xX*]+)$/;
const expression = /^(?:(?:(?:process|import\.meta)\.)?env\.[\w$]+[;,}]?$|(?:[\w$]+\.)*[\w$]+\()/;

function contentRisk(text: string, source = false) {
  for (const [label, pattern] of rules) if (pattern.test(text)) return label;
  for (const match of text.matchAll(assignment)) {
    let value = text.slice(match.index + match[0].length);
    // A TypeScript string declaration can put a type between the key and its initializer.
    if (source && match[0].includes(':')) value = value.replace(stringInitializer, '');
    const quoted = quotedValue.exec(value);
    const literal = quoted ? quoted[2].trim() : value.split(/\s/, 1)[0];
    if (literal.length < 12 || placeholder.test(literal)) continue;
    // Allow generated test keys and environment reads only as code expressions.
    if (source && !quoted && expression.test(literal)) continue;
    return 'literal credential';
  }
}

function pathRisk(path: string) {
  const file = basename(path).toLowerCase();
  const template = /^(?:\.env|\.dev\.vars)\.(?:sample|example)$/.test(file);
  if (/\/(?:\.secrets|\.wrangler)\//i.test('/' + path) ||
      (!template && /^(?:\.env(?:$|[._-])|\.dev\.vars|wrangler\.local\.)/.test(file)) ||
      /^(?:credentials|secrets)\.json$|^id_(?:rsa|dsa|ed25519|ecdsa)$/.test(file) ||
      /\.(?:pem|key|pk8|p8|pkcs8|der|p12|pkcs12|pfx|ppk|jks|keystore|bak|backup|dump|sql\.(?:gz|zip))$/.test(file) ||
      /\.(?:db|sqlite3?)(?:$|-|\.(?:journal|wal|shm|bak|backup|gz|zip)$)/.test(file) ||
      /^(?:backup|dump|export|d1)[^/]*\.sql$/i.test(path)) return true;
  if (/^plugins\//i.test(path) && (file === 'signature.json' || /\.(?:wasm|zip|patina-tool)$/.test(file))) return true;
  if (!/^services\/plugin-api\//i.test(path)) return false;
  if (/^wrangler.*\.(?:jsonc?|toml)$/.test(file)) return path !== 'services/plugin-api/wrangler.jsonc';
  if (/(?:^|\/)(?:backups|exports|\.tmp)\//i.test(path) ||
      /\.(?:zip|gz|log|csv|tsv|jsonl|ndjson|har)$/.test(file) || /\.(?:sqlite|db\.)/.test(file)) return true;
  return /\.sql(?:\.|$)/.test(file) && !/^services\/plugin-api\/migrations\/\d{4}_[^/]+\.sql$/.test(path);
}

function risk(path: string, bytes: Buffer) {
  if (pathRisk(path)) return 'sensitive path';
  if (bytes.subarray(0, 16).toString() === 'SQLite format 3\0') return 'SQLite data';
  const utf16 = bytes[0] === 0xff && bytes[1] === 0xfe;
  const text = bytes.toString(utf16 ? 'utf16le' : 'utf8');
  if (path === 'services/plugin-api/wrangler.jsonc') {
    const template: {
      vars?: Record<string, unknown>;
      routes?: { pattern?: unknown }[];
      d1_databases?: { database_id?: unknown }[];
    } = JSON.parse(text);
    const publicVars = ['PUBLIC_ORIGIN', 'PAYMENT_MODE', 'MAIL_DAILY_LIMIT', 'MAIL_MONTHLY_LIMIT'];
    if (template.vars?.PUBLIC_ORIGIN !== 'https://plugins.example.invalid' ||
        Object.keys(template.vars).some(name => !publicVars.includes(name)) ||
        template.vars?.PAYMENT_MODE !== 'sandbox' || template.routes?.length !== 1 ||
        template.routes[0].pattern !== 'plugins.example.invalid' || template.d1_databases?.length !== 1 ||
        template.d1_databases[0].database_id !== '00000000-0000-0000-0000-000000000000') {
      return 'non-template Worker configuration';
    }
  }
  return contentRisk(text, /\.[cm]?[jt]sx?$/i.test(path));
}

function git(...args: string[]) {
  return execFileSync('git', ['--no-replace-objects', ...args], {
    stdio: ['ignore', 'pipe', 'pipe'], maxBuffer: 64 * 1024 * 1024,
  });
}

function records(...args: string[]) {
  const output = new TextDecoder('utf-8', { fatal: true }).decode(git(...args));
  return output.split('\0').filter(Boolean);
}

function indexEntries(all: boolean) {
  const selected = all ? null : new Set(records('diff', '--cached', '--name-only', '--no-renames',
    '--no-ext-diff', '--no-textconv', '--diff-filter=ACMT', '-z', '--'));
  if (selected?.size === 0) return [];
  const entries = [];
  for (const row of records('ls-files', '--stage', '-z')) {
    const [mode, oid, stage] = row.slice(0, row.indexOf('\t')).split(' ');
    const path = row.slice(row.indexOf('\t') + 1);
    if (stage !== '0') throw new Error('Unmerged index');
    if (mode !== '160000' && (!selected || selected.has(path))) entries.push({ path, oid });
  }
  return entries;
}

// Read exact staged blobs in batches, including partial staging and renamed
// files. Never read a working-tree substitute or print a matched line.
function scanIndex(entries: ReturnType<typeof indexEntries>, inspect: (path: string, bytes: Buffer) => void) {
  for (let i = 0; i < entries.length; i += 256) {
    const group = entries.slice(i, i + 256);
    const output = execFileSync('git', ['--no-replace-objects', 'cat-file', '--batch'], {
      input: group.map(e => e.oid + '\n').join(''), stdio: ['pipe', 'pipe', 'pipe'],
      maxBuffer: 128 * 1024 * 1024,
    });
    let start = 0;
    for (const { path, oid } of group) {
      const newline = output.indexOf(10, start);
      const [id, type, size] = output.toString('ascii', start, newline).split(' ');
      const end = newline + 1 + Number(size);
      if (newline < 0 || oid !== id || type !== 'blob' || output[end] !== 10) throw new Error('Missing blob');
      inspect(path, output.subarray(newline + 1, end));
      start = end + 1;
    }
  }
}

function scan(mode: string) {
  let checked = 0;
  let blocked = 0;
  function inspect(path: string, bytes: Buffer) {
    checked++;
    const reason = risk(path, bytes);
    if (reason) {
      const location = contentRisk(path) ? '[redacted path]' : JSON.stringify(path);
      console.error('Patina secret scan blocked ' + location + ' (' + reason + ')');
      blocked++;
    }
  }
  if (mode === '--worktree') {
    const files = records('ls-files', '--cached', '--others', '--exclude-standard', '--deduplicate', '-z');
    for (const path of files) {
      if (lstatSync(path, { throwIfNoEntry: false })?.isFile()) inspect(path, readFileSync(path));
    }
  } else {
    scanIndex(indexEntries(mode === '--all'), inspect);
  }
  if (blocked) {
    console.error('Remove sensitive data from the index and stage the sanitized files again.');
    process.exitCode = 1;
  } else {
    console.log('Patina secret scan passed for ' + checked + ' files (' + mode + ').');
  }
}

const stamp = '// Patina pre-commit SHA256 ';
const hash = (value: string) => createHash('sha256').update(value).digest('hex');

function install() {
  const hooks = git('rev-parse', '--path-format=absolute', '--git-path', 'hooks').toString().trim();
  const root = git('rev-parse', '--path-format=absolute', '--git-common-dir').toString().trim();
  if (resolve(hooks) !== resolve(root, 'hooks')) {
    console.error('Custom hooksPath detected. Keep the existing hook and call the staged scanner from it.');
    process.exitCode = 1;
    return;
  }
  mkdirSync(hooks, { recursive: true });
  if (!lstatSync(hooks).isDirectory()) throw new Error('Invalid hook directory');
  const target = join(hooks, 'pre-commit');
  const source = readFileSync(import.meta.filename, 'utf8').replaceAll('\r\n', '\n');
  // Git runs an extensionless pre-commit file. Node only strips types from .ts files.
  const body = stripTypeScriptTypes(source.slice(source.indexOf('\n') + 1));
  const hook = '#!/usr/bin/env node\n' + stamp + hash(body) + '\n' + body;
  const existing = lstatSync(target, { throwIfNoEntry: false });
  if (existing) {
    const old = existing.isFile() ? readFileSync(target, 'utf8') : '';
    const [header, marker, ...lines] = old.split('\n');
    if (header !== '#!/usr/bin/env node' || marker !== stamp + hash(lines.join('\n'))) {
      console.error('Existing pre-commit hook left unchanged. Integrate the staged scanner manually.');
      process.exitCode = 1;
      return;
    }
    const temp = target + '.' + process.pid;
    writeFileSync(temp, hook, { mode: 0o755, flag: 'wx' });
    try { renameSync(temp, target); } catch (error) { unlinkSync(temp); throw error; }
  } else {
    writeFileSync(target, hook, { mode: 0o755, flag: 'wx' });
  }
  console.log('Installed the Patina pre-commit secret scan in this repository.');
}

try {
  const mode = process.argv[2] ?? '--staged';
  if (mode === '--install') install();
  else if (['--all', '--staged', '--worktree'].includes(mode)) scan(mode);
  else throw new Error('Unknown option');
} catch {
  // Git, parsing and process errors can contain user data. Fail closed.
  console.error('Patina secret scan could not complete. Check Git, Node.js 24, the index and the Worker template.');
  process.exitCode = 1;
}
