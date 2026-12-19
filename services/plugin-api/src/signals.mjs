import { day, HttpError, limit, minute, stmt } from './common.mjs';
import { mailBudget, reserveMail } from './mail-budget.mjs';

// Bounded counters only. Never persist request data, exception text or
// per-customer identifiers in these signals or send them in a summary.
const hour = 60 * minute;
const thresholds = [
  ['security:auth', [12, '注册或登录请求被拒绝']],
  ['security:throttle', [10, '操作触发数据库限流']],
  ['security:notify', [3, '支付通知未被接受']],
  ['security:query', [2, '自动查单出现异常的批次']],
  ['security:unavailable', [3, '账户或支付请求处理异常']],
];

export async function recordFailure(env, route, status, now) {
  let key;
  if (route === 'POST /v1/alipay/notify') key = 'security:notify';
  else if (route === 'scheduled') key = 'security:query';
  else if (status === 429) key = 'security:throttle';
  else if (status >= 500) key = 'security:unavailable';
  else if (status === 400 && ['POST /v1/register', 'POST /v1/login', 'POST /v1/desktop/login'].includes(route)) {
    key = 'security:auth';
  }
  if (!key) return;
  try {
    await limit(env, key, 100, hour, now);
  } catch {
    // A full counter or unavailable telemetry must not change the API result.
  }
}

// Only called by the scheduler after the environment and key check.
export async function sendSummary(env, now, deliver) {
  const to = env.SECURITY_ALERT_TO;
  if (!to) return;
  if (typeof to !== 'string' || !/^[a-z0-9._+-]{1,64}@[a-z0-9.-]+\.[a-z]{2,63}$/i.test(to) || to.length > 254) {
    throw new Error('Invalid alert recipient');
  }
  const { daily, monthly } = mailBudget(env);
  const signals = new Map([...thresholds,
    ['mail-total', [Math.ceil(daily * 0.7), '当日发信额度已使用']],
    ['mail-month', [Math.ceil(monthly * 0.7), '当月发信额度已使用']],
  ]);
  const { results } = await stmt(env, `SELECT key,hits,expires_at FROM limits AS event
    WHERE key IN (${Array(signals.size).fill('?').join(',')}) AND expires_at>?
      AND NOT EXISTS (SELECT 1 FROM limits WHERE key='notice:' || event.key AND expires_at>?)`,
    ...signals.keys(), now, now).all();
  const active = results.filter(row => row.hits >= signals.get(row.key)[0]);
  if (!active.length) return;
  try {
    // Reserve before delivery, even if multiple triggers run concurrently.
    await limit(env, 'notice:hour', 1, hour, now);
    await limit(env, 'notice:day', 4, day, now);
    await reserveMail(env, 'notice', now);
  } catch (error) {
    if (error instanceof HttpError && error.status === 429) return;
    throw error;
  }
  const lines = active.map(({ key, hits }) => signals.get(key)[1] + ' ' + hits + ' 次');
  await deliver(env, to, 'Patina 沙箱安全提醒', lines.join('\n'));
  await env.DB.batch(active.map(({ key, expires_at }) => stmt(env,
    'INSERT OR REPLACE INTO limits(key, expires_at, hits) VALUES(?, ?, 1)', 'notice:' + key, expires_at)));
}
