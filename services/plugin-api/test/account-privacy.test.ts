import assert from 'node:assert/strict';
import test from 'node:test';
import { cleanup } from '../src/api.ts';
import { day, digest, minute, plan, random } from '../src/common.ts';
import { emailIndex } from '../src/privacy.ts';
import type { Identity } from '../src/types.ts';
import { harness, type LocalEnv } from './account-harness.ts';

const address = 'private+login@example.invalid';
const tables = ['users', 'login_codes', 'limits', 'sessions', 'approvals', 'orders', 'checkout_requests', 'privacy_keys'];
const rows = (db: LocalEnv['DB']) => JSON.stringify(tables.map(name => db.prepare('SELECT * FROM ' + name).all().results));
const buy = () => ({ sku: plan.sku, requestId: random() });

test('login, limits and profile data use ciphertext and a stable lookup without public identifiers', async t => {
  const { env, call, login } = harness(t);
  const { DB } = env;
  let now = Date.now();
  t.mock.method(Date, 'now', () => now);
  const { demoCode } = await call('code', { email: address, purpose: 'register' });
  const index = await emailIndex(env, address);
  const challenge = DB.prepare('SELECT * FROM login_codes').first();
  assert.ok(challenge);
  assert.equal(challenge.email_index, index);
  assert.notEqual(challenge.proof, demoCode);
  assert.ok(!rows(DB).includes(address));
  const { cookieHeader } = await call('register', { email: address.toUpperCase(), code: demoCode, agreed: true });
  assert.ok(cookieHeader);
  const token = cookieHeader.split(';')[0].split('=')[1];
  const saved = DB.prepare('SELECT * FROM users').first<Identity>();
  assert.ok(saved);
  assert.equal(saved.email_index, index);
  assert.match(saved.email_ciphertext, /^v1\./);
  now += 2 * minute;
  const again = await login(address);
  assert.equal(DB.prepare('SELECT COUNT(*) n FROM users').first()?.n, 1);
  assert.deepEqual(DB.prepare('SELECT * FROM users').first(), saved);
  const profile = await call('me', undefined, again);
  assert.equal(profile.email, address);
  assert.deepEqual(Object.keys(profile).sort(), ['cookieHeader', 'email', 'ownedPlugins', 'session']);
  const stored = rows(DB);
  for (const value of [address, token, env.AUTH_SECRET, env.EMAIL_ENCRYPTION_KEY, env.EMAIL_INDEX_KEY]) {
    assert.ok(!stored.includes(value));
  }
});

test('absent or changed keys never send mail, authorize access, clean up or duplicate accounts', async t => {
  let sent = 0;
  const { env, call, login } = harness(t, () => sent++);
  const browser = await login(address);
  const snapshot = rows(env.DB);
  for (const name of ['EMAIL_ENCRYPTION_KEY', 'EMAIL_INDEX_KEY'] as const) {
    const original = env[name];
    for (const key of [undefined, random()]) {
      Object.assign(env, { [name]: key });
      await call('me', undefined, browser, 503);
      await call('code', { email: address }, {}, 503);
      await assert.rejects(cleanup(env, Date.now() + 31 * day, 'demo'), /cleanup failed/);
      assert.equal(rows(env.DB), snapshot);
    }
    env[name] = original;
  }
  assert.equal(sent, 1);
  assert.equal((await call('me', undefined, browser)).email, address);
  env.DB.prepare('DELETE FROM privacy_keys').run();
  await call('code', { email: address }, {}, 503);
  assert.equal(sent, 1);
});

test('tampered email data cannot be returned, mailed or consume a desktop authorization', async t => {
  let sent = 0;
  const { env, call, login } = harness(t, () => sent++);
  const browser = await login(address);
  const other = await login('other@example.invalid');
  const verifier = random();
  await call('device/approve', { challenge: await digest(verifier) }, browser);
  const index = await emailIndex(env, address);
  env.DB.prepare(`UPDATE users SET email_ciphertext=(SELECT email_ciphertext FROM users WHERE email_index<>?)
    WHERE email_index=?`).bind(index, index).run();
  await call('me', undefined, browser, 503);
  await call('account/delete-code', {}, browser, 503);
  await call('device/exchange', { verifier }, {}, 503, null);
  assert.equal(env.DB.prepare('SELECT consumed FROM approvals').first()?.consumed, 0);
  assert.equal(sent, 2);
  await call('me', undefined, other);
});

test('deletion requires the same live web session, same origin and a separate limited email code', async t => {
  const { call, login, env } = harness(t);
  let now = Date.now();
  t.mock.method(Date, 'now', () => now);
  const browser = await login(address);
  now += 2 * minute;
  const another = await login(address);
  await call('account/delete-code', { email: 'stranger@example.invalid' }, browser, 400);
  await call('account/delete-code', {}, browser, 403, 'https://foreign.invalid');
  await call('account/delete-code', {}, { cookie: browser.cookie }, 412);
  const { demoCode: code } = await call('account/delete-code', {}, browser);
  await call('account/delete-code', {}, browser, 429);
  await call('login', { email: address, code }, {}, 400);
  await call('account/delete', { code }, another, 400);
  await call('account/delete', { code, user: 'stranger' }, browser, 400);
  await call('account/delete', { code }, { ...browser, cookie: another.cookie }, 412);
  const wrong = code === '123456' ? '123457' : '123456';
  for (let i = 0; i < 4; i++) await call('account/delete', { code: wrong }, browser, 400);
  await call('account/delete', { code }, browser, 400);
  now += 2 * minute;
  const fresh = await call('account/delete-code', {}, browser);
  now += 5 * minute;
  await call('account/delete', { code: fresh.demoCode }, browser, 400);
  assert.equal(env.DB.prepare('SELECT COUNT(*) n FROM users').first()?.n, 1);
});

test('deletion erases only this account, invalidates outstanding login and all device access', async t => {
  const { env, call, login } = harness(t);
  let now = Date.now();
  t.mock.method(Date, 'now', () => now);
  const browser = await login(address);
  const oldUser = env.DB.prepare('SELECT * FROM users').first<Identity>();
  const other = await login('other@example.invalid');
  assert.ok(oldUser);
  const otherOrder = await call('orders', buy(), other);
  const { id } = await call('orders', buy(), browser);
  for (const order of [id, otherOrder.id]) {
    env.DB.prepare("INSERT INTO limits VALUES('pay-sync:' || ?, ?, 1)").bind(order, now + minute).run();
    env.DB.prepare("INSERT INTO limits VALUES('refund:' || ?, ?, 1)").bind(order, now + day).run();
  }
  await call('orders', buy(), browser);
  await call(`orders/${id}/simulate`, {}, browser);
  await call('orders', buy(), browser);
  const verifier = random();
  await call('device/approve', { challenge: await digest(verifier) }, browser);
  const { token } = await call('device/exchange', { verifier }, {}, 200, null);
  const device = { authorization: 'Bearer ' + token };
  await call('account/delete-code', {}, device, 403, null);
  await call('service/access?pluginId=example.counter', undefined, device);
  now += 2 * minute;
  const pending = await call('code', { email: address });
  const { demoCode: code } = await call('account/delete-code', {}, browser);
  await call('account/delete', { code: code === '000000' ? '111111' : '000000' }, browser, 400);
  assert.ok(env.DB.prepare('SELECT 1 FROM limits WHERE key=?').bind('pay-sync:' + id).first());
  const result = await call('account/delete', { code }, browser);
  assert.ok(env.DB.prepare('SELECT 1 FROM limits WHERE key=?').bind('pay-sync:' + otherOrder.id).first());
  assert.ok(env.DB.prepare('SELECT 1 FROM limits WHERE key=?').bind('refund:' + otherOrder.id).first());
  assert.ok(result.cookieHeader);
  assert.match(result.cookieHeader, /Max-Age=0/);
  const after = rows(env.DB);
  for (const value of [oldUser.id, oldUser.email_index, oldUser.email_ciphertext, id]) assert.ok(!after.includes(value));
  await call('account/delete', { code }, browser, 401);
  await call('me', undefined, browser, 401);
  await call('service/access?pluginId=example.counter', undefined, device, 401);
  await call('login', { email: address, code: pending.demoCode }, {}, 400);
  assert.equal((await call('orders', undefined, other)).orders[0].id, otherOrder.id);
  const newAccount = await login(address);
  assert.deepEqual((await call('orders', undefined, newAccount)).orders, []);
  assert.deepEqual((await call('me', undefined, newAccount)).ownedPlugins, []);
});

test('rollback preserves orders and proof, and revocation wins against an in-flight deletion', async t => {
  const { env, call, login } = harness(t);
  const browser = await login(address);
  await call('orders', buy(), browser);
  const { demoCode: code } = await call('account/delete-code', {}, browser);
  const { DB } = env;
  DB.prepare("CREATE TRIGGER stop_delete BEFORE DELETE ON sessions BEGIN SELECT RAISE(ABORT,'stop'); END").run();
  const before = rows(DB);
  await call('account/delete', { code }, browser, 503);
  assert.equal(rows(DB), before);
  DB.prepare('DROP TRIGGER stop_delete').run();
  const original = DB.batch.bind(DB);
  t.mock.method(DB, 'batch', (statements: Parameters<typeof original>[0]) => {
    DB.prepare('DELETE FROM sessions').run();
    return original(statements);
  });
  await call('account/delete', { code }, browser, 400);
  for (const table of ['orders', 'users', 'checkout_requests']) {
    assert.equal(DB.prepare('SELECT count(*) n FROM ' + table).first()?.n, 1);
  }
});

test('unexpected provider and storage errors do not print or return private fields', async t => {
  const events: unknown[][] = [];
  for (const name of ['log', 'info', 'warn', 'error', 'debug', 'trace'] as const) {
    t.mock.method(console, name, (...args: unknown[]) => events.push(args));
  }
  const { env, call } = harness(t, (email, code) => { throw new Error(email + code); });
  const failed = await call('code', { email: address }, {}, 503);
  assert.ok(!JSON.stringify(failed).includes(address));
  t.mock.method(env.DB, 'prepare', () => { throw new Error(address + env.AUTH_SECRET); });
  await assert.rejects(cleanup(env, Date.now(), 'demo'), { message: 'Plugin account cleanup failed' });
  const response = await call('info', undefined, {}, 503);
  assert.equal(response.error, '服务暂时不可用，请稍后重试');
  assert.equal(events.length, 0);
});
