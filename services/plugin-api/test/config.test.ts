import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import test from 'node:test';
import { checkSandbox } from '../dev/check-config.ts';

const template = readFileSync(new URL('../wrangler.jsonc', import.meta.url), 'utf8');
const pins = {
  PATINA_SANDBOX_DATABASE_ID: crypto.randomUUID(),
  PATINA_SANDBOX_ORIGIN: 'https://sandbox.example.org',
};

type Template = {
  name: string;
  main: string;
  build: { command: string };
  d1_databases: { database_id: string; database_name: string }[];
  vars: Record<string, string>;
  routes: { pattern: string; custom_domain: boolean }[];
  assets: { directory: string; run_worker_first: string[] };
  secrets: { required: string[] };
  ratelimits: { namespace_id: string; simple: { limit: number } }[];
  triggers: { crons: string[] };
  workers_dev: boolean;
  preview_urls: boolean;
  logpush: boolean;
  observability: { enabled: boolean; logs: { invocation_logs: boolean }; traces: { enabled: boolean } };
};

function local() {
  const config: Template = JSON.parse(template);
  config.d1_databases[0].database_id = pins.PATINA_SANDBOX_DATABASE_ID;
  config.vars.PUBLIC_ORIGIN = pins.PATINA_SANDBOX_ORIGIN;
  config.routes[0].pattern = new URL(pins.PATINA_SANDBOX_ORIGIN).hostname;
  return config;
}

test('the sandbox requires an independent database ID and HTTPS origin', () => {
  const text = JSON.stringify(local());
  checkSandbox(text, pins);
  assert.throws(() => checkSandbox(template, pins));
  assert.throws(() => checkSandbox(text, {}));
  assert.throws(() => checkSandbox(text, { ...pins, PATINA_SANDBOX_DATABASE_ID: crypto.randomUUID() }));
  for (const value of ['https://another.example.org', 'http://sandbox.example.org',
    'https://plugins.example.invalid', 'https://sandbox.example.org/path', 'https://*.example.org']) {
    assert.throws(() => checkSandbox(text, { ...pins, PATINA_SANDBOX_ORIGIN: value }));
  }
});

test('the sandbox rejects alternate workers, environments, databases, routes and logging', () => {
  const changes: ((c: Template) => void)[] = [
    c => c.main = 'src/other.ts',
    c => c.build.command = 'node other.ts',
    c => c.assets.directory = './public',
    c => c.name = 'another-worker',
    c => c.vars.PAYMENT_MODE = 'live',
    c => Reflect.deleteProperty(c, 'secrets'),
    c => c.secrets.required.splice(1, 1),
    c => c.d1_databases[0].database_name = 'another-db',
    c => c.d1_databases[0].database_name = 'patina-plugin-sandbox',
    c => c.d1_databases.push(c.d1_databases[0]),
    c => c.routes[0].pattern = 'another.example.org',
    c => c.assets.run_worker_first = ['/*'],
    c => Reflect.deleteProperty(c, 'ratelimits'),
    c => c.ratelimits[0].simple.limit++,
    c => c.ratelimits[1].namespace_id = c.ratelimits[0].namespace_id,
    c => c.triggers.crons.pop(),
    c => c.workers_dev = true,
    c => c.preview_urls = true,
    c => Object.assign(c, { env: { production: {} } }),
    c => c.logpush = true,
    c => c.observability.enabled = true,
    c => c.observability.logs.invocation_logs = true,
    c => c.observability.traces.enabled = true,
    c => Object.assign(c, { tail_consumers: [{ service: 'another-worker' }] }),
  ];
  for (const change of changes) {
    const config = local();
    change(config);
    assert.throws(() => checkSandbox(JSON.stringify(config), pins), /沙箱配置/);
  }
});

test('Turnstile opt-in pins the public site key and requires the secret binding', () => {
  const config = local();
  const enabled = { ...pins, PATINA_TURNSTILE_SITE_KEY: 'test_site-key' };
  config.vars.TURNSTILE_SITE_KEY = enabled.PATINA_TURNSTILE_SITE_KEY;
  assert.throws(() => checkSandbox(JSON.stringify(config), enabled));
  config.secrets.required.push('TURNSTILE_SECRET_KEY');
  checkSandbox(JSON.stringify(config), enabled);
  assert.throws(() => checkSandbox(JSON.stringify(config), pins));
  assert.throws(() => checkSandbox(JSON.stringify(config), { ...enabled, PATINA_TURNSTILE_SITE_KEY: 'other' }));
});

test('raising mail budgets requires explicit operator pins and valid finite limits', () => {
  const config = local();
  config.vars.MAIL_DAILY_LIMIT = '1000';
  config.vars.MAIL_MONTHLY_LIMIT = '25000';
  const expanded = { ...pins, PATINA_MAIL_DAILY_LIMIT: '1000', PATINA_MAIL_MONTHLY_LIMIT: '25000' };
  checkSandbox(JSON.stringify(config), expanded);
  assert.throws(() => checkSandbox(JSON.stringify(config), pins));
  for (const value of ['0', '-100', '1e6', '25001', 'Infinity', '']) {
    config.vars.MAIL_DAILY_LIMIT = value;
    assert.throws(() => checkSandbox(JSON.stringify(config), { ...expanded, PATINA_MAIL_DAILY_LIMIT: value }));
  }
});

test('only the pinned Patina migration may add its old custom domain', () => {
  const migration = { ...pins, PATINA_SANDBOX_ORIGIN: 'https://patina.ceceliaee.com',
    PATINA_SANDBOX_LEGACY_ORIGIN: 'https://account.ceceliaee.com' };
  const config = local();
  config.vars.PUBLIC_ORIGIN = migration.PATINA_SANDBOX_ORIGIN;
  config.vars.LEGACY_ORIGIN = migration.PATINA_SANDBOX_LEGACY_ORIGIN;
  config.routes = ['patina.ceceliaee.com', 'account.ceceliaee.com']
    .map(pattern => ({ pattern, custom_domain: true }));
  const text = JSON.stringify(config);
  checkSandbox(text, migration);
  for (const change of [{ PATINA_SANDBOX_LEGACY_ORIGIN: undefined },
    { PATINA_SANDBOX_LEGACY_ORIGIN: 'https://other.example.org' },
    { PATINA_SANDBOX_ORIGIN: pins.PATINA_SANDBOX_ORIGIN }]) {
    assert.throws(() => checkSandbox(text, { ...migration, ...change }));
  }
  config.routes[1].pattern = 'other.example.org';
  assert.throws(() => checkSandbox(JSON.stringify(config), migration));
});

test('unknown variables, inline secrets and malformed JSON fail without disclosing values', () => {
  const marker = crypto.randomUUID();
  for (const name of ['EMAIL_ENCRYPTION_KEY', 'EMAIL_INDEX_KEY', 'AUTH_SECRET', 'RESEND_API_KEY',
    'TURNSTILE_SECRET_KEY', 'SECURITY_ALERT_TO', 'OTHER']) {
    const config = local();
    config.vars[name] = marker;
    for (const text of [JSON.stringify(config), '{"' + name + '":' + marker + '}']) {
      assert.throws(() => checkSandbox(text, pins), error => error instanceof Error && !error.message.includes(marker));
    }
  }
});

test('deployed account code has no direct console logging', () => {
  for (const directory of ['src', 'web', 'public']) {
    const root = new URL('../' + directory + '/', import.meta.url);
    for (const file of readdirSync(root, { recursive: true, encoding: 'utf8' })) {
      if (!/\.[cm]?[jt]s$/.test(file)) continue;
      const code = readFileSync(new URL(file, root), 'utf8');
      assert.equal(/\bconsole\s*(?:\.|\[)/.test(code), false, file);
    }
  }
});
