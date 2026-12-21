import assert from 'node:assert/strict';
import { generateKeyPairSync, sign } from 'node:crypto';
import test, { type TestContext } from 'node:test';
import { database, ephemeralKeys } from '../dev/local.ts';
import { queryPayment } from '../src/alipay.ts';
import { day, minute, plan, random } from '../src/common.ts';
import { checkEnvironment } from '../src/database.ts';
import { settle } from '../src/orders.ts';
import { reconcilePending } from '../src/reconciliation.ts';
import type { Awaitable, Order, QueryProvider } from '../src/types.ts';
import worker from '../src/index.ts';

const now = Date.UTC(2026, 11, 15, 6);
const timestamp = (ms: number) => new Date(ms + 8 * 3_600_000).toISOString().slice(0, 19).replace('T', ' ');
const merchant = generateKeyPairSync('rsa', { modulusLength: 2048 });
const gateway = generateKeyPairSync('rsa', { modulusLength: 2048 });
const config = {
  PUBLIC_ORIGIN: 'https://accounts.example.invalid', PAYMENT_MODE: 'sandbox',
  ALIPAY_APP_ID: '123', ALIPAY_SELLER_ID: '456',
  ALIPAY_PRIVATE_KEY: merchant.privateKey.export({ type: 'pkcs8', format: 'pem' }).toString(),
  ALIPAY_PUBLIC_KEY: gateway.publicKey.export({ type: 'spki', format: 'pem' }).toString(),
};
const empty = { checked: 0, paid: 0, closed: 0, failed: 0 };

function signed(fields: object) {
  const bytes = JSON.stringify(fields);
  const signature = sign('RSA-SHA256', Buffer.from(bytes), gateway.privateKey).toString('base64');
  return Response.json({ alipay_trade_query_response: fields, sign: signature });
}

async function fixture(t: TestContext) {
  const env = { ...config, ...ephemeralKeys(), DB: database() };
  t.after(() => env.DB.close());
  await checkEnvironment(env, 'sandbox', env.PUBLIC_ORIGIN);
  let n = 0;
  function create(age: number, { mode = 'sandbox', sku = plan.sku, amount = 1, status = 'pending' }: {
    mode?: string; sku?: string; amount?: number; status?: string;
  } = {}) {
    const user = random();
    const id = String(++n).padStart(32, '0');
    env.DB.prepare("INSERT INTO users VALUES(?,?,'v1.test.test',?)").bind(user, random(), now - day).run();
    env.DB.prepare(`INSERT INTO orders(id,user_id,mode,sku,request_id,subject,amount_fen,created_at,status)
      VALUES(?,?,?,?,?,?,?,?,?)`)
      .bind(id, user, mode, sku, random(), plan.subject, amount, now - age * minute, status).run();
    return id;
  }
  function read(id: string) {
    const order = env.DB.prepare('SELECT * FROM orders WHERE id=?').bind(id).first<Order>();
    assert.ok(order);
    return order;
  }
  const calls: string[] = [];
  const provider: QueryProvider & { reply(id: string): Awaitable<Response> } = {
    mode: 'sandbox', ready: () => true,
    queryPayment: (env, order) => queryPayment(env, order, () => {
      calls.push(order.id);
      return provider.reply(order.id);
    }),
    reply: () => signed({ code: '40004', sub_code: 'ACQ.TRADE_NOT_EXIST' }),
  };
  const run = (time = now) => reconcilePending(env, provider, time);
  return { create, read, calls, provider, run, env };
}

function receipt(id: string, extra: object = {}) {
  return signed({
    code: '10000', out_trade_no: id, trade_no: '2000' + id, trade_status: 'TRADE_SUCCESS',
    total_amount: '0.01', send_pay_date: timestamp(now), ...extra,
  });
}

test('only the short cron contacts the sandbox and counts failed rounds without logging identifiers', async t => {
  const { create, read, env } = await fixture(t);
  t.mock.method(Date, 'now', () => now);
  const paid = create(20);
  const pending = create(15);
  const contact = t.mock.method(globalThis, 'fetch');
  contact.mock.mockImplementation(async () => { throw new Error('private'); });
  contact.mock.mockImplementationOnce(async () => receipt(paid));
  await worker.scheduled({ cron: '17 3 * * *' }, env);
  assert.equal(contact.mock.callCount(), 0);
  await worker.scheduled({ cron: '*/10 * * * *' }, env);
  assert.equal(contact.mock.callCount(), 2);
  assert.equal(read(paid).status, 'paid');
  assert.equal(read(pending).status, 'pending');
  assert.equal(env.DB.prepare("SELECT hits FROM limits WHERE key='security:query'").first()?.hits, 1);
});

test('scheduled queries settle only eligible signed sandbox orders and share notification settlement', async t => {
  const { create, read, provider, run, calls, env } = await fixture(t);
  create(2);
  create(1441);
  create(20, { mode: 'demo' });
  create(21, { sku: 'other' });
  create(22, { amount: 2 });
  create(24, { status: 'closed' });
  const paid = create(15), closed = create(10), missing = create(8), waiting = create(3);
  provider.reply = id => {
    if (id === missing) return signed({ code: '40004', sub_code: 'ACQ.TRADE_NOT_EXIST' });
    if (id === closed) return receipt(id, { trade_status: 'TRADE_CLOSED' });
    if (id === waiting) return receipt(id, { trade_status: 'WAIT_BUYER_PAY' });
    return receipt(id);
  };
  assert.deepEqual(await run(), { checked: 4, paid: 1, closed: 1, failed: 0 });
  assert.deepEqual(calls, [paid, closed, missing, waiting]);
  assert.equal(read(paid).paid_at_from_query, 1);
  assert.equal(read(closed).status, 'closed');
  assert.equal(read(missing).trade_no, null);
  assert.equal(read(waiting).status, 'pending');
  const proof = { orderId: paid, amountFen: 1, tradeNo: '2000' + paid, status: 'paid' as const, paidAt: now - minute };
  await settle(env, proof, 'notification', plan, now);
  await settle(env, { ...proof, paidAt: now }, 'notification', plan, now);
  assert.equal(read(paid).paid_at, now - minute);
  assert.equal(read(paid).paid_at_from_query, 0);
});

test('overlapping invocations share a four-order budget, skip cooling orders and retry later', async t => {
  const { create, run, calls } = await fixture(t);
  const ids = [200, 190, 180, 170, 160, 150].map(age => create(age));
  const batches = await Promise.all([run(), run()]);
  assert.deepEqual(batches.map(batch => batch.checked).sort(), [0, 4]);
  assert.deepEqual(calls, ids.slice(0, 4));
  assert.equal((await run(now + 10 * minute)).checked, 2);
  assert.deepEqual(calls, ids);
  assert.deepEqual(await run(now + 50 * minute), empty);
  assert.equal((await run(now + 60 * minute)).checked, 4);
  assert.deepEqual(await run(now + day), empty);
});

test('unavailable, unsigned, inconsistent and incomplete responses grant nothing and remain retryable', async t => {
  const { create, read, run, provider } = await fixture(t);
  const ids = [12, 11, 10, 9].map(age => create(age));
  const failed = { ...empty, checked: 4, failed: 4 };
  const replies: ((id: string) => Response)[] = [
    () => { throw new Error('upstream private detail'); },
    () => Response.json({ alipay_trade_query_response: { code: '10000' } }),
    id => receipt(id, { send_pay_date: undefined }),
    id => receipt(id, { subject: 'other' }),
  ];
  provider.reply = id => replies[ids.indexOf(id)](id);
  assert.deepEqual(await run(), failed);
  assert.deepEqual(await run(now + 5 * minute), empty);
  provider.reply = id => receipt(id, [
    { send_pay_date: timestamp(now - day) }, { send_pay_date: timestamp(now + day) },
    { seller_id: '1' }, { total_amount: '0.02' },
  ][ids.indexOf(id)]);
  assert.deepEqual(await run(now + 10 * minute), failed);
  for (const id of ids) {
    assert.equal(read(id).status, 'pending');
    assert.equal(read(id).paid_at, null);
  }
  provider.reply = id => receipt(id);
  assert.deepEqual(await run(now + 20 * minute), { ...empty, checked: 4, paid: 4 });
});

test('a missing sandbox binding or disabled provider cannot start reconciliation', async t => {
  const { create, env, run, provider, calls } = await fixture(t);
  create(10);
  provider.ready = () => false;
  assert.deepEqual(await run(), empty);
  provider.ready = () => true;
  env.DB.prepare('DELETE FROM plugin_environment').run();
  await assert.rejects(run(), { message: 'Plugin order reconciliation failed' });
  assert.deepEqual(calls, []);
  assert.equal(env.DB.prepare('SELECT count(*) AS n FROM limits').first()?.n, 0);
});

test('a query in flight cannot override a concurrent closure or grant changed terms', async t => {
  const { create, read, run, provider, env } = await fixture(t);
  const closed = create(12), changed = create(10);
  provider.reply = async id => {
    if (id === closed) {
      await settle(env, { orderId: id, amountFen: 1, tradeNo: '2000' + id, status: 'closed', paidAt: null });
    } else {
      env.DB.prepare('UPDATE orders SET amount_fen=60 WHERE id=?').bind(id).run();
    }
    return receipt(id);
  };
  assert.deepEqual(await run(), { checked: 2, paid: 0, closed: 1, failed: 1 });
  assert.equal(read(closed).status, 'closed');
  assert.equal(read(changed).status, 'pending');
  assert.equal(read(changed).paid_at, null);
});

test('the gateway reader refuses redirects, oversized headers and oversized streams', async () => {
  const order = { id: '123', amount_fen: 1 };
  const query = (response: Response) => queryPayment(config, order, (_url, init) => {
    assert.equal(init.redirect, 'manual');
    return response;
  });
  await assert.rejects(query(Response.redirect('https://example.invalid')), /query failed/);
  const redirected = receipt(order.id);
  Object.defineProperty(redirected, 'redirected', { value: true });
  await assert.rejects(query(redirected), /query failed/);
  const declared = receipt(order.id);
  declared.headers.set('content-length', '65537');
  await assert.rejects(query(declared), /query failed/);
  let cancelled = false;
  let remaining = 6;
  const stream = new ReadableStream({
    pull(controller) {
      if (remaining-- > 0) controller.enqueue(new Uint8Array(16384));
      else controller.close();
    },
    cancel() { cancelled = true; },
  });
  await assert.rejects(query(new Response(stream)), /too large/);
  assert.ok(cancelled);
});
