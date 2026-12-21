import assert from 'node:assert/strict';
import test from 'node:test';
import { database } from '../dev/local.ts';
import { day, minute } from '../src/common.ts';
import { reserveMail } from '../src/mail-budget.ts';
import { harness } from './account-harness.ts';

const at = Date.UTC(2026, 10, 29, 23, 59);
function counters(env: { DB: ReturnType<typeof database> }) {
  const { results } = env.DB.prepare("SELECT key,hits FROM limits WHERE key IN ('mail-total','mail-month')")
    .all<{ key: string; hits: number }>();
  return Object.fromEntries(results.map(row => [row.key, row.hits]));
}

test('daily slots are shared, with capacity reserved for sign-in and account recovery', async t => {
  const env = { DB: database() };
  t.after(() => env.DB.close());
  const send = (purpose: Parameters<typeof reserveMail>[1]) => reserveMail(env, purpose, at);
  for (let i = 0; i < 79; i++) await send('register');
  const claims = await Promise.allSettled([send('register'), send('register')]);
  assert.equal(claims.filter(c => c.status === 'fulfilled').length, 1);
  assert.equal(claims.find(c => c.status === 'rejected')?.reason.status, 429);
  for (let i = 0; i < 10; i++) await send('login');
  for (const purpose of ['register', 'login', 'desktop'] as const) await assert.rejects(send(purpose), { status: 429 });
  await send('notice');
  for (let i = 0; i < 9; i++) await send('email-old');
  await assert.rejects(send('delete'), { status: 429 });
  assert.deepEqual(counters(env), { 'mail-total': 100, 'mail-month': 100 });
  await reserveMail(env, 'register', at + minute);
  assert.deepEqual(counters(env), { 'mail-total': 1, 'mail-month': 101 });
});

test('changing capacity preserves usage and a full month does not consume a daily slot', async t => {
  const env = { DB: database(), MAIL_DAILY_LIMIT: '200', MAIL_MONTHLY_LIMIT: '400' };
  t.after(() => env.DB.close());
  const db = env.DB;
  db.prepare("INSERT INTO limits VALUES('mail-total',?,100)").bind(at + 2 * minute).run();
  await reserveMail(env, 'register', at);
  assert.equal(counters(env)['mail-total'], 101);
  await reserveMail(env, 'desktop', at + minute);
  assert.equal(counters(env)['mail-total'], 102);
  db.prepare("UPDATE limits SET hits=400 WHERE key='mail-month'").run();
  await assert.rejects(reserveMail(env, 'delete', at + 2 * minute), { status: 429 });
  assert.deepEqual(counters(env), { 'mail-total': 102, 'mail-month': 400 });
  await reserveMail(env, 'login', at + day + minute);
  assert.deepEqual(counters(env), { 'mail-total': 1, 'mail-month': 1 });
  env.MAIL_DAILY_LIMIT = 'not configured';
  await assert.rejects(reserveMail(env, 'login', at + day + minute), { status: 503 });
});

test('a failed mail delivery consumes quota but leaves no valid code', async t => {
  const { call, env } = harness(t, () => { throw new Error('undelivered'); });
  await call('code', { email: 'test@example.invalid' }, {}, 503);
  assert.deepEqual(counters(env), { 'mail-total': 1, 'mail-month': 1 });
  assert.equal(env.DB.prepare('SELECT count(*) n FROM login_codes').first()?.n, 0);
});
