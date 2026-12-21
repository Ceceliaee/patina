import type { Env, MailLimits, Purpose } from './types.ts';
import { day, requireThat, stmt } from './common.ts';

export function mailBudget(env: MailLimits) {
  const daily = env.MAIL_DAILY_LIMIT ?? '100';
  const monthly = env.MAIL_MONTHLY_LIMIT ?? '3000';
  requireThat([daily, monthly].every(value => typeof value === 'string' && /^[1-9]\d{1,8}$/.test(value))
    && Number(monthly) >= Number(daily), 503, '邮件额度配置无效');
  return { daily: Number(daily), monthly: Number(monthly) };
}

export async function reserveMail(env: MailLimits & Pick<Env, 'DB'>, purpose: Purpose | 'notice', now: number) {
  const { daily, monthly } = mailBudget(env);
  // Reserve a fraction of one day's capacity, even at the monthly boundary.
  const share = purpose === 'register' ? 20 : ['login', 'desktop'].includes(purpose) ? 10
    : purpose === 'notice' ? 6 : 0;
  const held = Math.ceil(daily * share / 100);
  const date = new Date(now);
  const nextDay = now - now % day + day;
  const nextMonth = Date.UTC(date.getUTCFullYear(), date.getUTCMonth() + 1, 1);
  // A single SQLite statement claims both quotas or neither.
  const { results } = await stmt(env, `WITH quotas(name,until,cap) AS (
      VALUES('mail-total',?,?),('mail-month',?,?)
    )
    INSERT INTO limits(key, expires_at, hits)
      SELECT name,until,1 FROM quotas WHERE NOT EXISTS (
        SELECT 1 FROM quotas JOIN limits ON limits.key=quotas.name
        WHERE limits.expires_at>? AND limits.hits>=quotas.cap)
    ON CONFLICT(key) DO UPDATE SET
      hits=CASE WHEN limits.expires_at<=? THEN 1 ELSE limits.hits+1 END,
      expires_at=CASE WHEN limits.expires_at<=? THEN excluded.expires_at ELSE limits.expires_at END
    RETURNING key`, nextDay, daily - held, nextMonth, monthly - held, now, now, now).all();
  requireThat(results.length === 2, 429, '发信额度暂时不足，请稍后再试');
}
