import assert from 'node:assert/strict';
import test, { type TestContext } from 'node:test';
import { harness } from './account-harness.ts';
import { authenticate } from '../src/accounts.ts';
import { day, digest, minute, plan, random } from '../src/common.ts';
import { refund } from '../src/refunds.ts';
import { settle } from '../src/orders.ts';

async function fixture(t: TestContext) {
  const { env, call, login } = harness(t);
  const clock = { now: Date.now() };
  t.mock.method(Date, 'now', () => clock.now);
  const web = await login();
  const user = await authenticate(env, new Request(env.PUBLIC_ORIGIN, { headers: web }), clock.now, plan);
  const { id } = await call('orders', { requestId: random(), sku: plan.sku }, web);
  const route = `orders/${id}/refund` as const;
  const paid = { orderId: id, tradeNo: '12345', amountFen: 1, status: 'paid' as const, paidAt: clock.now };
  const closed = { ...paid, status: 'closed' as const, paidAt: null };
  const profile = async () => (await call('me', undefined, web)).ownedPlugins;
  const provider = { mode: 'demo' as const, queryRefundable: () => true, refundPayment: () => closed };
  return { env, call, login, clock, web, user, id, route, paid, closed, profile, provider };
}

test('only the owning web session can refund a paid order, with no client overrides', async t => {
  const { env, call, login, web, paid, route, profile, clock } = await fixture(t);
  await call(route, {}, web, 409);
  await settle(env, paid);
  await call(route, { amount: 1 }, web, 400);
  await call(route, {}, await login('second@example.invalid'), 404);
  await call(route, {}, { cookie: web.cookie }, 412);
  await call(route, {}, web, 403, 'https://other.invalid');
  const verifier = random();
  await call('device/approve', { challenge: await digest(verifier) }, web);
  const { token } = await call('device/exchange', { verifier }, {}, 200, null);
  await call(route, {}, { authorization: 'Bearer ' + token }, 403, null);
  assert.equal((await call('orders', undefined, web)).orders[0].refundUntil, paid.paidAt + 7 * day);
  clock.now += 7 * day - 1;
  assert.equal((await call(route, {}, web)).status, 'closed');
  assert.deepEqual(await profile(), []);
  assert.equal((await call(route, {}, web)).status, 'closed');
});

test('the exact seven-day boundary blocks new requests, never a confirmed reversal', async t => {
  const { env, call, login, clock, paid, closed, route } = await fixture(t);
  await settle(env, paid);
  clock.now += 7 * day;
  const web = await login();
  await call(route, {}, web, 409);
  const active = (await call('me', undefined, web)).ownedPlugins;
  assert.deepEqual(active, [plan.pluginId]);
  clock.now += day;
  await settle(env, closed);
  assert.deepEqual((await call('me', undefined, web)).ownedPlugins, []);
});

test('a provisional payout never extends the window and a duplicate purchase does not reopen an old order', async t => {
  const { env, call, login, web, paid, route, clock } = await fixture(t);
  clock.now += day;
  await settle(env, { ...paid, paidAt: clock.now }, 'query');
  assert.equal((await call('orders', undefined, web)).orders[0].refundUntil, paid.paidAt + 7 * day);
  clock.now += 7 * day;
  const fresh = await login();
  const next = await call('orders', { requestId: random(), sku: plan.sku }, fresh);
  assert.equal(next.id, paid.orderId);
  assert.equal(next.status, 'paid');
  await call(route, {}, fresh, 409);
  assert.deepEqual((await call('me', undefined, fresh)).ownedPlugins, [plan.pluginId]);
});

test('the payment round trip cannot outlive the user session or refund window', async t => {
  for (const revoke of [false, true]) {
    const { env, clock, user, id, paid, provider } = await fixture(t);
    await settle(env, paid);
    provider.queryRefundable = () => {
      if (revoke) env.DB.prepare('DELETE FROM sessions').run();
      else clock.now += 7 * day;
      return true;
    };
    const issue = t.mock.method(provider, 'refundPayment');
    await assert.rejects(refund(env, user, id, provider), { status: 409 });
    assert.equal(issue.mock.callCount(), 0);
  }
});

test('overlap, uncertain delivery and inconsistent evidence cannot remove paid service', async t => {
  const { env, clock, user, id, paid, closed, profile, provider } = await fixture(t);
  await settle(env, paid);
  const issue = t.mock.method(provider, 'refundPayment', () => ({ ...closed, orderId: random() }));
  const request = () => refund(env, user, id, provider);
  const results = await Promise.allSettled([request(), request()]);
  assert.deepEqual(results.map(result => {
    assert.equal(result.status, 'rejected');
    return result.reason.status;
  }).sort(), [409, 503]);
  assert.equal(issue.mock.callCount(), 1);
  assert.deepEqual(await profile(), [plan.pluginId]);
  clock.now += minute;
  issue.mock.mockImplementationOnce(() => { throw new Error('timeout'); });
  await assert.rejects(request(), /timeout/);
  assert.deepEqual(await profile(), [plan.pluginId]);
  assert.ok(env.DB.prepare('SELECT 1 FROM limits WHERE key=?').bind('refund:' + id).first());
});
