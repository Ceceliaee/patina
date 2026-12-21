import assert from 'node:assert/strict';
import { generateKeyPairSync, sign, verify } from 'node:crypto';
import test, { type TestContext } from 'node:test';
import { database, ephemeralKeys } from '../dev/local.ts';
import { emailIndex, encryptEmail } from '../src/privacy.ts';
import { day, digest, plan, random } from '../src/common.ts';
import worker from '../src/index.ts';
import { type AccountResult, edgeBindings, type LocalEnv } from './account-harness.ts';

// Each run creates independent, in-memory app and gateway keys.
const app = generateKeyPairSync('rsa', { modulusLength: 2048 });
const gateway = generateKeyPairSync('rsa', { modulusLength: 2048 });
const origin = 'https://plugins.example.invalid';
const tradeNo = '20261217000000001234';
const timestamp = () => new Date(Date.now() + 8 * 3_600_000).toISOString().slice(0, 19).replace('T', ' ');
const canonical = (fields: Record<string, string>) => Buffer.from(Object.keys(fields).sort().map(k => k + '=' + fields[k]).join('&'));

function gatewayParams(init?: RequestInit) {
  assert.ok(typeof init?.body === 'string');
  return new URLSearchParams(init.body);
}

function sandbox(t: TestContext) {
  const network = t.mock.method(globalThis, 'fetch');
  network.mock.mockImplementation(async () => assert.fail('Unexpected external request'));
  const env: LocalEnv & { ALIPAY_APP_ID: string; ALIPAY_SELLER_ID: string } = {
    DB: database(), PAYMENT_MODE: 'sandbox', PUBLIC_ORIGIN: origin, ...ephemeralKeys(), ...edgeBindings(),
    ALIPAY_APP_ID: '1000000000000001', ALIPAY_SELLER_ID: '2000000000000002',
    ALIPAY_PRIVATE_KEY: app.privateKey.export({ type: 'pkcs8', format: 'pem' }).toString(),
    ALIPAY_PUBLIC_KEY: gateway.publicKey.export({ type: 'spki', format: 'pem' }).toString(),
  };
  t.after(() => {
    env.DB.close();
    assert.equal(network.mock.callCount(), 0);
  });
  async function browser() {
    const userId = random();
    const token = random();
    const response = await worker.fetch(new Request(origin + '/v1/info'), env);
    assert.equal(response.status, 200);
    const email = userId.toLowerCase() + '@example.invalid';
    const index = await emailIndex(env, email);
    env.DB.prepare('INSERT INTO users(id,email_index,email_ciphertext,created_at) VALUES(?,?,?,?)')
      .bind(userId, index, await encryptEmail(env, email, userId, index), Date.now()).run();
    env.DB.prepare("INSERT INTO sessions(digest,user_id,kind,expires_at) VALUES(?,?,'browser',?)")
      .bind(await digest(token), userId, Date.now() + 7 * day).run();
    const headers: Record<string, string> = { cookie: '__Host-patina=' + token, origin, 'content-type': 'application/json' };
    async function request<Path extends string, Input = undefined, Status extends number = 200>(
      path: Path, input?: Input, expected?: Status,
    ): Promise<AccountResult<Path, Input, Status>> {
      const response = await worker.fetch(new Request(origin + '/v1/' + path, {
        method: input ? 'POST' : 'GET', headers, body: JSON.stringify(input),
      }), env);
      assert.equal(response.status, expected ?? 200, path);
      return response.json();
    }
    const { session } = await request('me');
    assert.ok(session);
    headers['x-patina-session'] = session;
    return {
      request,
      checkout: (requestId = random()) => request('orders', { sku: plan.sku, requestId }),
      owns: async () => (await request('me')).ownedPlugins.includes(plan.pluginId),
      orders: async () => (await request('orders')).orders,
    };
  }

  function receipt(orderId: string, extra: Record<string, string> = {}) {
    const fields = {
      notify_id: random(), notify_time: '2026-12-17 12:00:00', notify_type: 'trade_status_sync',
      app_id: env.ALIPAY_APP_ID, auth_app_id: env.ALIPAY_APP_ID, seller_id: env.ALIPAY_SELLER_ID,
      gmt_payment: timestamp(),
      trade_no: tradeNo, out_trade_no: orderId, total_amount: '0.01', trade_status: 'TRADE_SUCCESS', ...extra,
    };
    const signature = sign('RSA-SHA256', canonical(fields), gateway.privateKey).toString('base64');
    return new URLSearchParams({ ...fields, sign_type: 'RSA2', sign: signature });
  }
  async function notify(params: URLSearchParams, accepted = true, host = origin) {
    const response = await worker.fetch(new Request(host + '/v1/alipay/notify', {
      method: 'POST', body: params,
    }), env);
    assert.equal(response.status, accepted ? 200 : 400);
    assert.equal(await response.text(), accepted ? 'success' : 'failure');
  }
  async function query(buyer: Awaited<ReturnType<typeof browser>>, id: string, trade: string,
    status = 'TRADE_SUCCESS', paidAt = timestamp()) {
    const raw = JSON.stringify({
      code: '10000', msg: 'Success', out_trade_no: id, trade_no: trade,
      trade_status: status, total_amount: '0.01', send_pay_date: paidAt,
    });
    const proof = sign('RSA-SHA256', Buffer.from(raw), gateway.privateKey).toString('base64');
    network.mock.mockImplementationOnce(async () =>
      new Response('{"alipay_trade_query_response":' + raw + ',"sign":"' + proof + '"}'));
    const result = await buyer.request(`orders/${id}/query`, {});
    assert.equal(network.mock.callCount(), 1);
    const [url, init] = network.mock.calls[0].arguments;
    assert.equal(url, 'https://openapi-sandbox.dl.alipaydev.com/gateway.do');
    assert.equal(init?.method, 'POST');
    const { sign: signature, ...fields } = Object.fromEntries(gatewayParams(init));
    assert.equal(fields.app_id, env.ALIPAY_APP_ID);
    assert.equal(fields.method, 'alipay.trade.query');
    assert.equal(fields.sign_type, 'RSA2');
    assert.deepEqual(JSON.parse(fields.biz_content), { out_trade_no: id });
    assert.ok(verify('RSA-SHA256', canonical(fields), app.publicKey, Buffer.from(signature, 'base64')));
    network.mock.resetCalls();
    return result.status;
  }
  return { env, browser, receipt, notify, query, network };
}

test('a sandbox refund checks the gateway, posts once and never grants service on a replay', async t => {
  const { browser, receipt, notify, network } = sandbox(t);
  const buyer = await browser();
  const { id } = await buyer.checkout();
  await notify(receipt(id));
  const route = 'orders/' + id + '/refund';
  const paid = { code: '10000', out_trade_no: id, trade_no: tradeNo, total_amount: '0.01' };
  let sequence = 0;
  function reply(method: string, fields: Record<string, string>) {
    const data = { ...paid, ...fields };
    const signature = sign('RSA-SHA256', Buffer.from(JSON.stringify(data)), gateway.privateKey).toString('base64');
    network.mock.mockImplementationOnce(async () =>
      Response.json({ ['alipay_trade_' + method + '_response']: data, sign: signature }), sequence++);
  }
  reply('query', { trade_status: 'TRADE_FINISHED', send_pay_date: timestamp() });
  await buyer.request(route, {}, 409);
  assert.ok(await buyer.owns());
  reply('query', { trade_status: 'TRADE_SUCCESS', send_pay_date: timestamp() });
  reply('refund', { fund_change: 'Y', refund_fee: '0.01' });
  assert.deepEqual(await buyer.request(route, {}), { status: 'closed' });
  assert.equal(await buyer.owns(), false);
  await buyer.request(route, {});
  await notify(receipt(id));
  assert.equal(await buyer.owns(), false);
  assert.deepEqual(network.mock.calls.map(call => gatewayParams(call.arguments[1]).get('method')),
    ['alipay.trade.query', 'alipay.trade.query', 'alipay.trade.refund']);
  network.mock.resetCalls();
});

test('an unconfirmed refund is checked by its request number even after the application window closes', async t => {
  const { env, browser, receipt, notify, network } = sandbox(t);
  let now = Date.now();
  t.mock.method(Date, 'now', () => now);
  const buyer = await browser();
  const { id } = await buyer.checkout();
  const paid = timestamp();
  await notify(receipt(id));
  now += 7 * day - 30_000;
  const methods: string[] = [];
  network.mock.mockImplementation(async (_url, init) => {
    const form = gatewayParams(init);
    const method = form.get('method');
    assert.ok(method);
    methods.push(method);
    const fields: Record<string, string> = { code: '10000', out_trade_no: id, trade_no: tradeNo, total_amount: '0.01' };
    if (method === 'alipay.trade.query') Object.assign(fields, { trade_status: 'TRADE_SUCCESS', send_pay_date: paid });
    else if (method === 'alipay.trade.refund') fields.fund_change = 'N';
    else Object.assign(fields, { out_request_no: 'refund_' + id, refund_amount: '0.01', refund_status: 'REFUND_SUCCESS' });
    const signature = sign('RSA-SHA256', Buffer.from(JSON.stringify(fields)), gateway.privateKey).toString('base64');
    return Response.json({ [method.replaceAll('.', '_') + '_response']: fields, sign: signature });
  });
  await buyer.request('orders/' + id + '/refund', {}, 503);
  assert.equal((await buyer.request(`orders/${id}/query`, {})).status, 'refund-pending');
  assert.ok(await buyer.owns());
  now += 600_000;
  await worker.scheduled({ cron: '*/10 * * * *' }, env);
  assert.deepEqual(methods, ['alipay.trade.query', 'alipay.trade.refund', 'alipay.trade.fastpay.refund.query']);
  assert.equal(env.DB.prepare('SELECT status FROM orders').first()?.status, 'closed');
  network.mock.resetCalls();
});

test('deployed entrypoint permits only sandbox checkout, with a signed server-priced order', async t => {
  const { env, browser } = sandbox(t);
  const buyer = await browser();
  for (const mode of ['demo', 'live']) {
    env.PAYMENT_MODE = mode;
    await buyer.request('orders', { sku: plan.sku, requestId: random() }, 503);
  }
  env.PAYMENT_MODE = 'sandbox';
  const requestId = random();
  await buyer.request('orders', { sku: plan.sku, requestId, amount_fen: 0 }, 400);
  const { id, status, payment } = await buyer.checkout(requestId);
  assert.equal(status, 'pending');
  assert.ok(payment);
  assert.equal(payment.action, 'https://openapi-sandbox.dl.alipaydev.com/gateway.do');
  const { sign: signature, ...fields } = payment.fields;
  assert.ok(verify('RSA-SHA256', canonical(fields), app.publicKey, Buffer.from(signature, 'base64')));
  assert.deepEqual(JSON.parse(fields.biz_content), {
    out_trade_no: id, product_code: 'FAST_INSTANT_TRADE_PAY', total_amount: '0.01', subject: plan.subject,
  });
  assert.equal(fields.notify_url, origin + '/v1/alipay/notify');
  assert.equal(fields.return_url, origin + '/account/services');
  assert.equal((await buyer.checkout(requestId)).id, id);
  assert.equal((await buyer.checkout()).id, id);
  await buyer.request('orders/' + id + '/simulate', {}, 404);
  assert.deepEqual((await buyer.request('me?trade_status=TRADE_SUCCESS')).ownedPlugins, []);
  await buyer.request('service/access?pluginId=example.counter', undefined, 403);
});

test('the retiring notification URL verifies signed receipts and shares settlement with the new host', async t => {
  const { env, browser, receipt, notify } = sandbox(t);
  const buyer = await browser();
  const { id } = await buyer.checkout();
  env.LEGACY_ORIGIN = 'https://previous.example.invalid';
  const invalid = receipt(id);
  invalid.set('total_amount', '0.02');
  await notify(invalid, false, env.LEGACY_ORIGIN);
  assert.equal(await buyer.owns(), false);
  const valid = receipt(id);
  await notify(valid, true, env.LEGACY_ORIGIN);
  assert.ok(await buyer.owns());
  await notify(valid);
  assert.equal(await buyer.owns(), true);
});

test('a valid callback for a different product cannot settle even an equal-priced order', async t => {
  const { env, browser, receipt, notify } = sandbox(t);
  const buyer = await browser();
  const { id } = await buyer.checkout();
  env.DB.prepare("UPDATE orders SET sku='example:service' WHERE id=?").bind(id).run();
  await notify(receipt(id), false);
  assert.equal(env.DB.prepare('SELECT status FROM orders WHERE id=?').bind(id).first()?.status, 'pending');
  assert.deepEqual(await buyer.orders(), []);
  assert.equal(await buyer.owns(), false);
});

test('wrong amount, unknown or overwritten order and invalid signature leave both users unpaid', async t => {
  const { browser, receipt, notify } = sandbox(t);
  const a = await browser(), b = await browser();
  const first = await a.checkout(), second = await b.checkout();
  const overwritten = receipt(first.id);
  overwritten.set('out_trade_no', second.id);
  const invalid = receipt(first.id);
  invalid.set('sign', Buffer.alloc(256).toString('base64'));
  for (const form of [overwritten, invalid, receipt('0'.repeat(32)), receipt(first.id, { total_amount: '0.02' })]) {
    await notify(form, false);
  }
  for (const buyer of [a, b]) {
    assert.equal(await buyer.owns(), false);
    assert.equal((await buyer.orders())[0].status, 'pending');
  }
});

test('replayed and out-of-order notifications cannot extend, downgrade or reopen a refunded order', async t => {
  const { browser, receipt, notify } = sandbox(t);
  let now = Math.floor(Date.now() / 1000) * 1000;
  t.mock.method(Date, 'now', () => now);
  const buyer = await browser();
  const { id } = await buyer.checkout();
  const paid = receipt(id);
  await notify(paid);
  const [order] = await buyer.orders();
  assert.equal(order.status, 'paid');
  assert.equal(order.paid_at, now);
  assert.deepEqual(await buyer.request('service/access?pluginId=example.counter'), { sku: plan.sku, pluginId: plan.pluginId });
  now += 30_000;
  const other = await browser();
  await notify(receipt((await other.checkout()).id), false);
  assert.equal(await other.owns(), false);
  await notify(paid);
  await notify(receipt(id, { trade_status: 'WAIT_BUYER_PAY' }));
  await notify(receipt(id, { trade_status: 'TRADE_FINISHED' }));
  assert.equal(await buyer.owns(), true);
  await notify(receipt(id, { trade_status: 'TRADE_CLOSED', refund_fee: '0.01' }));
  await notify(paid);
  assert.equal((await buyer.orders())[0].status, 'closed');
  assert.equal(await buyer.owns(), false);
  await buyer.request('service/access?pluginId=example.counter', undefined, 403);
});

test('a trade number binds to just one order and user, even after a close arrives before payment', async t => {
  const { browser, receipt, notify } = sandbox(t);
  const a = await browser(), b = await browser();
  const { id } = await a.checkout();
  const other = await b.checkout();
  await notify(receipt(id, { trade_status: 'TRADE_CLOSED' }));
  await notify(receipt(id));
  await notify(receipt(other.id), false);
  assert.equal((await a.orders())[0].status, 'closed');
  assert.equal((await b.orders())[0].status, 'pending');
  assert.equal(await a.owns(), false);
  assert.equal(await b.owns(), false);
  await notify(receipt(other.id, { trade_no: '20261217000000005678' }));
  await notify(receipt(other.id, { trade_no: '20261217000000009999', trade_status: 'TRADE_CLOSED' }), false);
  assert.ok(await b.owns());
});

test('signed queries and notifications in either order grant a plugin once and revoke full refunds', async t => {
  const { browser, receipt, notify, query } = sandbox(t);
  let now = Math.floor(Date.now() / 1000) * 1000;
  t.mock.method(Date, 'now', () => now);
  const buyer = await browser();
  const { id } = await buyer.checkout();
  assert.equal(await query(buyer, id, tradeNo, 'WAIT_BUYER_PAY'), 'pending');
  await buyer.request('service/access?pluginId=example.counter', undefined, 403);

  assert.equal(await query(buyer, id, tradeNo), 'paid');
  assert.equal(await buyer.owns(), true);
  now += 30_000;
  await notify(receipt(id));
  assert.equal(await buyer.owns(), true);

  const duplicate = await buyer.checkout();
  assert.equal(duplicate.id, id);
  assert.equal(duplicate.status, 'paid');
  assert.equal(await query(buyer, id, tradeNo, 'TRADE_CLOSED'), 'closed');
  assert.equal(await buyer.owns(), false);
  const next = await buyer.checkout();
  const secondTrade = '20261217000000005678';
  const secondPaidAt = now;
  const paid = receipt(next.id, { trade_no: secondTrade });
  await notify(paid);
  now += 30_000;
  assert.equal(await query(buyer, next.id, secondTrade), 'paid');
  assert.equal((await buyer.orders())[0].paid_at, secondPaidAt);
  assert.deepEqual(await buyer.request('service/access?pluginId=example.counter'), { sku: plan.sku, pluginId: plan.pluginId });
  await notify(receipt(next.id, { trade_no: secondTrade, refund_fee: '0.01' }));
  await notify(paid);
  assert.deepEqual((await buyer.orders()).map(order => order.status), ['closed', 'closed']);
  assert.equal(await buyer.owns(), false);
  await buyer.request('service/access?pluginId=example.counter', undefined, 403);
});

test('a signed payment notification corrects a later payout time only once', async t => {
  const { browser, receipt, notify, query } = sandbox(t);
  const paidAt = Date.UTC(2026, 11, 15, 4);
  let now = paidAt - 60_000;
  t.mock.method(Date, 'now', () => now);
  const buyer = await browser();
  const { id } = await buyer.checkout();
  now += day;
  const payout = () => query(buyer, id, tradeNo, 'TRADE_SUCCESS', '2026-12-15 12:05:00');
  await payout();
  assert.equal((await buyer.orders())[0].paid_at, paidAt + 300_000);
  await notify(receipt(id, { trade_status: 'WAIT_BUYER_PAY' }));
  await notify(receipt(id, { gmt_payment: '2026-12-15 12:00:00' }));
  assert.equal(await buyer.owns(), true);
  await payout();
  await notify(receipt(id, { gmt_payment: '2026-12-15 11:59:59' }));
  assert.equal(await buyer.owns(), true);
  const orders = await buyer.orders();
  assert.equal(orders.length, 1);
  assert.equal(orders[0].paid_at, paidAt);
});

test('delayed notifications and queries use the signed Beijing payment time, including on resume', async t => {
  const { browser, receipt, notify, query } = sandbox(t);
  const paidAt = Date.UTC(2026, 11, 15, 4);
  let now = paidAt;
  t.mock.method(Date, 'now', () => now);
  const first = await browser(), second = await browser();
  const a = await first.checkout(), b = await second.checkout();
  const resume = () => first.request(`orders/${a.id}/resume`, {});
  assert.ok((await resume()).payment);
  now += 2 * day;
  const time = '2026-12-15 12:00:00';
  await notify(receipt(a.id, { gmt_payment: '' }), false);
  assert.equal(await first.owns(), false);
  await notify(receipt(a.id, { gmt_payment: time }));
  await query(second, b.id, '20261217000000005678', 'TRADE_SUCCESS', time);
  for (const buyer of [first, second]) {
    assert.equal((await buyer.orders())[0].paid_at, paidAt);
    assert.equal(await buyer.owns(), true);
  }
  assert.deepEqual(await resume(), { id: a.id, status: 'paid', payment: null });
  assert.equal((await first.orders()).length, 1);
});
