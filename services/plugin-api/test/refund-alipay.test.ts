import assert from 'node:assert/strict';
import { generateKeyPairSync, sign, verify } from 'node:crypto';
import test from 'node:test';
import { type GatewayFetch, queryPayment, queryRefund, queryRefundable, refundPayment } from '../src/alipay.ts';

type GatewayCall = { url: string; init: Parameters<GatewayFetch>[1] };

const merchant = generateKeyPairSync('rsa', { modulusLength: 2048 });
const gateway = generateKeyPairSync('rsa', { modulusLength: 2048 });
const env = {
  PAYMENT_MODE: 'sandbox', ALIPAY_APP_ID: '1001', ALIPAY_SELLER_ID: '2002',
  ALIPAY_PRIVATE_KEY: merchant.privateKey.export({ type: 'pkcs8', format: 'pem' }).toString(),
  ALIPAY_PUBLIC_KEY: gateway.publicKey.export({ type: 'spki', format: 'pem' }).toString(),
};
const order = {
  mode: 'sandbox', status: 'paid', id: 'a'.repeat(32), trade_no: '20261201000000012345', amount_fen: 109,
};
const match = { code: '10000', out_trade_no: order.id, trade_no: order.trade_no };
const query = { ...match, trade_status: 'TRADE_SUCCESS', total_amount: '1.09', send_pay_date: '2026-12-01 13:00:00' };
const refunded = { ...match, fund_change: 'Y', refund_fee: '1.09' };
const refundQuery = {
  ...match, out_request_no: 'refund_' + order.id, total_amount: '1.09', refund_amount: '1.09',
  refund_status: 'REFUND_SUCCESS',
};

function reply(data: object, method = 'refund', key = gateway.privateKey) {
  const raw = JSON.stringify(data, null, 2);
  const signature = sign('RSA-SHA256', Buffer.from(raw), key).toString('base64');
  return new Response('{"alipay_trade_' + method + '_response":' + raw + ',"sign":"' + signature + '"}');
}

test('refund eligibility requires an original paid sandbox transaction and verified TRADE_SUCCESS', async () => {
  const check = (extra: object) => queryRefundable(env, order, () => reply({ ...query, ...extra }, 'query'));
  assert.equal(await check({}), true);
  for (const trade_status of ['TRADE_FINISHED', 'TRADE_CLOSED', 'WAIT_BUYER_PAY']) {
    assert.equal(await check({ trade_status }), false);
  }
  const finished = await queryPayment(env, order, () => reply({ ...query, trade_status: 'TRADE_FINISHED' }, 'query'));
  assert.equal(finished?.status, 'paid');
  assert.equal(await check({ refund_fee: '1.09' }), false);
  assert.equal(await check({ refund_amount: '0.10' }), false);
  assert.equal(await check({ refund_status: 'REFUND_SUCCESS' }), false);
  assert.equal(await check({ additional_status: 'TRADE_UNSETTLED' }), false);
  assert.equal(await check({ code: '40004', sub_code: 'ACQ.TRADE_NOT_EXIST' }), false);
  for (const extra of [
    { refund_fee: '0.10' }, { gmt_refund: '2026-12-02 13:00:00' }, { out_biz_no: 'previous' },
    { trade_no: '9876' }, { total_amount: '2' }, { seller_id: '3003' }, { send_pay_date: undefined },
  ]) await assert.rejects(check(extra), { message: 'Alipay refund eligibility unconfirmed' });
  await assert.rejects(queryRefundable(env, order, () => reply(query, 'query', merchant.privateKey)));
});

test('explicit retries sign exactly one full original refund with the same request number', async () => {
  const calls: GatewayCall[] = [];
  const send: GatewayFetch = (url, init) => {
    calls.push({ url, init });
    return reply(refunded);
  };
  for (let i = 1; i <= 2; i++) {
    const proof = await refundPayment(env, order, send);
    assert.deepEqual(proof, {
      orderId: order.id, amountFen: 109, tradeNo: order.trade_no, status: 'closed', paidAt: null,
    });
    assert.equal(calls.length, i);
    const { url, init } = calls[i - 1];
    assert.equal(url, 'https://openapi-sandbox.dl.alipaydev.com/gateway.do');
    assert.equal(init.method, 'POST');
    assert.equal(init.redirect, 'manual');
    assert.ok(init.signal instanceof AbortSignal);
    const { sign: signature, ...fields } = Object.fromEntries(new URLSearchParams(init.body));
    const bytes = Object.keys(fields).sort().map(key => key + '=' + fields[key]).join('&');
    assert.ok(verify('RSA-SHA256', Buffer.from(bytes), merchant.publicKey, Buffer.from(signature, 'base64')));
    assert.equal(fields.method, 'alipay.trade.refund');
    assert.equal(fields.sign_type, 'RSA2');
    assert.equal(fields.app_id, env.ALIPAY_APP_ID);
    assert.deepEqual(JSON.parse(fields.biz_content), {
      out_trade_no: order.id, trade_no: order.trade_no, out_request_no: 'refund_' + order.id, refund_amount: '1.09',
    });
  }
});

test('unconfirmed, inconsistent or partial refunds never close the order or cause another request', async () => {
  const invalid = [
    { code: '40004' }, { sub_code: 'ACQ.SYSTEM_ERROR' }, { fund_change: 'N' }, { fund_change: undefined },
    { refund_fee: undefined }, { refund_fee: '0.09' }, { refund_fee: '2.00' }, { refund_fee: 1.09 },
    { refund_currency: 'USD' }, { total_amount: '2.00' }, { refund_amount: '0.01' },
    { trade_no: '789' }, { out_trade_no: 'another' }, { out_request_no: 'previous' },
    { app_id: '0' }, { seller_id: '0' },
  ];
  for (const send of [
    ...invalid.map(extra => () => reply({ ...refunded, ...extra })),
    () => reply(refunded, 'query'),
    () => reply(refunded, 'refund', merchant.privateKey),
    () => Response.redirect('https://example.invalid'),
    () => new Response(new Uint8Array(65537)),
    () => { throw new Error('private transport detail'); },
  ]) {
    let calls = 0;
    await assert.rejects(refundPayment(env, order, () => { calls++; return send(); }),
      { message: 'Alipay refund unconfirmed' });
    assert.equal(calls, 1);
  }
});

test('missing trade references, unrelated modes and unpaid orders cannot start a refund', async () => {
  let calls = 0;
  const send = () => { calls++; return reply(refunded); };
  for (const extra of [{ trade_no: null }, { trade_no: 'demo' }, { status: 'closed' }, { status: 'pending' },
    { mode: 'demo' }]) {
    const other = { ...order, ...extra };
    assert.equal(await queryRefundable(env, other, send), false);
    await assert.rejects(refundPayment(env, other, send));
    await assert.rejects(queryRefund(env, other, send));
  }
  for (const extra of [{ id: 'a'.repeat(58) }, { amount_fen: 0 }, { amount_fen: 1.1 }]) {
    await assert.rejects(refundPayment(env, { ...order, ...extra }, send));
  }
  await assert.rejects(refundPayment({ ...env, PAYMENT_MODE: 'live' }, order, send));
  assert.equal(calls, 0);
});

test('refund reconciliation reads the original request once and requires signed full success', async () => {
  const calls: GatewayCall[] = [];
  const proof = await queryRefund(env, order, (url, init) => {
    calls.push({ url, init });
    return reply(refundQuery, 'fastpay_refund_query');
  });
  assert.deepEqual(proof, {
    orderId: order.id, amountFen: 109, tradeNo: order.trade_no, status: 'closed', paidAt: null,
  });
  assert.equal(calls.length, 1);
  const [{ url, init }] = calls;
  assert.equal(url, 'https://openapi-sandbox.dl.alipaydev.com/gateway.do');
  assert.equal(init.method, 'POST');
  assert.equal(init.redirect, 'manual');
  assert.ok(init.signal instanceof AbortSignal);
  const { sign: signature, ...fields } = Object.fromEntries(new URLSearchParams(init.body));
  const bytes = Object.keys(fields).sort().map(key => key + '=' + fields[key]).join('&');
  assert.ok(verify('RSA-SHA256', Buffer.from(bytes), merchant.publicKey, Buffer.from(signature, 'base64')));
  assert.equal(fields.method, 'alipay.trade.fastpay.refund.query');
  assert.deepEqual(JSON.parse(fields.biz_content), {
    out_trade_no: order.id, trade_no: order.trade_no, out_request_no: 'refund_' + order.id,
  });
  for (const result of [
    { code: '40004', sub_code: 'ACQ.TRADE_NOT_EXIST' }, { code: '10000' },
    { ...refundQuery, refund_status: undefined }, { ...refundQuery, refund_status: 'PENDING' },
  ]) assert.equal(await queryRefund(env, order, () => reply(result, 'fastpay_refund_query')), null);
});

test('incomplete and inconsistent refund query evidence never confirms a refund', async () => {
  const invalid = [
    { code: '40004', sub_code: 'ACQ.SYSTEM_ERROR' }, { app_id: '0' }, { seller_id: '0' },
    { out_trade_no: 'other' }, { trade_no: '123' }, { out_request_no: 'another_request' },
    { total_amount: '1.10' }, { refund_amount: '0.01' }, { refund_amount: 1.09 }, { trans_currency: 'USD' },
    ...['out_trade_no', 'trade_no', 'out_request_no', 'total_amount', 'refund_amount'].map(key => ({ [key]: undefined })),
  ];
  for (const send of [
    ...invalid.map(extra => () => reply({ ...refundQuery, ...extra }, 'fastpay_refund_query')),
    () => reply(refundQuery, 'fastpay_refund_query', merchant.privateKey),
    () => reply(refundQuery, 'refund'),
    () => Response.redirect('https://example.invalid'),
    () => { throw new Error('private transport detail'); },
  ]) {
    let calls = 0;
    await assert.rejects(queryRefund(env, order, () => { calls++; return send(); }),
      { message: 'Alipay refund query unconfirmed' });
    assert.equal(calls, 1);
  }
});
