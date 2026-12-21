import assert from 'node:assert/strict';
import { generateKeyPairSync, sign, verify } from 'node:crypto';
import test from 'node:test';
import { buildPayment, queryPayment, verifyNotification } from '../src/alipay.ts';

// Separate ephemeral keys for the simulated app and gateway. Never load configured keys.
const merchant = generateKeyPairSync('rsa', { modulusLength: 2048 });
const gateway = generateKeyPairSync('rsa', { modulusLength: 2048 });
const endpoint = 'https://openapi-sandbox.dl.alipaydev.com/gateway.do';
const env = {
  PAYMENT_MODE: 'sandbox', PUBLIC_ORIGIN: 'https://plugins.example.invalid',
  ALIPAY_APP_ID: '1000000000000001', ALIPAY_SELLER_ID: '2000000000000002',
  ALIPAY_PRIVATE_KEY: merchant.privateKey.export({ format: 'pem', type: 'pkcs8' }).toString(),
  ALIPAY_PUBLIC_KEY: gateway.publicKey.export({ format: 'pem', type: 'spki' }).toString(),
};
const order = { id: 'order_0123', subject: 'Patina 插件测试', amount_fen: 109 };
const trade = {
  out_trade_no: order.id, trade_no: '20260000000000001234',
  trade_status: 'TRADE_SUCCESS', total_amount: '1.09',
};
const paymentTime = '2026-01-01 00:01:02';
const paid = { orderId: order.id, tradeNo: trade.trade_no, amountFen: 109, status: 'paid',
  paidAt: Date.parse('2025-12-31T16:01:02Z') };

function message(values: Record<string, string>) {
  return Object.entries(values).sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0)
    .map(pair => pair.join('=')).join('&');
}

function verifyRequest({ sign: proof, ...fields }: Record<string, string>) {
  assert.equal(fields.app_id, env.ALIPAY_APP_ID);
  assert.equal(fields.sign_type, 'RSA2');
  assert.equal(fields.charset, 'utf-8');
  assert.match(fields.timestamp, /^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d$/);
  assert.ok(verify('RSA-SHA256', Buffer.from(message(fields)), merchant.publicKey, Buffer.from(proof, 'base64')));
  return JSON.parse(fields.biz_content) as Record<string, string>;
}

function proof(raw: string) {
  return sign('RSA-SHA256', Buffer.from(raw), gateway.privateKey).toString('base64');
}

function notification(overrides: Record<string, string | undefined> = {}) {
  const data = {
    ...trade, app_id: env.ALIPAY_APP_ID, seller_id: env.ALIPAY_SELLER_ID,
    notify_type: 'trade_status_sync', subject: '插件 A+B', gmt_payment: paymentTime, ...overrides,
  };
  const form = new URLSearchParams({ ...data, sign_type: 'RSA2', sign: proof(message(data)) });
  return new URLSearchParams(form.toString());
}

function reply(data: object, transform = (raw: string) => raw) {
  const raw = JSON.stringify(data, null, 2).replace('测试', '\\u6d4b\\u8bd5');
  return () => new Response('{"alipay_trade_query_response":' + transform(raw) + ',"sign":"' + proof(raw) + '"}');
}

test('checkout is a signed sandbox POST form with exact amounts and fixed callback origins', async () => {
  for (const [fen, value] of [[1, '0.01'], [109, '1.09'], [1010, '10.10'], [10000000000, '100000000.00']] as const) {
    const { action, fields } = await buildPayment(env, { ...order, amount_fen: fen });
    assert.equal(action, endpoint);
    assert.equal(fields.method, 'alipay.trade.page.pay');
    assert.equal(fields.notify_url, env.PUBLIC_ORIGIN + '/v1/alipay/notify');
    assert.equal(fields.return_url, env.PUBLIC_ORIGIN + '/account/services');
    assert.ok(Object.values(fields).every(value => typeof value === 'string'));
    assert.deepEqual(verifyRequest(fields), {
      out_trade_no: order.id, product_code: 'FAST_INSTANT_TRADE_PAY', total_amount: value, subject: order.subject,
    });
  }
});

test('local sandbox checkout signs without loopback notification or return URLs', async () => {
  for (const PUBLIC_ORIGIN of ['http://127.0.0.1:8787', 'http://localhost:8787', 'https://[::1]']) {
    const { fields } = await buildPayment({ ...env, PUBLIC_ORIGIN }, order);
    assert.ok(!('notify_url' in fields) && !('return_url' in fields));
    assert.equal(verifyRequest(fields).out_trade_no, order.id);
  }
  await assert.rejects(buildPayment({ ...env, PUBLIC_ORIGIN: 'http://plugins.example.invalid' }, order));
});

test('live, demo and unconfigured modes never sign, query or accept a callback', async () => {
  for (const PAYMENT_MODE of ['live', 'demo', undefined]) {
    const config = { ...env, PAYMENT_MODE };
    await assert.rejects(buildPayment(config, order), /sandbox only/);
    await assert.rejects(verifyNotification(config, notification()), /sandbox only/);
    await assert.rejects(queryPayment(config, order, assert.fail), /sandbox only/);
  }
});

test('invalid order, amount, subject and callback URLs fail before checkout', async () => {
  for (const id of ['', 'with-hyphens', 'x'.repeat(65)]) await assert.rejects(buildPayment(env, { ...order, id }));
  for (const amount_fen of [0, -1, 1.2, 10000000001, '1', NaN]) {
    const invalidOrder = { ...order };
    // Include a string from an untyped request as well as out-of-range numbers.
    Reflect.set(invalidOrder, 'amount_fen', amount_fen);
    await assert.rejects(buildPayment(env, invalidOrder));
  }
  await assert.rejects(buildPayment(env, { ...order, subject: 'a&b' }));
  await assert.rejects(buildPayment({ ...env, PUBLIC_ORIGIN: 'https://other.invalid/path' }, order));
});

test('verified retries return the same evidence, including decimal normalization and full refunds', async () => {
  const params = notification();
  assert.deepEqual(await verifyNotification(env, params), paid);
  assert.deepEqual(await verifyNotification(env, params), paid);
  for (const [total_amount, amountFen] of [['2', 200], ['1.2', 120], ['0.01', 1]] as const) {
    assert.deepEqual(await verifyNotification(env, notification({ total_amount, trade_status: 'TRADE_FINISHED' })),
      { ...paid, amountFen });
  }
  for (const fields of [{ trade_status: 'TRADE_CLOSED' }, { refund_fee: '1.09' }]) {
    assert.deepEqual(await verifyNotification(env, notification(fields)), { ...paid, status: 'closed', paidAt: null });
  }
});

test('tampering, repeated fields, RSA downgrade and wrong merchant or refund evidence fail closed', async () => {
  const changed = notification();
  changed.set('out_trade_no', 'other');
  await assert.rejects(verifyNotification(env, changed), /signature/);
  const duplicate = notification();
  duplicate.append('total_amount', '1.09');
  await assert.rejects(verifyNotification(env, duplicate), /Ambiguous/);
  const rsa = notification();
  rsa.set('sign_type', 'RSA');
  await assert.rejects(verifyNotification(env, rsa), /RSA2/);
  for (const fields of [
    { seller_id: '1' }, { app_id: '2' }, { auth_app_id: '3' }, { notify_type: 'other' },
    { trade_status: 'SUCCESS' }, { trade_no: '' }, { out_trade_no: 'not valid' },
    { total_amount: '0' }, { total_amount: '1.090' }, { total_amount: '1e2' }, { trans_currency: 'USD' },
    { gmt_refund: '2026-01-01 00:00:00' }, { refund_fee: '0.30' },
  ]) await assert.rejects(verifyNotification(env, notification(fields)));
});

test('paid trades require the signed payment time of the corresponding API', async () => {
  for (const value of ['', '2026-02-29 00:00:00', '2026-12-01 24:00:00', '2026-01-01T00:00:00Z']) {
    await assert.rejects(verifyNotification(env, notification({ gmt_payment: value, notify_time: paymentTime })), /payment time/);
    await assert.rejects(queryPayment(env, order, reply({ code: '10000', ...trade, send_pay_date: value,
      gmt_payment: paymentTime })), /payment time/);
  }
  await assert.rejects(queryPayment(env, order, reply({ code: '10000', ...trade })), /payment time/);
  const changed = notification();
  changed.set('gmt_payment', '2026-06-01 00:00:00');
  await assert.rejects(verifyNotification(env, changed), /signature/);
});

test('query signs the order and verifies original response bytes with escaped and nested fields', async () => {
  const answer = { code: '10000', ...trade, send_pay_date: paymentTime, msg: '测试 状态', nested: [{ note: '"},"sign":"} {' }] };
  const result = await queryPayment(env, order, (url, init) => {
    assert.equal(url, endpoint);
    assert.equal(init.method, 'POST');
    assert.equal(init.redirect, 'manual');
    const fields = Object.fromEntries(new URLSearchParams(init.body));
    assert.equal(fields.method, 'alipay.trade.query');
    assert.deepEqual(verifyRequest(fields), { out_trade_no: order.id });
    return reply(answer)();
  });
  assert.deepEqual(result, paid);
  await assert.rejects(queryPayment(env, order, reply(answer, raw => JSON.stringify(JSON.parse(raw)))), /signature/);
  await assert.rejects(queryPayment(env, order, reply(answer, raw => raw.replace('1.09', '9.99'))), /signature/);
});

test('query distinguishes verified missing trades, pending, closed and provider failures', async () => {
  const missing = { code: '40004', sub_code: 'ACQ.TRADE_NOT_EXIST' };
  assert.equal(await queryPayment(env, order, reply(missing)), null);
  await assert.rejects(queryPayment(env, order, () => Response.json({ alipay_trade_query_response: missing })));
  await assert.rejects(queryPayment(env, order, reply({ code: '20000' })));
  await assert.rejects(queryPayment(env, order, () => new Response('', { status: 503 })));
  const waiting = { code: '10000', ...trade, trade_status: 'WAIT_BUYER_PAY' };
  assert.equal(await queryPayment(env, order, reply({ ...waiting, trade_no: undefined })), null);
  assert.equal((await queryPayment(env, order, reply(waiting)))?.status, 'pending');
  assert.equal((await queryPayment(env, order, reply({ ...waiting, trade_status: 'TRADE_CLOSED' })))?.status, 'closed');
  const unsettled = { code: '10000', ...trade, additional_status: 'SELLER_NOT_RECEIVED' };
  assert.equal((await queryPayment(env, order, reply(unsettled)))?.status, 'pending');
});

test('validly signed queries cannot substitute a different order, amount or merchant', async () => {
  const valid = { code: '10000', ...trade, send_pay_date: paymentTime };
  await assert.rejects(queryPayment(env, { ...order, trade_no: '123' }, reply(valid)), /order mismatch/);
  for (const overrides of [
    { app_id: '1' }, { seller_id: '2' }, { out_trade_no: 'other' }, { total_amount: '1.1' },
    { total_amount: 1.09 }, { trade_status: 'UNKNOWN' }, { trade_no: undefined },
  ]) await assert.rejects(queryPayment(env, order, reply({ ...valid, ...overrides })));
});
