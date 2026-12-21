import assert from 'node:assert/strict';
import { mkdtempSync, rmSync, rmdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { DatabaseSync } from 'node:sqlite';
import test from 'node:test';
import { database, ephemeralKeys, wrapDatabase } from '../dev/local.ts';
import { authenticate, deleteAccount, desktopLogin, register, requestCode, requestDeletionCode } from '../src/accounts.ts';
import { day, minute, plan, random } from '../src/common.ts';
import type { SendMail } from '../src/types.ts';
import { checkEnvironment } from '../src/database.ts';
import { checkout, settle } from '../src/orders.ts';

test('offline sandbox restore revokes old grants and reapplies verified deletions and payments', async t => {
  const env = { DB: database(), PUBLIC_ORIGIN: 'https://restore.example.invalid', PAYMENT_MODE: 'sandbox', ...ephemeralKeys() };
  t.after(() => env.DB.close());
  const check = (candidate: typeof env) => checkEnvironment(candidate, 'sandbox', env.PUBLIC_ORIGIN);
  await check(env);
  let now = Date.now();
  t.mock.method(Date, 'now', () => now);
  let code: string | undefined;
  const deliver: SendMail = (_env, _email, value) => { code = value; };
  async function buyer(email: string) {
    await requestCode(env, email, 'test', now, deliver, 'register', plan);
    const res = await register(env, { email, code, agreed: true, challenge: random() }, 'test', now, plan);
    const session = res.headers.get('set-cookie');
    assert.ok(session);
    const cookie = session.split(';')[0];
    const request = new Request(env.PUBLIC_ORIGIN, { headers: { cookie } });
    const user = await authenticate(env, request, now, plan);
    const order = await checkout(env, user, { sku: plan.sku, requestId: random() }, now, { buildPayment: () => null });
    return { user, request, order };
  }
  const email = 'kept@example.invalid';
  const kept = await buyer(email);
  const removed = await buyer('removed@example.invalid');
  async function desktop(candidate: typeof env): Promise<{ token: string; ownedPlugins: string[] }> {
    now += minute;
    await requestCode(candidate, email, 'test', now, deliver, 'desktop', plan);
    return (await desktopLogin(candidate, { email, code }, 'test', now, plan)).json();
  }
  const { token } = await desktop(env);
  await requestDeletionCode(env, removed.user, now, deliver);

  const dir = mkdtempSync(join(tmpdir(), 'patina-restore-'));
  const snapshot = join(dir, 'sandbox.sqlite');
  let sqlite: DatabaseSync | undefined;
  t.after(() => {
    sqlite?.close();
    rmSync(snapshot, { force: true });
    rmdirSync(dir);
  });
  env.DB.prepare('VACUUM INTO ?').bind(snapshot).run();
  await deleteAccount(env, removed.user, { code });
  const payment = { orderId: kept.order.id, tradeNo: random(), amountFen: plan.amount_fen, status: 'paid' as const, paidAt: now };
  await settle(env, payment);

  // The snapshot predates both events. Keep it isolated until replay completes.
  sqlite = new DatabaseSync(snapshot);
  const restored = { ...env, DB: wrapDatabase(sqlite) };
  await assert.rejects(check({ ...restored, EMAIL_INDEX_KEY: random() }), { status: 503 });
  await check(restored);
  const count = (table: string) => restored.DB.prepare('SELECT count(*) AS n FROM ' + table).first()?.n;
  const transient = ['sessions', 'login_codes', 'approvals'];
  assert.deepEqual(transient.map(count), [3, 1, 2]);
  restored.DB.batch([
    ...transient.map(table => restored.DB.prepare('DELETE FROM ' + table)),
    restored.DB.prepare('DELETE FROM users WHERE id=?').bind(removed.user.id),
  ]);
  assert.deepEqual(transient.map(count), [0, 0, 0]);
  await assert.rejects(authenticate(restored, kept.request, now, plan), { status: 401 });
  const oldDesktop = new Request(env.PUBLIC_ORIGIN, { headers: { authorization: 'Bearer ' + token } });
  await assert.rejects(authenticate(restored, oldDesktop, now, plan), { status: 401 });
  assert.deepEqual(['users', 'orders', 'checkout_requests'].map(count), [1, 1, 1]);
  assert.deepEqual(sqlite.prepare('PRAGMA foreign_key_check').all(), []);
  await settle(restored, payment);
  await settle(restored, payment);
  const orders = (candidate: typeof env) => candidate.DB.prepare('SELECT id,user_id,status,paid_at FROM orders').all().results;
  assert.deepEqual(orders(restored), orders(env));
  assert.deepEqual((await desktop(restored)).ownedPlugins, [plan.pluginId]);
});
