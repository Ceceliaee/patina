import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import test, { type TestContext } from 'node:test';
import { database, demoProvider, ephemeralKeys } from '../dev/local.ts';
import { accountClient, edgeBindings, harness, responseString } from './account-harness.ts';
import { cleanup, handler } from '../src/api.ts';
import { day, digest, plan, random } from '../src/common.ts';
import { settle } from '../src/orders.ts';
import { emailIndex, encryptEmail } from '../src/privacy.ts';
import worker from '../src/index.ts';

async function seedUser(db: DatabaseSync) {
  const keys = ephemeralKeys();
  const email = 'tester@example.invalid';
  const index = await emailIndex(keys, email);
  db.prepare("INSERT INTO users(id,email_index,email_ciphertext,created_at) VALUES ('u',?,?,1)")
    .run(index, await encryptEmail(keys, email, 'u', index));
}

const migration = (file: string) => readFileSync(new URL('../migrations/' + file, import.meta.url), 'utf8');

test('the shared schema supports checkout without marking the database as a sandbox', async t => {
  const db = new DatabaseSync(':memory:');
  t.after(() => db.close());
  db.exec(migration('0001_accounts.sql'));
  assert.equal(db.prepare("SELECT name FROM sqlite_schema WHERE name='plugin_environment'").get(), undefined);
  await seedUser(db);
  db.exec(`INSERT INTO orders(id,user_id,request_id,mode,sku,subject,amount_fen,created_at)
    VALUES ('one','u','request','demo','service','test',1,1);
    INSERT INTO checkout_requests(user_id,mode,request_id,order_id)
      VALUES ('u','demo','request','one');`);
  assert.equal(db.prepare('SELECT paid_at_from_query FROM orders').get()?.paid_at_from_query, 0);
  assert.throws(() => db.exec('UPDATE orders SET paid_at_from_query=2'), /CHECK constraint failed/);
  assert.throws(() => db.exec("INSERT INTO checkout_requests VALUES ('u','demo','request','one')"),
    /UNIQUE constraint failed/);
});

test('the sandbox migration preserves account history and refuses mixed orders', async t => {
  const mark = migration('0002_sandbox.sql');
  for (const mixed of [false, true]) {
    const db = new DatabaseSync(':memory:');
    t.after(() => db.close());
    db.exec(migration('0001_accounts.sql'));
    await seedUser(db);
    db.exec(`INSERT INTO orders(id,user_id,request_id,mode,sku,subject,amount_fen,created_at,status,trade_no,paid_at)
        VALUES ('one','u','request','sandbox','service','test',1,1,'paid','ref',2);
      INSERT INTO checkout_requests(user_id,mode,request_id,order_id)
        VALUES ('u','sandbox','request','one');`);
    if (mixed) {
      db.exec(`INSERT INTO orders(id,user_id,request_id,mode,sku,subject,amount_fen,created_at)
        VALUES ('two','u','request','demo','service','test',1,1);`);
    }
    const history = () => db.prepare('SELECT email_index,email_ciphertext,orders.* FROM users JOIN orders ON users.id = user_id ORDER BY orders.id').all();
    const before = history();
    if (mixed) {
      assert.throws(() => db.exec(mark), /CHECK constraint failed/);
      assert.equal(db.prepare('SELECT count(*) AS n FROM plugin_environment').get()?.n, 0);
    } else {
      db.exec(mark);
      assert.equal(db.prepare('SELECT mode FROM plugin_environment WHERE id=1').get()?.mode, 'sandbox');
    }
    assert.deepEqual(history(), before);
    assert.equal(db.prepare("SELECT order_id FROM checkout_requests WHERE request_id='request'").get()?.order_id, 'one');
  }
});

test('an unmarked, wrong or incomplete sandbox cannot issue codes or run cleanup', async t => {
  const env = { PUBLIC_ORIGIN: 'https://plugins.example.invalid', ...ephemeralKeys(), ...edgeBindings(), PAYMENT_MODE: 'sandbox',
    MAIL_FROM: 'test@example.invalid', RESEND_API_KEY: 'test-only' };
  const send = t.mock.method(globalThis, 'fetch', () => assert.fail('unexpected email'));
  const wrong = database({ sandbox: false });
  wrong.prepare('CREATE TABLE plugin_environment(id INTEGER PRIMARY KEY, mode TEXT)').run();
  wrong.prepare("INSERT INTO plugin_environment VALUES(1, 'live')").run();
  const empty = database();
  empty.prepare('DELETE FROM plugin_environment').run();
  for (const changes of [
    { PAYMENT_MODE: 'live' }, { PAYMENT_MODE: 'demo' }, { PUBLIC_ORIGIN: 'http://127.0.0.1:8787' },
    { PUBLIC_ORIGIN: env.PUBLIC_ORIGIN + '/extra' }, { AUTH_SECRET: 'short' },
    { DB: database({ sandbox: false }) }, { DB: wrong }, { DB: empty },
  ]) {
    const DB = changes.DB ?? database();
    t.after(() => DB.close());
    DB.prepare("INSERT INTO limits VALUES('expired',1,1)").run();
    const config = { ...env, DB, ...changes };
    const result = await worker.fetch(new Request(new URL('/v1/code', config.PUBLIC_ORIGIN), {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', origin: config.PUBLIC_ORIGIN },
      body: JSON.stringify({ email: 'tester@example.invalid' }),
    }), config);
    assert.equal(result.status, 503);
    assert.doesNotMatch(await result.text(), /SELECT|plugin_environment|sqlite|test-only/i);
    await assert.rejects(worker.scheduled({}, config));
    assert.deepEqual(DB.prepare('SELECT key FROM limits').all().results.map(r => r.key), ['expired']);
    assert.equal(DB.prepare('SELECT count(*) AS n FROM login_codes').first()?.n, 0);
  }
  assert.equal(send.mock.callCount(), 0);
});

test('the scheduled job clears expired rows only in the marked sandbox', async t => {
  const DB = database();
  t.after(() => DB.close());
  DB.prepare("INSERT INTO limits VALUES('expired',1,1),('active',?,1)").bind(Date.now() + day).run();
  await worker.scheduled({}, {
    DB, ...ephemeralKeys(), PUBLIC_ORIGIN: 'https://api.example.invalid', PAYMENT_MODE: 'sandbox',
  });
  assert.deepEqual(DB.prepare('SELECT key FROM limits').all().results.map(r => r.key), ['active']);
});

test('only the configured HTTPS origin serves account requests before checkout is enabled', async t => {
  const host = 'https://api.example.invalid';
  const previous = 'https://previous.example.invalid';
  const env = { DB: database(), ...ephemeralKeys(), ...edgeBindings(), PUBLIC_ORIGIN: host, PAYMENT_MODE: 'sandbox' };
  t.after(() => env.DB.close());
  const get = (url: string) => worker.fetch(new Request(url), env);
  const response = await get(host + '/v1/info');
  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), { plugins: [plan], mode: 'sandbox', ready: false });
  assert.equal((await get(host + '/v1/me')).status, 401);
  assert.equal((await get(previous + '/v1/info')).status, 503);
  const denied = await worker.fetch(new Request(host + '/v1/code', {
    method: 'POST', headers: { origin: previous, 'content-type': 'application/json' },
    body: JSON.stringify({ email: 'tester@example.invalid' }),
  }), env);
  assert.equal(denied.status, 403);
  assert.equal(env.DB.prepare('SELECT COUNT(*) AS n FROM login_codes').first()?.n, 0);
});

test('sandbox email never returns a code to the browser or follows a redirect', async t => {
  const https = 'https://plugins.example.invalid';
  const env = {
    DB: database(), ...ephemeralKeys(), MAIL_FROM: 'Patina <onboarding@resend.dev>',
    RESEND_API_KEY: 'test-only', PUBLIC_ORIGIN: https, PAYMENT_MODE: 'sandbox', ...edgeBindings(),
  };
  t.after(() => env.DB.close());
  const email = 'tester@example.invalid';
  let code: string | undefined;
  let redirect = false;
  let deleting = false;
  t.mock.method(globalThis, 'fetch', async (url: string, options: RequestInit) => {
    assert.equal(url, 'https://api.resend.com/emails');
    assert.equal(options.method, 'POST');
    assert.equal(options.redirect, 'manual');
    const headers = new Headers(options.headers);
    assert.equal(headers.get('Authorization'), 'Bearer ' + env.RESEND_API_KEY);
    assert.equal(headers.get('Content-Type'), 'application/json');
    assert.ok(typeof options.body === 'string');
    const message: { from: string; to: string[]; subject: string; text: string } = JSON.parse(options.body);
    assert.equal(message.from, env.MAIL_FROM);
    assert.deepEqual(message.to, [redirect ? 'other@example.invalid' : email]);
    assert.equal(message.subject, deleting ? 'Patina 账户注销验证码' : redirect ? 'Patina 账户登录验证码' : 'Patina 账户注册验证码');
    if (deleting) assert.match(message.text, /Patina 账户.*沙箱订单.*权益/);
    assert.match(message.text, /验证码为 \d{6}，5 分钟内有效/);
    code = message.text.match(/[0-9]{6}/)?.[0];
    return redirect ? Response.redirect('https://invalid.example') : Response.json({ id: crypto.randomUUID() });
  });
  const post = (path: string, input: unknown) => worker.fetch(new Request(https + '/v1/' + path, {
    method: 'POST', headers: { origin: https, 'content-type': 'application/json' },
    body: JSON.stringify(input),
  }), env);
  const sent = await post('code', { email: ' Tester@Example.Invalid ', purpose: 'register' });
  assert.deepEqual(await sent.json(), { ok: true, expiresIn: 300 });
  const response = await post('register', { email, code, agreed: true });
  const session = response.headers.get('set-cookie');
  assert.ok(session);
  assert.match(session, /^__Host-patina=/);
  assert.match(session, /HttpOnly; SameSite=Lax; Secure/);
  deleting = true;
  const cookie = session.split(';')[0];
  const profile = await worker.fetch(new Request(https + '/v1/me', { headers: { cookie } }), env);
  const deletion = await worker.fetch(new Request(https + '/v1/account/delete-code', {
    method: 'POST', body: '{}', headers: { origin: https, cookie, 'content-type': 'application/json',
      'x-patina-session': await responseString(profile, 'session') },
  }), env);
  assert.deepEqual(await deletion.json(), { ok: true, expiresIn: 300 });
  deleting = false;
  redirect = true;
  const failed = await post('code', { email: 'other@example.invalid' });
  assert.equal(failed.status, 503);
  assert.equal((await post('login', { email: 'other@example.invalid', code })).status, 400);
});

test('Resend test-domain rejection hides provider details and invalidates the code', async t => {
  const env = {
    DB: database(), ...ephemeralKeys(), MAIL_FROM: 'Patina <onboarding@resend.dev>',
    RESEND_API_KEY: 'test-only', PUBLIC_ORIGIN: 'https://plugins.example.invalid', PAYMENT_MODE: 'sandbox', ...edgeBindings(),
  };
  t.after(() => env.DB.close());
  const send = t.mock.method(globalThis, 'fetch', async () => Response.json({
    name: 'validation_error', message: 'You can only send testing emails to owner@example.invalid.',
  }, { status: 403 }));
  const result = await worker.fetch(new Request(env.PUBLIC_ORIGIN + '/v1/code', {
    method: 'POST', headers: { origin: env.PUBLIC_ORIGIN, 'content-type': 'application/json' },
    body: JSON.stringify({ email: 'another@example.invalid' }),
  }), env);
  assert.equal(send.mock.callCount(), 1);
  assert.equal(result.status, 503);
  assert.deepEqual(await result.json(), { error: '验证码暂时无法发送，请稍后再试' });
  assert.equal(env.DB.prepare('SELECT COUNT(*) AS n FROM login_codes').first()?.n, 0);
  assert.equal(env.DB.prepare('SELECT COUNT(*) AS n FROM users').first()?.n, 0);
});

test('codes are short-lived, throttled and single-use, without a user record until verification', async t => {
  const { env, call } = harness(t);
  const email = 'a@example.test';
  await call('code', { email: 'wrong' }, {}, 400);
  const { demoCode } = await call('code', { email, purpose: 'register' });
  const stored = env.DB.prepare('SELECT * FROM login_codes').first();
  assert.ok(stored);
  assert.notEqual(stored.proof, demoCode);
  assert.equal(env.DB.prepare('SELECT COUNT(*) AS n FROM users').first()?.n, 0);
  await call('code', { email: email.toUpperCase() }, {}, 429);
  await call('register', { email, code: demoCode, agreed: true });
  await call('register', { email, code: demoCode, agreed: true }, {}, 400);
  const another = 'expired@example.test';
  const next = await call('code', { email: another });
  env.DB.prepare('UPDATE login_codes SET expires_at=1').run();
  await call('login', { email: another, code: next.demoCode }, {}, 400);
  await cleanup(env, Date.now() + 31 * day, 'demo');
  for (const table of ['limits', 'login_codes', 'sessions']) {
    assert.equal(env.DB.prepare('SELECT count(*) n FROM ' + table).first()?.n, 0);
  }
});

test('five wrong attempts lock an OTP, failed delivery leaves no usable code', async t => {
  const { call } = harness(t);
  const email = 'wrong@example.test';
  const { demoCode } = await call('code', { email });
  const wrong = demoCode === '000000' ? '000001' : '000000';
  for (let i = 0; i < 5; i++) await call('login', { email, code: wrong }, {}, 400);
  await call('login', { email, code: demoCode }, {}, 400);
  const mailFailure = harness(t, () => { throw new Error('mail unavailable'); });
  await mailFailure.call('code', { email }, {}, 503);
  assert.equal(mailFailure.env.DB.prepare('SELECT count(*) AS n FROM login_codes').first()?.n, 0);
});

test('browser approval requires same-origin login, native proof and a single-use unexpired grant', async t => {
  const { env, call, login } = harness(t);
  const cookie = await login();
  const verifier = random();
  const challenge = await digest(verifier);
  const exchange = <Status extends number>(proof: string, status: Status) =>
    call('device/exchange', { verifier: proof }, {}, status, null);
  await call('device/approve', { challenge }, {}, 401);
  await call('device/approve', { challenge }, cookie, 403, 'https://untrusted.invalid');
  await exchange(verifier, 202);
  await call('device/approve', { challenge }, cookie);
  await call('device/approve', { challenge }, cookie, 409);
  await exchange(challenge, 202);
  const device = await exchange(verifier, 200);
  assert.equal(device.email, 'person@example.test');
  assert.deepEqual(device.ownedPlugins, []);
  assert.equal(device.token.length, 43);
  assert.equal(device.cookieHeader, null);
  await exchange(verifier, 410);
  const headers = { authorization: 'Bearer ' + device.token };
  assert.equal((await call('me', undefined, headers)).session, undefined);
  await call('me', undefined, { ...cookie, ...headers }, 403);
  await call('code', { email: 'tester@example.test' }, headers, 403, null);
  await call('device/exchange', { verifier }, headers, 403, null);
  await call('device/exchange', { verifier }, cookie, 403, null);
  await call('orders', undefined, headers, 403);
  await call('orders', { requestId: random(), sku: plan.sku }, headers, 403, null);
  await call('logout', {}, headers, 200, null);
  await call('me', undefined, headers, 401);
  await call('me', undefined, cookie);
  const other = random();
  await call('device/approve', { challenge: await digest(other) }, cookie);
  env.DB.prepare('UPDATE approvals SET expires_at=0').run();
  await exchange(other, 410);
});

test('browser operations require the session displayed on the current page', async t => {
  const { call, login } = harness(t);
  const a = await login();
  const b = await login('other@example.invalid');
  for (const headers of [{ cookie: b.cookie }, { ...a, cookie: b.cookie }]) {
    await call('device/approve', { challenge: random() }, headers, 412);
    await call('orders', { sku: plan.sku, requestId: random() }, headers, 412);
    await call('orders', undefined, headers, 412);
    await call('logout', {}, headers, 412);
    await call('logout-all', {}, headers, 412);
  }
  assert.deepEqual((await call('orders', undefined, b)).orders, []);
});

test('logout-all between authentication and approval prevents a later desktop session', async t => {
  const { env, call, login } = harness(t);
  const browser = await login();
  const verifier = random();
  const { DB } = env;
  const prepare = DB.prepare.bind(DB);
  let revoked = false;
  t.mock.method(DB, 'prepare', (sql: string) => {
    const statement = prepare(sql);
    if (sql.includes('INSERT INTO approvals')) {
      const insert = statement.first;
      return { ...statement, first: async () => {
        await call('logout-all', {}, browser);
        revoked = true;
        return insert();
      } };
    }
    return statement;
  });
  await call('device/approve', { challenge: await digest(verifier) }, browser, 409);
  assert.ok(revoked);
  await call('device/exchange', { verifier }, {}, 202, null);
  for (const table of ['sessions', 'approvals']) {
    assert.equal(DB.prepare('SELECT COUNT(*) AS n FROM ' + table).first()?.n, 0);
  }
});

test('failed entitlement lookup rolls back exchange, then a lost response cannot mint another token', async t => {
  const { env, call, login } = harness(t);
  const browser = await login();
  const verifier = random();
  await call('device/approve', { challenge: await digest(verifier) }, browser);
  const { DB } = env;
  const count = () => DB.prepare("SELECT COUNT(*) AS n FROM sessions WHERE kind='desktop'").first()?.n;
  const prepare = DB.prepare.bind(DB);
  let failed = false;
  t.mock.method(DB, 'prepare', (sql: string) => {
    const statement = prepare(sql);
    if (!failed && sql.includes('AS ownedPlugins')) {
      statement.all = () => { failed = true; throw new Error('Temporary read failure'); };
    }
    return statement;
  });
  await call('device/exchange', { verifier }, {}, 503, null);
  assert.ok(failed);
  assert.equal(count(), 0);
  assert.equal(DB.prepare('SELECT consumed FROM approvals').first()?.consumed, 0);
  const device = await call('device/exchange', { verifier }, {}, 200, null);
  assert.equal(device.email, 'person@example.test');
  const duplicate = await call('device/exchange', { verifier }, {}, 410, null);
  assert.equal(duplicate.token, undefined);
  assert.equal(count(), 1);
});

test('order ownership, idempotency, permanent purchase and revocation are enforced at the service', async t => {
  const { env, call, login } = harness(t);
  const browser = await login();
  const second = await login('other@example.test');
  const verifier = random();
  await call('device/approve', { challenge: await digest(verifier) }, browser);
  const { token } = await call('device/exchange', { verifier }, {}, 200, null);
  const device = { authorization: 'Bearer ' + token };
  const buy = { requestId: random(), sku: plan.sku };
  await call('orders', { ...buy, amount_fen: 0 }, browser, 400);
  await call('service/access?pluginId=example.counter', undefined, device, 403);
  const { id } = await call('orders', buy, browser);
  const retry = { ...buy, requestId: random() };
  assert.equal((await call('orders', retry, browser)).id, id);
  await call(`orders/${id}/simulate`, {}, second, 404);
  await call(`orders/${id}/query`, {}, second, 404);
  await call(`orders/${id}/resume`, {}, second, 404);
  assert.equal((await call(`orders/${id}/resume`, {}, browser)).id, id);
  await call(`orders/${id}/simulate`, {}, browser);
  const first = await call('service/access?pluginId=example.counter', undefined, device);
  assert.equal(first.pluginId, plan.pluginId);
  await call(`orders/${id}/simulate`, {}, browser);
  assert.equal((await call('orders', buy, browser)).status, 'paid');
  assert.equal((await call('orders', retry, browser)).status, 'paid');
  assert.equal((await call(`orders/${id}/resume`, {}, browser)).status, 'paid');
  assert.equal((await call('orders', undefined, browser)).orders.length, 1);
  assert.deepEqual((await call('me', undefined, browser)).ownedPlugins, [plan.pluginId]);
  assert.deepEqual((await call('me', undefined, second)).ownedPlugins, []);
  const repeated = await call('orders', { ...buy, requestId: random() }, browser);
  assert.equal(repeated.id, id);
  assert.equal(repeated.payment, null);
  assert.equal(repeated.status, 'paid');
  env.DB.prepare("UPDATE orders SET paid_at=1 WHERE status='paid'").run();
  assert.deepEqual(await call('service/access?pluginId=example.counter', undefined, device), first);
  await call('service/access?pluginId=example.other', undefined, device, 403);
  await call('service/access', undefined, device, 400);
  await call('logout-all', {}, browser);
  await call('me', undefined, device, 401);
  await call('me', undefined, browser, 401);
});

test('a refund permits a new purchase without reopening the original order', async t => {
  const { env, call, login } = harness(t);
  const browser = await login();
  const owned = async () => (await call('me', undefined, browser)).ownedPlugins;
  const buy = { sku: plan.sku, requestId: random() };
  const { id } = await call('orders', buy, browser);
  const proof = { orderId: id, amountFen: plan.amount_fen, tradeNo: id, status: 'paid' as const, paidAt: day };
  await settle(env, proof);
  assert.deepEqual(await owned(), [plan.pluginId]);
  await settle(env, { ...proof, status: 'closed' });
  assert.deepEqual(await owned(), []);
  const second = await call('orders', { ...buy, requestId: random() }, browser);
  assert.notEqual(id, second.id);
  assert.equal((await call('orders', buy, browser)).status, 'closed');
  await settle(env, { ...proof, orderId: second.id, tradeNo: second.id, paidAt: 45 * day });
  await settle(env, { ...proof, status: 'closed' });
  assert.deepEqual(await owned(), [plan.pluginId]);
});

// Only the test installs a second product handler against the same account database.
async function sharedAccount(t: TestContext) {
  const { env, call, login } = harness(t);
  const page = await login();
  const second = { ...plan, product: 'example', sku: 'example:service', subject: 'Example' };
  const provider: typeof demoProvider = {
    ...demoProvider,
    queryPayment: (_env, order) => ({ orderId: order.id, tradeNo: order.id,
      amountFen: order.amount_fen, status: 'paid', paidAt: Date.now() }),
  };
  const noMail = () => assert.fail('unexpected email');
  assert.throws(() => handler(provider, noMail, { ...second, sku: plan.sku }));
  const serve = handler(provider, noMail, second);
  const other = accountClient(request => serve(request, env));
  const { session, email } = await other('me', undefined, { cookie: page.cookie });
  assert.equal(email, 'person@example.test');
  assert.ok(session);
  assert.notEqual(session, page['x-patina-session']);
  assert.equal(env.DB.prepare('SELECT count(*) AS n FROM users').first()?.n, 1);
  return { env, call, page, other, second, otherPage: { cookie: page.cookie, 'x-patina-session': session } };
}

test('one browser identity shares sign-out but approvals and desktop sessions are product-specific', async t => {
  const { env, call, page, other, otherPage } = await sharedAccount(t);
  const verifier = random();
  const challenge = await digest(verifier);
  await call('device/approve', { challenge, product: 'example' }, page, 400);
  await other('device/approve', { challenge }, page, 412);
  await call('device/approve', { challenge }, page);
  assert.equal(env.DB.prepare('SELECT challenge FROM approvals').first()?.challenge, challenge);
  await other('device/exchange', { verifier }, {}, 202, null);
  await call('device/exchange', { verifier, product: 'example' }, {}, 400, null);
  const a = await call('device/exchange', { verifier }, {}, 200, null);
  await other('device/approve', { challenge }, otherPage);
  const b = await other('device/exchange', { verifier }, {}, 200, null);
  const first = { authorization: 'Bearer ' + a.token };
  const second = { authorization: 'Bearer ' + b.token };
  await call('me', undefined, first);
  await other('me', undefined, second);
  await other('me', undefined, first, 401);
  await call('me', undefined, second, 401);
  await call('logout-all', {}, page);
  await other('me', undefined, second, 401);
  await other('me', undefined, otherPage, 401);
  assert.equal(env.DB.prepare('SELECT count(*) AS n FROM approvals').first()?.n, 0);
});

test('same user and checkout key keep separate orders, plugin ownership and settlement by product', async t => {
  const { env, call, page, other, second, otherPage } = await sharedAccount(t);
  const requestId = random();
  const buy = { sku: plan.sku, requestId };
  const another = { sku: second.sku, requestId };
  await call('orders', another, page, 400);
  await call('orders', { ...buy, product: second.product }, page, 400);
  await other('orders', buy, otherPage, 400);
  const a = await call('orders', buy, page);
  const b = await other('orders', another, otherPage);
  assert.notEqual(a.id, b.id);
  assert.equal(env.DB.prepare('SELECT id FROM orders WHERE request_id=?').bind(requestId).first()?.id, a.id);
  for (const action of ['resume', 'query', 'simulate']) {
    await call('orders/' + b.id + '/' + action, {}, page, 404);
  }
  await other('orders/' + a.id + '/query', {}, otherPage, 404);
  assert.deepEqual((await call('orders', undefined, page)).orders.map(r => r.id), [a.id]);
  assert.deepEqual((await other('orders', undefined, otherPage)).orders.map(r => r.id), [b.id]);
  await other('orders/' + b.id + '/query', {}, otherPage);
  const entitlement = await other('service/access?pluginId=example.counter', undefined, otherPage);
  assert.equal(entitlement.sku, second.sku);
  assert.deepEqual((await call('me?product=example', undefined, page)).ownedPlugins, []);
  await call('service/access?pluginId=example.counter', undefined, page, 403);
  await call('orders/' + a.id + '/simulate', {}, page);
  assert.equal((await call('service/access?pluginId=example.counter', undefined, page)).sku, plan.sku);
  assert.deepEqual(await other('service/access?pluginId=example.counter', undefined, otherPage), entitlement);
  assert.equal((await call('orders', buy, page)).id, a.id);
  assert.equal((await other('orders', another, otherPage)).id, b.id);
  const { demoCode } = await call('account/delete-code', {}, page);
  await call('account/delete', { code: demoCode }, page);
  await other('me', undefined, otherPage, 401);
  for (const table of ['orders', 'checkout_requests', 'users']) {
    assert.equal(env.DB.prepare('SELECT count(*) AS n FROM ' + table).first()?.n, 0);
  }
});
