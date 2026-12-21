import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import test, { type TestContext } from 'node:test';

const root = resolve(import.meta.dirname, '../..');
const scanner = join(import.meta.dirname, 'check-secrets.ts');
const token = ['re', 'FakeTest', 'notReal3'.repeat(3)].join('_');
const marker = 'never-print-this-fixture';
const unsafe = 'const key = "' + token + '"; // ' + marker + '\n';
const safe = 'const key = process.env.RESEND_API_KEY;\n';

type Result = { status: number | null; log: string };

function repository(t: TestContext) {
  const dir = mkdtempSync(join(tmpdir(), 'patina hook test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  // No inherited Git directory, alternate index, hook path, user config or credentials.
  const env: NodeJS.ProcessEnv = {
    HOME: dir, USERPROFILE: dir, GIT_CONFIG_NOSYSTEM: '1', GIT_ATTR_NOSYSTEM: '1',
    GIT_CONFIG_GLOBAL: join(dir, 'empty.gitconfig'), GIT_CEILING_DIRECTORIES: dirname(dir),
    GIT_TERMINAL_PROMPT: '0', LC_ALL: 'C',
  };
  for (const key of ['PATH', 'PATHEXT', 'ComSpec', 'SystemRoot', 'WINDIR', 'TMP', 'TEMP', 'TMPDIR']) {
    if (process.env[key]) env[key] = process.env[key];
  }
  function run(program: string, ...args: string[]): Result {
    const result = spawnSync(program, args, { cwd: dir, env, encoding: 'utf8', timeout: 15_000 });
    assert.ifError(result.error);
    assert.notEqual(result.status, null);
    const log = result.stdout + result.stderr;
    // Never include captured output in an assertion failure.
    assert.ok(!log.includes(token) && !log.includes(marker), 'diagnostics exposed a matching value or source line');
    return { status: result.status, log };
  }
  function git(...args: string[]) {
    assert.equal(run('git', ...args).status, 0, 'fixture git ' + args[0]);
  }
  function write(path: string, contents: string | Buffer) {
    const target = join(dir, path);
    mkdirSync(dirname(target), { recursive: true });
    writeFileSync(target, contents);
  }
  git('init', '-q');
  assert.ok(existsSync(join(dir, '.git', 'HEAD')));
  for (const path of ['.gitignore', 'services/plugin-api/.gitignore']) write(path, readFileSync(join(root, path)));
  return { dir, git, write, run, check: (option: string) => run(process.execPath, scanner, option) };
}

function blocked({ status, log }: Result, path: string, rule: RegExp) {
  assert.notEqual(status, 0, 'expected rejection');
  assert.ok(log.includes(path), 'missing path');
  assert.ok(rule.test(log), 'missing risk category');
}

test('the initial index controls the result even when the working copy differs', t => {
  const { git, write, check } = repository(t);
  const path = 'release settings.ts';
  write(path, unsafe);
  git('add', '--', path);
  write(path, safe);
  for (const mode of ['--staged', '--all']) blocked(check(mode), path, /resend|credential/i);
  git('add', '--', path);
  write(path, unsafe);
  for (const mode of ['--staged', '--all']) assert.equal(check(mode).status, 0);
  git('update-index', '--force-remove', '--', path);
  assert.equal(check('--staged').status, 0);
});

test('local keys and data are ignored, forced sensitive paths are blocked, public examples remain usable', t => {
  const { git, write, check } = repository(t);
  const path = 'services/plugin-api/merchant.pem';
  for (const name of [path, 'signing.pk8', '.env.production', 'services/plugin-api/.dev.vars',
    'services/plugin-api/wrangler.local.jsonc', 'services/plugin-api/d1.sql', 'orders.db']) {
    git('check-ignore', '-q', '--', name);
  }
  write('.env.example', 'RESEND_API_KEY=\n');
  write('services/plugin-api/wrangler.jsonc', readFileSync(join(root, 'services/plugin-api/wrangler.jsonc')));
  write('services/plugin-api/migrations/0003_example.sql', 'CREATE TABLE example (id INTEGER);\n');
  write('code.ts', safe);
  git('add', '--', '.env.example', 'services/plugin-api/wrangler.jsonc',
    'services/plugin-api/migrations/0003_example.sql', 'code.ts');
  assert.equal(check('--all').status, 0);
  write(path, marker);
  git('add', '-f', '--', path);
  blocked(check('--staged'), path, /sensitive path/i);
});

test('service exports, browser captures and temporary files stay out even if force-added', t => {
  const { git, write, check } = repository(t);
  const paths = ['orders.tsv', 'audit.jsonl', 'users.ndjson', 'login.har', 'requests.har.gz',
    'payment.log', '.tmp/response.json'].map(file => 'services/plugin-api/' + file);
  for (const path of paths) {
    write(path, marker);
    git('check-ignore', '-q', '--', path);
  }
  assert.equal(check('--worktree').status, 0);
  git('add', '-f', '--', ...paths);
  const result = check('--staged');
  for (const path of paths) blocked(result, path, /sensitive path/i);
});

test('plugin outputs are ignored and blocked even if force-added, while source remains usable', t => {
  const { git, write, check } = repository(t);
  const paths = ['plugins/official/focus/plugin.wasm', 'plugins/official/focus/signature.json',
    'plugins/focus.zip', 'plugins/examples/counter/counter.patina-tool'];
  for (const path of paths) {
    write(path, marker);
    git('check-ignore', '-q', '--', path);
  }
  write('plugins/official/focus/src/lib.rs', 'pub fn example() {}\n');
  git('add', '--', 'plugins');
  assert.equal(check('--all').status, 0);
  git('add', '-f', '--', ...paths);
  const result = check('--staged');
  for (const path of paths) blocked(result, path, /sensitive path/i);
});

test('the public Worker template rejects local-only variables', t => {
  const { git, write, check } = repository(t);
  const path = 'services/plugin-api/wrangler.jsonc';
  const template: { vars: Record<string, string> } = JSON.parse(readFileSync(join(root, path), 'utf8'));
  template.vars.SECURITY_ALERT_TO = marker + '@example.invalid';
  write(path, JSON.stringify(template));
  git('add', '--', path);
  blocked(check('--staged'), path, /non-template/i);
});

test('ordinary filenames and templates do not exempt credentials, user databases or deployment IDs', t => {
  const { git, write, check } = repository(t);
  const template = 'services/plugin-api/wrangler.jsonc';
  const live: { d1_databases: { database_id: string }[] } = JSON.parse(readFileSync(join(root, template), 'utf8'));
  live.d1_databases[0].database_id = '11111111-1111-1111-1111-111111111111';
  const cases: [string, string | Buffer, RegExp][] = [
    ['.env.example', ['AUTH_SECRET', marker].join('='), /credential/i],
    ['encryption.env', ['EMAIL_ENCRYPTION_KEY', marker].join('='), /credential/i],
    ['lookup.json', JSON.stringify({ EMAIL_INDEX_KEY: marker }), /credential/i],
    ['code.ts', JSON.stringify({ ALIPAY_PRIVATE_KEY: marker }), /credential/i],
    ['captcha.json', JSON.stringify({ TURNSTILE_SECRET_KEY: marker }), /credential/i],
    ['signing.yml', ['PATINA_PLUGIN_SIGNING_KEY', marker].join(': '), /credential/i],
    ['config.yml', ['CLOUDFLARE_API_TOKEN', marker].join(': '), /credential/i],
    ['webdav.md', 'https://user:' + marker + '@updates.invalid/', /authenticated URL/i],
    ['key.txt', ['-----BEGIN', 'PGP', 'PRIVATE KEY', 'BLOCK-----'].join(' '), /private key/i],
    ['extra.txt', Buffer.from('SQLite format 3\0' + marker), /SQLite/i],
    [template, JSON.stringify(live), /configuration/i],
  ];
  for (const [path, content] of cases) write(path, content);
  git('add', '--', ...cases.map(([path]) => path));
  const result = check('--all');
  for (const [path, , rule] of cases) blocked(result, path, rule);
});

test('punctuated credentials are blocked in templates, source and the standalone hook', t => {
  const { git, run, write, check } = repository(t);
  assert.equal(check('--install').status, 0);
  const cases: [string, string][] = [
    ['.env.example', 'AUTH_SECRET=' + ('A3.p4!@_'.repeat(4))],
    ['services/plugin-api/.dev.vars.sample', 'AUTH_SECRET=' + 'X5+(y^,)' + marker],
    ['config.yml', 'CLOUDFLARE_API_TOKEN: ' + 'eF;:!Q~' + marker],
    ['setup.sh', 'export API_KEY=' + 'v1.3!' + marker],
    ['config.json', JSON.stringify({ AUTH_SECRET: 'a"b\'c.' + marker })],
    ['config.ts', 'const ' + 'AUTH_SECRET' + ' = ' + JSON.stringify('v1.2!' + marker) + ';'],
    ['typed.ts', 'const ' + 'AUTH_SECRET' + ': string = ' + JSON.stringify(marker) + ';'],
    ['optional.ts', 'let ' + 'API_KEY' + ': string | undefined =\n  ' + JSON.stringify(marker) + ';'],
  ];
  for (const [path, content] of cases) write(path, content);
  git('add', '--', ...cases.map(([path]) => path));
  for (const result of [check('--all'), check('--worktree'), run('git', 'hook', 'run', 'pre-commit')]) {
    for (const [path] of cases) blocked(result, path, /literal credential/i);
  }
});

test('empty keys, references, placeholders and generated keys stay usable', t => {
  const { git, write, check } = repository(t);
  const key = 'AUTH_SECRET';
  write('.env.example', [
    key + '=', 'PUBLIC_ORIGIN=https://plugins.example.invalid', key + '=YOUR_AUTH_SECRET',
    key + '=$AUTH_SECRET', key + '=$' + '{AUTH_SECRET}', key + '=<replace-with-random-bytes>',
  ].join('\n'));
  write('workflow.yml', [key, 'PATINA_PLUGIN_SIGNING_KEY'].map(name =>
    name + ': $' + '{{ secrets.' + name + ' }}').join('\n'));
  write('generated.ts', [
    'const ' + key + ' = process.env.AUTH_SECRET;',
    'const ' + key + ': string | undefined = process.env.AUTH_SECRET;',
    'const generated = { ' + key + ': crypto.randomUUID() };',
    'const config = { ALIPAY_PRIVATE_KEY: merchant.privateKey.export({ type: "pkcs8" }) };',
  ].join('\n'));
  git('add', '--', '.env.example', 'workflow.yml', 'generated.ts');
  assert.equal(check('--staged').status, 0);
});

test('worktree scan includes new source and respects ignores without changing the index', t => {
  const { git, write, check } = repository(t);
  write('scanner.ts', readFileSync(scanner));
  write('scanner.test.ts', readFileSync(import.meta.filename));
  write('services/plugin-api/.dev.vars', unsafe);
  write('guide.md', 'https://user:password@updates.invalid/setup.exe');
  assert.equal(check('--worktree').status, 0);
  write('untracked.txt', unsafe);
  blocked(check('--worktree'), 'untracked.txt', /resend|credential/i);
  assert.equal(check('--all').status, 0);
  git('diff', '--cached', '--exit-code');
});

test('the installed hook blocks private keys in ordinary files and allows a corrected index', t => {
  const { git, run, write, check } = repository(t);
  assert.equal(check('--install').status, 0);
  assert.equal(check('--install').status, 0);
  const path = 'notes.txt';
  write(path, ['-----BEGIN', 'PRIVATE', 'KEY-----'].join(' ') + '\n' + marker + '\n');
  git('add', '--', path);
  blocked(run('git', 'hook', 'run', 'pre-commit'), path, /private key/i);
  write(path, 'A public release note.\n');
  git('add', '--', path);
  git('hook', 'run', 'pre-commit');
});

test('installation never overwrites an existing hook', t => {
  const { dir, write, check } = repository(t);
  const hook = '.git/hooks/pre-commit';
  const prior = '#!/bin/sh\nexit 0\n';
  write(hook, prior);
  assert.notEqual(check('--install').status, 0);
  assert.equal(readFileSync(join(dir, hook), 'utf8'), prior);
});

test('installation respects a custom hooks path without installing in either location', t => {
  const { dir, git, check } = repository(t);
  git('config', '--local', 'core.hooksPath', 'custom-hooks');
  assert.notEqual(check('--install').status, 0);
  git('config', '--local', '--get', 'core.hooksPath', '^custom-hooks$');
  assert.ok(!existsSync(join(dir, 'custom-hooks', 'pre-commit')));
  assert.ok(!existsSync(join(dir, '.git/hooks/pre-commit')));
});
