import type { Env, QueryOrder, QueryProvider } from './types.ts';
import { day, minute, stmt } from './common.ts';
import { patina } from './catalog.ts';
import { checkEnvironment } from './database.ts';
import { queryAndSettle } from './orders.ts';

type ReviewOrder = QueryOrder & { review_since: number };

// Reserve before contacting the gateway. A failed query backs off just like a
// pending one. Selecting from orders avoids recreating a deleted user's limit.
function claim(env: Env, order: ReviewOrder, now: number) {
  const age = now - order.review_since;
  const delay = age < 60 * minute ? 10 : age < 360 * minute ? 60 : 180;
  return stmt(env, `INSERT INTO limits(key, expires_at, hits)
    SELECT 'pay-sync:' || id, ?, 1 FROM orders
    WHERE id=? AND mode='sandbox' AND sku=? AND status=?
    ON CONFLICT(key) DO UPDATE SET expires_at=excluded.expires_at
    WHERE limits.expires_at<=? RETURNING hits`,
    now + delay * minute, order.id, order.sku, order.status, now).first();
}

export async function reconcilePending(env: Env, provider: QueryProvider, now = Date.now()) {
  const counts = { checked: 0, paid: 0, closed: 0, failed: 0 };
  try {
    if (provider.mode !== 'sandbox' || env.PAYMENT_MODE !== 'sandbox' || !provider.ready(env)) return counts;
    await checkEnvironment(env, 'sandbox', env.PUBLIC_ORIGIN);
    // One bounded batch even if the scheduler delivers overlapping events.
    const lease = await stmt(env, `INSERT INTO limits(key, expires_at, hits)
      VALUES('pay-sync-round', ?, 1)
      ON CONFLICT(key) DO UPDATE SET expires_at=excluded.expires_at
      WHERE limits.expires_at<=? RETURNING hits`, now + 5 * minute, now).first();
    if (!lease) return counts;
    // For a lost refund response, only query the original refund. Never
    // issue a refund from the scheduler, even after a transient failure.
    const { results } = await stmt(env, `WITH review AS (
        SELECT *, created_at AS review_since FROM orders
          WHERE status='pending' AND created_at BETWEEN ? AND ?
        UNION ALL
        SELECT orders.*, limits.expires_at-? AS review_since FROM limits
          JOIN orders ON orders.id=substr(limits.key,8)
          WHERE limits.key GLOB 'refund:*' AND limits.expires_at>? AND orders.status='paid'
      )
      SELECT id,mode,sku,subject,amount_fen,trade_no,created_at,status,review_since FROM review
      WHERE mode='sandbox' AND EXISTS (SELECT 1 FROM json_each(?) item
          WHERE sku=json_extract(item.value,'$.sku') AND amount_fen=json_extract(item.value,'$.amount_fen'))
        AND NOT EXISTS (SELECT 1 FROM limits WHERE key='pay-sync:' || review.id AND expires_at>?)
      ORDER BY review_since, id LIMIT 4`,
      now - day, now - 3 * minute, day, now, JSON.stringify(patina.plugins), now).all<ReviewOrder>();
    for (const order of results) {
      if (!await claim(env, order, now)) continue;
      counts.checked++;
      try {
        const status = await queryAndSettle(env, order, provider, patina, now);
        if (status !== order.status && (status === 'paid' || status === 'closed')) counts[status]++;
      } catch {
        counts.failed++;
      }
    }
    return counts;
  } catch {
    // Scheduled errors may be recorded by the runtime.
    throw new Error('Plugin order reconciliation failed');
  }
}
