import assert from 'node:assert/strict';
import test from 'node:test';
import { day, digest, minute, plan, random } from '../src/common.ts';
import type { CatalogItem } from '../src/types.ts';
import { productCatalog } from '../src/catalog.ts';
import { harness } from './account-harness.ts';

const other = { ...plan, pluginId: 'example.timer', sku: 'plugin:example.timer', subject: 'Timer 测试插件', amount_fen: 2 };

test('paid plugins are individually owned, retained after re-login, and refunded independently', async t => {
  const { call, login } = harness(t, undefined, [plan, other]);
  let now = Date.now();
  t.mock.method(Date, 'now', () => now);
  const page = await login();
  assert.deepEqual((await call('info')).plugins, [plan, other]);
  const buy = (item: CatalogItem, requestId = random()) => call('orders', { sku: item.sku, requestId }, page);
  const same = random();
  const [one, retry] = await Promise.all([buy(plan, same), buy(plan)]);
  assert.equal(one.id, retry.id);
  await call('orders', { sku: other.sku, requestId: same }, page, 409);
  const two = await buy(other);
  assert.notEqual(one.id, two.id);
  const access = (item: CatalogItem, status: number) => call('service/access?pluginId=' + item.pluginId, undefined, page, status);
  await call('orders/' + one.id + '/simulate', {}, page);
  await access(plan, 200);
  await access(other, 403);
  await call('orders/' + two.id + '/simulate', {}, page);
  const verifier = random();
  await call('device/approve', { challenge: await digest(verifier) }, page);
  const device = await call('device/exchange', { verifier }, {}, 200, null);
  assert.equal(device.sessionExpiresAt, now + 30 * day);
  assert.deepEqual(device.ownedPlugins, [plan.pluginId, other.pluginId]);
  assert.equal((await buy(plan)).status, 'paid');
  assert.equal((await call('orders', undefined, page)).orders.length, 2);
  now += minute;
  await call('orders/' + one.id + '/refund', {}, page);
  await access(plan, 403);
  await access(other, 200);
  const refreshed = await call('me', undefined, { authorization: 'Bearer ' + device.token });
  assert.equal(refreshed.sessionExpiresAt, device.sessionExpiresAt);
  assert.deepEqual(refreshed.ownedPlugins, [other.pluginId]);
  now += 3 * 365 * day;
  const fresh = await login();
  assert.deepEqual((await call('me', undefined, fresh)).ownedPlugins, [other.pluginId]);
  await call('orders/' + two.id + '/refund', {}, fresh, 409);
  assert.deepEqual((await call('me', undefined, fresh)).ownedPlugins, [other.pluginId]);
});

test('recent closed orders never displace a refundable purchase or a pending payment', async t => {
  const { call, login, env } = harness(t, undefined, [plan, other]);
  const page = await login();
  const buy = (sku: string) => call('orders', { sku, requestId: random() }, page);
  const paid = await buy(plan.sku);
  await call('orders/' + paid.id + '/simulate', {}, page);
  const pending = await buy(other.sku);
  for (let i = 1; i <= 22; i++) {
    env.DB.prepare(`INSERT INTO orders(id,user_id,request_id,mode,sku,subject,amount_fen,created_at,status)
      SELECT ?,user_id,?,mode,sku,subject,amount_fen,created_at+?,'closed' FROM orders WHERE id=?`)
      .bind(random(), random(), i, pending.id).run();
  }
  const { orders } = await call('orders', undefined, page);
  assert.equal(orders.length, 22);
  const refundUntil = orders.find(order => order.id === paid.id)?.refundUntil;
  assert.ok(refundUntil && refundUntil > Date.now());
  assert.equal(orders.find(order => order.id === pending.id)?.status, 'pending');
});

test('the catalog only sells plugin IDs the desktop host accepts', () => {
  const entry = (pluginId: string) => ({ ...plan, pluginId, sku: 'plugin:' + pluginId });
  assert.doesNotThrow(() => productCatalog(entry('a' + '0'.repeat(79))));
  for (const id of ['1counter', 'Example', 'a'.repeat(81), 'a/b']) {
    assert.throws(() => productCatalog(entry(id)));
  }
  assert.throws(() => productCatalog({ ...plan, subject: ' ' }));
  const plugins = Array.from({ length: 256 }, (_, i) => entry('example.' + i));
  assert.equal(productCatalog(plugins).plugins.length, 256);
  assert.throws(() => productCatalog([...plugins, plan]));
});

test('the catalog and database reject ambiguous ownership and duplicate paid orders', async t => {
  assert.throws(() => productCatalog([plan, plan]));
  assert.throws(() => productCatalog({ ...plan, sku: other.sku }));
  const { call, login, env } = harness(t);
  const page = await login();
  await call('orders', { sku: other.sku, requestId: random() }, page, 400);
  const { id } = await call('orders', { sku: plan.sku, requestId: random() }, page);
  await call('orders/' + id + '/simulate', {}, page);
  assert.throws(() => env.DB.prepare(`INSERT INTO orders(id,user_id,request_id,mode,sku,subject,amount_fen,created_at)
    SELECT ?,user_id,?,mode,sku,subject,amount_fen,created_at FROM orders WHERE id=?`)
    .bind(random(), random(), id).run(), /UNIQUE/);
  env.DB.prepare('DROP INDEX one_plugin_purchase').run();
  await call('me', undefined, page, 503);
});
