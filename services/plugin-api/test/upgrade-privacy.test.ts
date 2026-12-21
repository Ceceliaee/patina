import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { constants, DatabaseSync } from 'node:sqlite';
import test, { type TestContext } from 'node:test';
import { ephemeralKeys, wrapDatabase } from '../dev/local.ts';
import type { Identity } from '../src/types.ts';
import { accountEmail } from '../src/accounts.ts';
import { checkEnvironment } from '../src/database.ts';
import { emailIndex } from '../src/privacy.ts';

const file = new URL('../migrations/0001_accounts.sql', import.meta.url);
const schema = readFileSync(file, 'utf8');
const sandbox = readFileSync(new URL('../migrations/0002_sandbox.sql', import.meta.url), 'utf8');
// Match the maintenance Worker's Text rule for exactly this import.
const hooks = registerHooks({
  load(url, context, next) {
    if (url !== file.href) return next(url, context);
    return { format: 'module', shortCircuit: true, source: 'export default ' + JSON.stringify(schema) };
  },
});
const { default: worker } = await import('../dev/upgrade-privacy.ts').finally(() => hooks.deregister());
const failed = { message: 'Plugin sandbox privacy migration refused or failed' };

function legacy(t: TestContext) {
  const db = new DatabaseSync(':memory:');
  t.after(() => db.close());
  db.exec(`CREATE TABLE users (id TEXT PRIMARY KEY, email TEXT NOT NULL UNIQUE, created_at INTEGER NOT NULL) STRICT;
    CREATE TABLE login_codes (email TEXT PRIMARY KEY, proof TEXT NOT NULL,
      expires_at INTEGER NOT NULL, attempts INTEGER NOT NULL DEFAULT 0) STRICT;`);
  db.exec(schema.slice(schema.indexOf('CREATE TABLE limits'), schema.indexOf('CREATE TRIGGER')));
  db.exec(sandbox);
  db.exec(`INSERT INTO users VALUES ('u','user@example.invalid',123), ('v','other@example.invalid',456);
    INSERT INTO login_codes VALUES ('user@example.invalid','proof',123,0);
    INSERT INTO limits VALUES ('hour:temporary',123,1);
    INSERT INTO sessions VALUES ('digest','u','browser',345);
    INSERT INTO approvals VALUES ('challenge','u',345,0);
    INSERT INTO orders(id,user_id,request_id,mode,sku,subject,amount_fen,created_at,status,trade_no,paid_at)
      VALUES ('order','u','request','sandbox','service','test',1,111,'paid','trade',222);
    INSERT INTO checkout_requests VALUES ('u','sandbox','request','order');`);
  const env = { DB: wrapDatabase(db), PRIVACY_MIGRATION: 'encrypt-sandbox', PAYMENT_MODE: 'sandbox',
    PUBLIC_ORIGIN: 'https://api.example.invalid', ...ephemeralKeys() };
  const upgrade = () => worker.scheduled({}, env);
  const related = () => ['sessions', 'approvals', 'orders', 'checkout_requests']
    .map(table => db.prepare('SELECT * FROM ' + table).all());
  return { db, env, upgrade, related };
}

test('scheduled-only migration seals emails in one transaction, preserves links and installs account deletion', async t => {
  assert.equal('fetch' in worker, false);
  const { db, env, upgrade, related } = legacy(t);
  const before = related();
  const { prepare } = env.DB;
  env.DB.prepare = sql => {
    assert.doesNotMatch(sql, /@example\.invalid/);
    const statement = prepare(sql);
    const { bind } = statement;
    statement.bind = (...args) => {
      assert.doesNotMatch(JSON.stringify(args), /@/);
      return bind.call(statement, ...args);
    };
    return statement;
  };
  const batch = t.mock.method(env.DB, 'batch');
  await upgrade();
  assert.equal(batch.mock.callCount(), 1);
  assert.deepEqual(related(), before);
  assert.deepEqual(db.prepare('PRAGMA foreign_key_check').all(), []);
  assert.equal(db.prepare('PRAGMA defer_foreign_keys').get()?.defer_foreign_keys, 0);
  for (const table of ['login_codes', 'limits']) {
    assert.equal(db.prepare('SELECT count(*) AS n FROM ' + table).get()?.n, 0);
  }
  const users = env.DB.prepare('SELECT * FROM users ORDER BY id').all<Identity & { created_at: number }>().results;
  assert.deepEqual(users.map(u => [u.id, u.created_at]), [['u', 123], ['v', 456]]);
  assert.doesNotMatch(JSON.stringify(users), /@/);
  assert.equal(await accountEmail(env, users[0]), 'user@example.invalid');
  assert.equal(await accountEmail(env, users[1]), 'other@example.invalid');
  assert.equal(await emailIndex(env, 'user@example.invalid'), users[0].email_index);
  await checkEnvironment(env, 'sandbox', env.PUBLIC_ORIGIN);
  await assert.rejects(checkEnvironment({ ...env, ...ephemeralKeys() }, 'sandbox', env.PUBLIC_ORIGIN));
  await assert.rejects(upgrade(), failed);
  assert.deepEqual(db.prepare('SELECT * FROM users ORDER BY id').all(), users);
  db.exec("DELETE FROM users WHERE id='u'");
  assert.deepEqual(related(), [[], [], [], []]);
  assert.equal(db.prepare('SELECT id FROM users').get()?.id, 'v');
});

test('D1 private metadata is listed but its foreign keys cannot be inspected', async t => {
  const { db, upgrade } = legacy(t);
  db.exec('CREATE TABLE _cf_KV (key TEXT PRIMARY KEY, value BLOB)');
  db.setAuthorizer((action, operation, table) =>
    action === constants.SQLITE_PRAGMA && operation === 'foreign_key_list' && table === '_cf_KV'
      ? constants.SQLITE_DENY : constants.SQLITE_OK);
  assert.throws(() => db.prepare("SELECT * FROM pragma_foreign_key_list('_cf_KV')").all(), /not authorized/);
  await upgrade();
  assert.equal(db.prepare('SELECT count(email_ciphertext) AS n FROM users').get()?.n, 2);
});

test('wrong bindings, missing schema, cascading references and missing keys stop before reading emails', async t => {
  const changes: ((db: DatabaseSync, env: Partial<ReturnType<typeof legacy>['env']>) => void)[] = [
    (_db, env) => { delete env.PRIVACY_MIGRATION; },
    (_db, env) => { env.PAYMENT_MODE = 'demo'; },
    (_db, env) => { delete env.EMAIL_ENCRYPTION_KEY; },
    db => db.exec('DROP TABLE plugin_environment'),
    db => db.exec('DELETE FROM plugin_environment'),
    db => db.exec("UPDATE orders SET mode='demo'"),
    db => db.exec("UPDATE checkout_requests SET mode='demo'"),
    db => db.exec('DROP TABLE checkout_requests'),
    db => db.exec('ALTER TABLE orders DROP COLUMN paid_at_from_query'),
    db => db.exec('ALTER TABLE users ADD COLUMN extra TEXT'),
    db => db.exec('CREATE TABLE extra (uid TEXT REFERENCES users(id) ON DELETE CASCADE)'),
    db => db.exec('CREATE TABLE _cf_other (uid TEXT REFERENCES USERS(id) ON DELETE CASCADE)'),
  ];
  for (const change of changes) {
    const { db, env, upgrade } = legacy(t);
    change(db, env);
    const queries = t.mock.method(env.DB, 'prepare');
    const batch = t.mock.method(env.DB, 'batch');
    await assert.rejects(upgrade(), failed);
    assert.equal(batch.mock.callCount(), 0);
    for (const call of queries.mock.calls) assert.doesNotMatch(call.arguments[0], /\bemail\b/);
  }
});

test('a changed account snapshot or marker aborts the entire write transaction', async t => {
  for (const change of [
    "INSERT INTO users VALUES ('w','new@example.invalid',111)",
    "UPDATE users SET created_at=234 WHERE id='u'",
    "UPDATE users SET id='w' WHERE id='v'",
    'DELETE FROM plugin_environment',
    "UPDATE orders SET mode='demo'",
  ]) {
    const { db, env, upgrade } = legacy(t);
    const { batch } = env.DB;
    env.DB.batch = statements => {
      db.exec(change);
      return batch(statements);
    };
    await assert.rejects(upgrade(), failed);
    assert.equal(db.prepare("SELECT count(*) AS n FROM sqlite_schema WHERE name='privacy_keys'").get()?.n, 0);
    assert.equal(db.prepare("SELECT email FROM users WHERE id='u'").get()?.email, 'user@example.invalid');
    assert.equal(db.prepare('SELECT count(*) AS n FROM login_codes').get()?.n, 1);
  }
});

test('a duplicate normalized email rolls back even after rebuilding the parent table', async t => {
  const { db, upgrade, related } = legacy(t);
  db.exec("UPDATE users SET email='USER@example.invalid' WHERE id='v'");
  const before = related();
  await assert.rejects(upgrade(), failed);
  assert.deepEqual(related(), before);
  assert.equal(db.prepare('SELECT count(email) AS n FROM users').get()?.n, 2);
  assert.equal(db.prepare('SELECT count(*) AS n FROM login_codes').get()?.n, 1);
  assert.equal(db.prepare('SELECT count(*) AS n FROM limits').get()?.n, 1);
  assert.deepEqual(db.prepare('PRAGMA foreign_key_check').all(), []);
});
