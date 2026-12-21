import assert from 'node:assert/strict';
import test, { type TestContext } from 'node:test';
import { database, ephemeralKeys } from '../dev/local.ts';
import { day, minute, random } from '../src/common.ts';
import worker from '../src/index.ts';
import { edgeBindings, type LocalEnv, responseString } from './account-harness.ts';

const origin = 'https://patina.example.invalid';
const legacy = 'https://legacy.example.invalid';
const ip = '192.0.2.36';
const register = { email: 'sample@example.invalid', purpose: 'register' };
const cron = { cron: '*/10 * * * *' };

function setup(t: TestContext, limit?: Parameters<typeof edgeBindings>[0]) {
  const env: LocalEnv = { ...ephemeralKeys(), ...edgeBindings(limit), PAYMENT_MODE: 'sandbox', PUBLIC_ORIGIN: origin,
    LEGACY_ORIGIN: legacy, DB: database(), RESEND_API_KEY: random(), MAIL_FROM: 'test@example.invalid' };
  const network = t.mock.method(globalThis, 'fetch');
  network.mock.mockImplementation(async () => { throw new Error('Unexpected network'); });
  t.after(() => env.DB.close());
  const post = (path: string, data: unknown, extra: Record<string, string> = {}, host = origin) =>
    worker.fetch(new Request(host + '/v1/' + path, {
      method: 'POST', body: JSON.stringify(data),
      headers: { 'content-type': 'application/json', 'cf-connecting-ip': ip,
        ...(!path.startsWith('desktop/') && { origin }), ...extra },
    }), env);
  const hits = (key: string) => env.DB.prepare('SELECT hits FROM limits WHERE key=?').bind(key).first()?.hits;
  return { env, post, network, hits };
}

test('edge denial precedes D1 and shares opaque buckets across hosts, orders and anonymous clients', async t => {
  const seen: [string, string][] = [];
  const { env, post, network } = setup(t, (bucket, { key }) => {
    seen.push([bucket, key]);
    return { success: false };
  });
  const db = t.mock.method(env.DB, 'prepare', () => assert.fail('unexpected D1 access'));
  const a = 'orders/' + 'a'.repeat(32) + '/query';
  const b = 'orders/' + 'b'.repeat(32) + '/resume';
  for (const path of ['code', 'desktop/code', 'desktop/login', 'login', 'orders', a, b, 'logout']) {
    const res = await post(path, {}, { 'x-forwarded-for': random() }, path === 'desktop/code' ? legacy : origin);
    assert.equal(res.status, 429);
    assert.equal(res.headers.get('retry-after'), '60');
  }
  const refused = await post('alipay/notify', {});
  assert.equal(refused.status, 400);
  assert.equal(await refused.text(), 'failure');
  assert.deepEqual(seen.map(row => row[0]), ['MAIL', 'MAIL', 'AUTH', 'AUTH', 'ORDER', 'ORDER', 'ORDER', 'API', 'API']);
  assert.equal(new Set(seen.slice(0, -1).map(row => row[1])).size, 1);
  assert.notEqual(seen.at(-1)?.[1], seen.at(-2)?.[1]);
  assert.equal(JSON.stringify(seen).includes(ip), false);
  delete env.MAIL_LIMITER;
  assert.equal((await post('code', register)).status, 503);
  assert.equal((await post('code', register, { 'content-length': '17000' })).status, 413);
  assert.equal((await post('code', register, { 'content-encoding': 'gzip' })).status, 415);
  assert.equal(db.mock.callCount(), 0);
  assert.equal(network.mock.callCount(), 0);
});

test('only repeated browser code requests require a verified token and no email is sent on challenge', async t => {
  const { env, post, network, hits } = setup(t);
  env.TURNSTILE_SITE_KEY = 'site-key';
  env.TURNSTILE_SECRET_KEY = random();
  const token = random();
  const verified = { success: true, hostname: new URL(origin).hostname, action: 'patina_code' };
  network.mock.mockImplementation(async (url, options) => {
    if (url === 'https://api.resend.com/emails') return Response.json({});
    assert.equal(url, 'https://challenges.cloudflare.com/turnstile/v0/siteverify');
    assert.ok(options?.body instanceof URLSearchParams);
    assert.equal(options.redirect, 'manual');
    assert.deepEqual(Object.fromEntries(options.body), { secret: env.TURNSTILE_SECRET_KEY, response: token });
    return Response.json(verified);
  });
  for (let i = 0; i < 3; i++) {
    assert.equal((await post('code', { email: i + '@example.invalid' })).status, 200);
  }
  const prompt = await post('code', register);
  assert.equal(prompt.status, 403);
  assert.equal(await responseString(prompt, 'turnstileSiteKey'), env.TURNSTILE_SITE_KEY);
  assert.equal(network.mock.callCount(), 3);
  const input = { ...register, turnstileToken: token };
  for (const mismatch of [{ success: false }, { hostname: 'other.invalid' }, { action: 'other' }]) {
    network.mock.mockImplementationOnce(async () => Response.json({ ...verified, ...mismatch }));
    assert.equal((await post('code', input)).status, 403);
  }
  assert.equal(hits('mail-total'), 3);
  assert.equal((await post('code', input)).status, 200);
  assert.equal((await post('desktop/code', { email: 'desktop@example.invalid' })).status, 200);
  assert.equal(hits('mail-total'), 5);
  assert.equal((await post('desktop/code', input)).status, 400);
  assert.equal(JSON.stringify(env.DB.prepare('SELECT * FROM limits').all()).includes(token), false);
});

test('incomplete or unavailable challenge verification fails without disclosing secrets or issuing a code', async t => {
  const { env, post, network, hits } = setup(t);
  env.TURNSTILE_SITE_KEY = 'test';
  assert.equal((await post('code', register)).status, 503);
  env.TURNSTILE_SECRET_KEY = random();
  assert.equal((await post('code', { ...register, turnstileToken: 'x'.repeat(2049) })).status, 400);
  network.mock.mockImplementationOnce(() => { throw new Error(env.TURNSTILE_SECRET_KEY); });
  const refused = await post('code', { ...register, turnstileToken: random() });
  assert.equal(refused.status, 503);
  assert.equal((await refused.text()).includes(env.TURNSTILE_SECRET_KEY), false);
  assert.equal(network.mock.callCount(), 1);
  assert.equal(hits('mail-total'), undefined);
});

test('security summaries contain only aggregates, coalesce overlapping triggers and share the mail budget', async t => {
  const { env, post, network, hits } = setup(t);
  for (let i = 0; i < 12; i++) {
    assert.equal((await post('login', { email: register.email, code: '123456' })).status, 400);
  }
  for (let i = 0; i < 3; i++) assert.equal((await post('alipay/notify', {})).status, 400);
  assert.equal(hits('security:notify'), 3);
  assert.equal(hits('security:auth'), 12);
  await worker.scheduled(cron, env);
  assert.equal(network.mock.callCount(), 0);
  env.SECURITY_ALERT_TO = 'admin@example.invalid';
  env.DB.prepare("INSERT INTO limits VALUES('mail-total',?,70)").bind(Date.now() + day).run();
  network.mock.mockImplementation(async () => Response.json({}));
  await Promise.all([worker.scheduled(cron, env), worker.scheduled(cron, env)]);
  assert.equal(network.mock.callCount(), 1);
  const [url, options] = network.mock.calls[0].arguments;
  assert.equal(url, 'https://api.resend.com/emails');
  assert.ok(typeof options?.body === 'string');
  const message: { to: string[]; text: string } = JSON.parse(options.body);
  assert.deepEqual(message.to, [env.SECURITY_ALERT_TO]);
  assert.match(message.text, /拒绝 12 次/);
  assert.match(message.text, /支付通知未被接受 3 次/);
  assert.match(message.text, /当日发信额度已使用 70 次/);
  assert.ok(env.RESEND_API_KEY);
  for (const secret of [register.email, ip, '123456', env.AUTH_SECRET, env.RESEND_API_KEY]) {
    assert.equal(message.text.includes(secret), false);
  }
  assert.equal(hits('mail-total'), 71);
  assert.equal(hits('mail-month'), 1);
  const later = Date.now() + 61 * minute;
  t.mock.method(Date, 'now', () => later);
  await worker.scheduled(cron, env);
  assert.equal(network.mock.callCount(), 1);
});

test('scheduled alerts respect the account reserve, the database marker and sanitized delivery failures', async t => {
  const { env, network } = setup(t);
  env.SECURITY_ALERT_TO = 'operator@example.invalid';
  env.DB.prepare("INSERT INTO limits VALUES('mail-total',?,94)").bind(Date.now() + day).run();
  await assert.rejects(worker.scheduled(cron, { ...env, PAYMENT_MODE: 'live' }), /maintenance failed/);
  await worker.scheduled(cron, env);
  assert.equal(network.mock.callCount(), 0);
  env.DB.prepare("UPDATE limits SET hits=80 WHERE key='mail-total'").run();
  const later = Date.now() + 61 * minute;
  t.mock.method(Date, 'now', () => later);
  network.mock.mockImplementation(() => { throw new Error(env.SECURITY_ALERT_TO); });
  await assert.rejects(worker.scheduled(cron, env), { message: 'Plugin sandbox maintenance failed' });
  assert.equal(network.mock.callCount(), 1);
});
