import assert from 'node:assert/strict';
import test, { type TestContext } from 'node:test';
import { demoProvider } from '../dev/local.ts';
import type { Identity } from '../src/types.ts';
import { handler } from '../src/api.ts';
import { day, digest, minute, plan, random } from '../src/common.ts';
import { emailIndex } from '../src/privacy.ts';
import { accountClient, type Client, harness } from './account-harness.ts';

const email = 'reader@example.invalid';
const next = 'new@example.invalid';
const native = (call: Client) => <Action extends 'code' | 'login', Status extends number = 200>(
  action: Action, input: unknown, status?: Status,
) => call(`desktop/${action}`, input, {}, status, null);
const wrong = (code: string) => code === '000000' ? '000001' : '000000';

function clock(t: TestContext) {
  let now = Date.now();
  t.mock.method(Date, 'now', () => now);
  return (minutes = 1) => { now += minutes * minute; };
}

test('login never creates an account, and only identifies an unknown address after OTP verification', async t => {
  const { env, call } = harness(t);
  const advance = clock(t);
  const browser = <Action extends 'code' | 'login', Status extends number = 200>(
    action: Action, input: unknown, status?: Status,
  ) => call(action, input, {}, status);
  for (const send of [browser, native(call)]) {
    const { demoCode: code } = await send('code', { email });
    await send('login', { email, code: wrong(code) }, 400);
    const denied = await send('login', { email, code }, 404);
    assert.equal(denied.cookieHeader, null);
    assert.equal(denied.token, undefined);
    await send('login', { email, code }, 400);
    advance();
  }
  for (const table of ['users', 'sessions', 'approvals', 'login_codes']) {
    assert.equal(env.DB.prepare('SELECT count(*) AS n FROM ' + table).first()?.n, 0);
  }
});

test('registration requires consent and its own code; duplicate and replay never create a session or grant', async t => {
  const { call, env } = harness(t);
  const advance = clock(t);
  const input = { email, purpose: 'register' };
  await call('code', { email, purpose: 'desktop' }, {}, 400);
  const { demoCode: code } = await call('code', input);
  await call('login', { email, code }, {}, 400);
  await native(call)('login', { email, code }, 400);
  for (const agreed of [undefined, false, 'yes']) {
    await call('register', { email, code, agreed }, {}, 400);
  }
  await call('register', { email, code, agreed: true, challenge: 'bad' }, {}, 400);
  const registered = await call('register', { email, code, agreed: true });
  assert.ok(registered.cookieHeader);
  assert.match(registered.cookieHeader, /HttpOnly/);
  assert.equal(registered.grant, undefined);
  await call('register', { email, code, agreed: true }, {}, 400);
  advance();
  const again = await call('code', input);
  const rejected = await call('register', { email, code: again.demoCode, agreed: true, challenge: random() }, {}, 409);
  assert.equal(rejected.grant, undefined);
  assert.equal(rejected.cookieHeader, null);
  assert.equal(env.DB.prepare('SELECT COUNT(*) n FROM sessions').first()?.n, 1);
  assert.equal(env.DB.prepare('SELECT COUNT(*) n FROM approvals').first()?.n, 0);
});

test('native sign-in returns a product-specific session and the exact purchased plugin IDs', async t => {
  const { call, env, login } = harness(t);
  const advance = clock(t);
  const desktop = native(call);
  const otherProduct = handler(demoProvider, () => assert.fail('unexpected email'),
    { ...plan, product: 'second', sku: 'second:service' });
  const other = accountClient(request => otherProduct(request, env));
  const web = await login(email);
  const { id } = await call('orders', { requestId: random(), sku: plan.sku }, web);
  await call('orders/' + id + '/simulate', {}, web);
  advance();
  await call('desktop/code', { email }, {}, 403);
  await call('desktop/code', { email }, web, 403, null);
  await desktop('code', { email, purpose: 'login' }, 400);
  const { demoCode: code } = await desktop('code', { email });
  await call('login', { email, code }, {}, 400);
  await call('register', { email, code, agreed: true }, {}, 400);
  await call('desktop/login', { email, code }, {}, 403);
  await native(other)('login', { email, code }, 400);
  const result = await desktop('login', { email: email.toUpperCase(), code });
  assert.equal(result.cookieHeader, null);
  assert.equal(result.email, email);
  assert.deepEqual(result.ownedPlugins, [plan.pluginId]);
  assert.equal(result.sessionExpiresAt, Date.now() + 30 * day);
  const auth = { authorization: 'Bearer ' + result.token };
  await desktop('login', { email, code }, 400);
  await other('me', undefined, auth, 401);
  await call('me', undefined, auth);
  await call('logout', {}, auth, 200, null);
  await call('me', undefined, auth, 401);
  await call('me', undefined, web);
});

test('a damaged email cannot receive new sessions, and a failed profile query rolls back the desktop login', async t => {
  const { call, env, login } = harness(t);
  const advance = clock(t);
  const desktop = native(call);
  await login(email);
  advance();
  const { demoCode: code } = await desktop('code', { email });
  const { DB } = env;
  const before = DB.prepare('SELECT email_ciphertext FROM users').first();
  DB.prepare("UPDATE users SET email_ciphertext='v1.broken.data'").run();
  await desktop('login', { email, code }, 503);
  assert.ok(before);
  DB.prepare('UPDATE users SET email_ciphertext=?').bind(before.email_ciphertext).run();
  DB.prepare('ALTER TABLE orders RENAME TO unavailable').run();
  await desktop('login', { email, code }, 503);
  assert.equal(DB.prepare("SELECT count(*) AS n FROM sessions WHERE kind='desktop'").first()?.n, 0);
  DB.prepare('ALTER TABLE unavailable RENAME TO orders').run();
  await desktop('login', { email, code });
});

test('logout-all invalidates pending codes for only that user and preserves orders and throttles', async t => {
  const { call, env, login } = harness(t);
  const advance = clock(t);
  const web = await login(email);
  const other = await login(next);
  const { id } = await call('orders', { requestId: random(), sku: plan.sku }, web);
  await call('orders/' + id + '/simulate', {}, web);
  advance();
  const desktop = native(call);
  const { demoCode: code } = await desktop('code', { email });
  const pending = await call('code', { email: next });
  await call('account/delete-code', {}, web);
  await call('account/delete-code', {}, other);
  const challenge = random();
  await call('device/approve', { challenge }, other);
  await call('device/approve', { challenge: random() }, web);
  await call('logout-all', {}, web);
  const index = await emailIndex(env, next);
  const codes = env.DB.prepare('SELECT email_index FROM login_codes').all().results;
  assert.deepEqual(codes.map(row => row.email_index), [index, index]);
  const grants = env.DB.prepare('SELECT challenge FROM approvals').all().results;
  assert.deepEqual(grants.map(row => row.challenge), [challenge]);
  await desktop('login', { email, code }, 400);
  await desktop('code', { email }, 429);
  await call('me', undefined, other);
  await call('login', { email: next, code: pending.demoCode });
  advance();
  const again = await login(email);
  assert.equal((await call('orders', undefined, again)).orders[0].id, id);
  await call('service/access?pluginId=example.counter', undefined, again);
});

test('a stale logout-all cannot revoke a newer browser or clear its pending authorizations', async t => {
  const { call, env, login } = harness(t);
  const advance = clock(t);
  const stale = await login(email);
  const key = await digest(stale.cookie.split('=')[1]);
  advance();
  const fresh = await login(email);
  await call('device/approve', { challenge: random() }, fresh);
  advance();
  const { demoCode: code } = await call('code', { email });
  const batch = env.DB.batch.bind(env.DB);
  t.mock.method(env.DB, 'batch', (statements: Parameters<typeof batch>[0]) => {
    env.DB.prepare('DELETE FROM sessions WHERE digest=?').bind(key).run();
    return batch(statements);
  }, { times: 1 });
  const denied = await call('logout-all', {}, stale, 401);
  assert.equal(denied.cookieHeader, null);
  await call('me', undefined, fresh);
  assert.equal(env.DB.prepare('SELECT COUNT(*) n FROM approvals').first()?.n, 1);
  await call('login', { email, code });
});

test('a failed logout-all rolls back OTP and approval deletion with all sessions', async t => {
  const { call, env, login } = harness(t);
  const advance = clock(t);
  const web = await login(email);
  advance();
  const second = await login(email);
  await call('account/delete-code', {}, web);
  await call('device/approve', { challenge: random() }, web);
  const key = await digest(web.cookie.split('=')[1]);
  env.DB.prepare(`CREATE TRIGGER fail_logout BEFORE DELETE ON sessions WHEN OLD.digest='${key}'
    BEGIN SELECT RAISE(ABORT,'stop'); END`).run();
  await call('logout-all', {}, web, 503);
  await call('me', undefined, web);
  await call('me', undefined, second);
  assert.equal(env.DB.prepare('SELECT COUNT(*) n FROM approvals').first()?.n, 1);
  assert.equal(env.DB.prepare('SELECT COUNT(*) n FROM login_codes').first()?.n, 1);
});

async function changeStart(call: Client, web: Record<string, string>, target = next) {
  const { demoCode } = await call('account/email-code', {}, web);
  const { proof } = await call('account/email-verify', { code: demoCode }, web);
  const { demoCode: code } = await call('account/email-code', { email: target, proof }, web);
  return { code, email: target, proof };
}

test('email change verifies both addresses in one browser and preserves orders, service and active sessions', async t => {
  const sent: [string, string][] = [];
  const { call, env, login } = harness(t, (to, _, purpose) => sent.push([to, purpose]));
  const advance = clock(t);
  const web = await login(email);
  const { id } = await call('orders', { requestId: random(), sku: plan.sku }, web);
  await call('orders/' + id + '/simulate', {}, web);
  const before = await call('me', undefined, web);
  const user = env.DB.prepare('SELECT * FROM users').first<Identity>();
  advance();
  const other = await login(email);
  advance();
  const desktop = native(call);
  const sentCode = await desktop('code', { email });
  const { token } = await desktop('login', { email, code: sentCode.demoCode });
  const auth = { authorization: 'Bearer ' + token };
  await call('device/approve', { challenge: random() }, web);
  await call('account/email-code', {}, auth, 403, null);
  await call('account/email-code', {}, web, 403, 'https://foreign.invalid');
  await call('account/email-code', {}, { cookie: web.cookie }, 412);
  await call('account/email-code', { email: next, proof: random() }, web, 400);
  const { demoCode: oldCode } = await call('account/email-code', {}, web);
  await call('account/delete', { code: oldCode }, web, 400);
  await call('account/email-verify', { code: oldCode }, other, 400);
  const { proof } = await call('account/email-verify', { code: oldCode }, web);
  await call('account/email-verify', { code: oldCode }, web, 400);
  await call('account/email-code', { email: next, proof }, other, 400);
  await call('account/email-code', { email, proof }, web, 400);
  const { demoCode: code } = await call('account/email-code', { email: next, proof }, web);
  assert.deepEqual(sent.slice(-2), [[email, 'email-old'], [next, 'email-new']]);
  const update = { email: next, code, proof };
  await call('account/email', update, other, 400);
  await call('account/email', { ...update, proof: random() }, web, 400);
  await call('account/email', { ...update, email: 'another@example.invalid' }, web, 400);
  await call('account/email', update, web);
  await call('account/email', update, web, 400);
  assert.deepEqual(await call('me', undefined, web), { ...before, email: next });
  assert.equal((await call('me', undefined, auth)).email, next);
  assert.equal((await call('me', undefined, other)).email, next);
  assert.equal((await call('orders', undefined, web)).orders[0].id, id);
  const after = env.DB.prepare('SELECT * FROM users').first<Identity>();
  assert.ok(after && user);
  assert.equal(after.id, user.id);
  assert.equal(after.email_index, await emailIndex(env, next));
  assert.notEqual(after.email_ciphertext, user.email_ciphertext);
  for (const table of ['users', 'login_codes', 'limits', 'sessions', 'approvals']) {
    const rows = JSON.stringify(env.DB.prepare('SELECT * FROM ' + table).all());
    for (const value of [email, next, proof, user.email_index]) assert.ok(!rows.includes(value));
  }
  assert.equal(env.DB.prepare('SELECT COUNT(*) n FROM approvals').first()?.n, 0);
  assert.equal(env.DB.prepare('SELECT COUNT(*) n FROM login_codes').first()?.n, 0);
});

test('an email collision never overwrites the other account or its pending login', async t => {
  const { call, login } = harness(t);
  const advance = clock(t);
  const web = await login(email);
  const other = await login(next);
  advance();
  const update = await changeStart(call, web);
  advance();
  const { demoCode: code } = await call('code', { email: next });
  await call('account/email', update, web, 409);
  await call('account/email', update, web, 400);
  await call('login', { email: next, code });
  assert.equal((await call('me', undefined, web)).email, email);
  assert.equal((await call('me', undefined, other)).email, next);
});

test('a failed email update rolls back revocation and verification and may be retried once', async t => {
  const { call, login, env } = harness(t);
  const web = await login(email);
  const update = await changeStart(call, web);
  await call('device/approve', { challenge: random() }, web);
  env.DB.prepare("CREATE TRIGGER failed BEFORE DELETE ON approvals BEGIN SELECT RAISE(ABORT,'stop'); END").run();
  await call('account/email', update, web, 503);
  assert.equal((await call('me', undefined, web)).email, email);
  assert.equal(env.DB.prepare('SELECT count(*) n FROM approvals').first()?.n, 1);
  env.DB.prepare('DROP TRIGGER failed').run();
  await call('account/email', update, web);
  assert.equal((await call('me', undefined, web)).email, next);
  assert.equal(env.DB.prepare('SELECT count(*) n FROM approvals').first()?.n, 0);
});

test('email verification expires, locks after five guesses and cannot commit after revocation', async t => {
  const { call, login, env } = harness(t);
  const advance = clock(t);
  const web = await login(email);
  const { demoCode: code } = await call('account/email-code', {}, web);
  for (let i = 0; i < 5; i++) await call('account/email-verify', { code: wrong(code) }, web, 400);
  await call('account/email-verify', { code }, web, 400);
  advance();
  let update = await changeStart(call, web);
  advance(5);
  await call('account/email', update, web, 400);
  update = await changeStart(call, web);
  const batch = env.DB.batch.bind(env.DB);
  t.mock.method(env.DB, 'batch', (statements: Parameters<typeof batch>[0]) => {
    env.DB.prepare('DELETE FROM sessions').run();
    return batch(statements);
  });
  await call('account/email', update, web, 400);
  assert.equal(env.DB.prepare('SELECT email_index FROM users').first()?.email_index, await emailIndex(env, email));
});
