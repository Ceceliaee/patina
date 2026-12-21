import assert from 'node:assert/strict';
import test, { type TestContext } from 'node:test';
import { demoProvider } from '../dev/local.ts';
import { handler } from '../src/api.ts';
import { digest, plan, random } from '../src/common.ts';
import { accountClient, harness } from './account-harness.ts';

async function registration(t: TestContext) {
  const { env, call } = harness(t);
  const verifier = random(), email = 'register@example.test';
  const { demoCode } = await call('code', { email, purpose: 'register' });
  const { grant, cookieHeader } = await call('register', {
    email, code: demoCode, agreed: true, challenge: await digest(verifier),
  });
  assert.ok(cookieHeader);
  const cookie = cookieHeader.split(';')[0];
  const { session } = await call('me', undefined, { cookie });
  assert.ok(session);
  const auth = { cookie, 'x-patina-session': session };
  const other = handler(demoProvider, () => assert.fail('unexpected email'),
    { ...plan, product: 'second', sku: 'second:test' });
  const secondary = accountClient(request => other(request, env));
  assert.ok(grant);
  const input = { code: grant, verifier };
  const connect = async () => {
    const { token, cookieHeader, email: linked } = await call('desktop/exchange', input, {}, 200, null);
    assert.equal(cookieHeader, null);
    assert.equal(linked, email);
    return { authorization: 'Bearer ' + token };
  };
  return { env, call, secondary, auth, input, connect };
}

test('registration needs both local verifier and callback grant, scoped to one product and one use', async t => {
  const { call, secondary, input, connect } = await registration(t);
  await call('desktop/exchange', input, {}, 403);
  await call('desktop/exchange', input, { cookie: 'irrelevant=1' }, 403, null);
  await call('desktop/exchange', { ...input, verifier: random() }, {}, 410, null);
  await call('desktop/exchange', { ...input, code: random() }, {}, 410, null);
  await secondary('desktop/exchange', input, {}, 410, null);
  await call('device/exchange', { verifier: input.verifier }, {}, 202, null);
  const desktop = await connect();
  await call('desktop/exchange', input, {}, 410, null);
  await secondary('me', undefined, desktop, 401);
});

test('desktop management tickets expire, cannot be used as a token, and depend on a live desktop', async t => {
  const { call, env, secondary, auth, connect } = await registration(t);
  const desktop = await connect();
  const mint = async () => (await call('desktop/browser-ticket', {}, desktop, 200, null)).ticket;
  await call('desktop/browser-ticket', {}, auth, 403);
  await call('desktop/browser-ticket', {}, desktop, 403);
  const ticket = await mint();
  await call('me', undefined, { authorization: 'Bearer ' + ticket }, 401);
  await call('browser/exchange', { ticket }, {}, 403, null);
  await secondary('browser/exchange', { ticket }, {}, 410);
  env.DB.prepare('UPDATE approvals SET expires_at=0').run();
  await call('browser/exchange', { ticket }, {}, 410);
  const later = await mint();
  await call('logout', {}, desktop, 200, null);
  await call('browser/exchange', { ticket: later }, {}, 410);
  await call('me', undefined, auth);
});

test('one management click grants one browser session and rotates the prior cookie', async t => {
  const { call, auth, connect } = await registration(t);
  const desktop = await connect();
  const { ticket } = await call('desktop/browser-ticket', {}, desktop, 200, null);
  const { cookieHeader } = await call('browser/exchange', { ticket }, auth);
  assert.ok(cookieHeader);
  assert.match(cookieHeader, /HttpOnly; SameSite=Lax/);
  const cookie = cookieHeader.split(';')[0];
  assert.notEqual(cookie, auth.cookie);
  await call('me', undefined, auth, 401);
  await call('browser/exchange', { ticket }, {}, 410);
  const { session } = await call('me', undefined, { cookie });
  assert.ok(session);
  const next = await call('desktop/browser-ticket', {}, desktop, 200, null);
  await call('logout-all', {}, { cookie, 'x-patina-session': session });
  await call('me', undefined, desktop, 401);
  await call('browser/exchange', { ticket: next.ticket }, {}, 410);
});

test('logout in another tab during ticket exchange cannot be overwritten', async t => {
  const { call, auth, env, connect } = await registration(t);
  const desktop = await connect();
  const { ticket } = await call('desktop/browser-ticket', {}, desktop, 200, null);
  const batch = env.DB.batch;
  env.DB.batch = statements => {
    env.DB.prepare("DELETE FROM sessions WHERE kind='browser'").run();
    return batch(statements);
  };
  const result = await call('browser/exchange', { ticket }, auth, 410);
  assert.equal(result.cookieHeader, null);
  assert.equal(env.DB.prepare("SELECT COUNT(*) n FROM sessions WHERE kind='browser'").first()?.n, 0);
  await call('me', undefined, desktop);
});

test('expired or revoked registration link cannot complete desktop sign-in', async t => {
  for (const expired of [true, false]) {
    const { call, env, auth, input } = await registration(t);
    if (expired) env.DB.prepare('UPDATE approvals SET expires_at=0').run();
    else await call('logout-all', {}, auth);
    await call('desktop/exchange', input, {}, 410, null);
    assert.equal(env.DB.prepare("SELECT COUNT(*) n FROM sessions WHERE kind='desktop'").first()?.n, 0);
  }
});
