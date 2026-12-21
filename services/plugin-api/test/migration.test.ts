import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';
import { database, ephemeralKeys } from '../dev/local.ts';
import { digest, random } from '../src/common.ts';
import worker from '../src/index.ts';
import { edgeBindings, type LocalEnv, responseString } from './account-harness.ts';

const current = 'https://patina.ceceliaee.com';
const previous = 'https://account.ceceliaee.com';
const bindings = { PUBLIC_ORIGIN: current, LEGACY_ORIGIN: previous, PAYMENT_MODE: 'sandbox', ...edgeBindings() };

test('only account page paths use the static shell and root redirects do not forward query data', async t => {
  const site = { ...bindings, DB: database(), ...ephemeralKeys() };
  t.after(() => site.DB.close());
  const rules = readFileSync(new URL('../public/_redirects', import.meta.url), 'utf8');
  const pages = ['/register', '/login', '/account', '/account/services', '/terms', '/privacy'];
  assert.deepEqual(rules.trim().split(/\r?\n/).sort(), pages.map(p => p + ' / 200').sort());
  for (const host of [previous, current]) {
    for (const method of ['GET', 'HEAD']) {
      const response = await worker.fetch(new Request(host + '/?return=https://other.example', { method }), site);
      assert.equal(response.status, 302);
      assert.equal(response.headers.get('location'), current + '/account');
      assert.equal(response.headers.get('cache-control'), 'no-store');
      assert.equal(response.headers.get('referrer-policy'), 'no-referrer');
    }
    assert.equal((await worker.fetch(new Request(host + '/unknown'), site)).status, 404);
  }
  const other = await worker.fetch(new Request('https://other.example/'), site);
  assert.equal(other.headers.get('location'), null);
});

test('registration and management still work for an old desktop without accepting web sessions on its host', async t => {
  const env: LocalEnv = { ...bindings, DB: database(), ...ephemeralKeys(), MAIL_FROM: 'test@example.invalid', RESEND_API_KEY: 'test' };
  t.after(() => env.DB.close());
  let code: string | undefined;
  t.mock.method(globalThis, 'fetch', async (url: string, init: { body: string }) => {
    assert.equal(url, 'https://api.resend.com/emails');
    const mail: { text: string } = JSON.parse(init.body);
    code = mail.text.match(/验证码为 (\d{6})/)?.[1];
    return Response.json({});
  });
  const call = (host: string, path: string, input?: unknown, headers: Record<string, string> = {}) =>
    worker.fetch(new Request(host + '/v1/' + path, {
      method: input ? 'POST' : 'GET', headers: { 'content-type': 'application/json', ...headers },
      body: JSON.stringify(input),
    }), env);
  const web = { origin: current };
  const email = 'migration@example.invalid', verifier = random();
  assert.equal((await call(current, 'code', { email, purpose: 'register' }, web)).status, 200);
  const registration = await call(current, 'register', {
    email, code, agreed: true, challenge: await digest(verifier),
  }, web);
  const grant = await responseString(registration, 'grant');
  const input = { code: grant, verifier };
  const exchange = await call(previous, 'desktop/exchange', input);
  assert.equal(exchange.status, 200);
  const native = { authorization: 'Bearer ' + await responseString(exchange, 'token') };
  assert.equal((await call(current, 'desktop/exchange', input)).status, 410);
  assert.equal((await call(previous, 'me', undefined, native)).status, 200);
  const ticket = await responseString(await call(previous, 'desktop/browser-ticket', {}, native), 'ticket');
  const session = await call(current, 'browser/exchange', { ticket }, web);
  assert.equal(session.status, 200);
  const header = session.headers.get('set-cookie');
  assert.ok(header);
  const cookie = header.split(';')[0];
  assert.equal((await call(current, 'me', undefined, { cookie })).status, 200);
  assert.equal((await call(previous, 'me', undefined, { cookie })).status, 410);
  assert.equal((await call(previous, 'browser/exchange', { ticket }, web)).status, 410);
  assert.equal((await call(previous, 'code', { email }, { origin: previous })).status, 410);
  assert.equal((await call(previous, 'desktop/login', { email, code }, web)).status, 410);
  assert.equal((await call(current, 'logout', {}, { ...native, origin: previous })).status, 403);
  assert.equal((await call(previous, 'logout', {}, native)).status, 200);
  assert.equal((await call(previous, 'me', undefined, native)).status, 401);
  delete env.LEGACY_ORIGIN;
  assert.equal((await call(previous, 'me', undefined, native)).status, 503);
});
