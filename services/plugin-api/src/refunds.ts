import type { Env, Order, PaidOrder, Provider, User } from './types.ts';
import { day, limit, minute, requireThat, stmt } from './common.ts';
import { owned, refundUntil, settle } from './orders.ts';
import { orderItem } from './catalog.ts';

type RefundProvider = Pick<Provider, 'mode' | 'queryRefundable' | 'refundPayment'>;

function withinWindow(order: Order, now: number): asserts order is PaidOrder {
  const until = refundUntil(order);
  requireThat(order.status === 'paid' && order.trade_no && order.paid_at !== null && until !== null
    && now >= order.paid_at && now < until,
    409, '订单未支付或已超过 7 天退款申请期限');
}

export async function refund(env: Env, user: User, id: string, provider: RefundProvider) {
  requireThat(user.kind === 'browser' && provider.mode === env.PAYMENT_MODE, 403);
  const order = await owned(env, user, id);
  if (order.status === 'closed' && order.paid_at !== null) return 'closed';
  const plan = orderItem(user.plan, order.sku);
  requireThat(order.amount_fen === plan.amount_fen, 409, '订单与商品不一致');
  withinWindow(order, Date.now());
  await limit(env, 'query:' + user.id, 20, minute, Date.now());
  requireThat(await provider.queryRefundable(env, order), 409, '当前交易不可退款，请核对支付状态');

  // Recheck after the gateway round trip. Reserve the order before issuing
  // the refund. A lost response leaves a 24-hour marker for read-only checks.
  // A manual retry may reuse the same request ID after one minute.
  const now = Date.now();
  withinWindow(order, now);
  const lease = await stmt(env, `INSERT INTO limits(key,expires_at,hits)
    SELECT 'refund:' || id, ?, 1 FROM orders
    WHERE id=? AND user_id=? AND mode=? AND sku=? AND status='paid'
      AND amount_fen=? AND trade_no=? AND paid_at=? AND paid_at_from_query=?
      AND EXISTS (SELECT 1 FROM sessions WHERE digest=? AND user_id=orders.user_id
        AND kind='browser' AND expires_at>?)
    ON CONFLICT(key) DO UPDATE SET expires_at=excluded.expires_at
      WHERE limits.expires_at<=? RETURNING key`,
    now + day, id, user.id, order.mode, plan.sku, plan.amount_fen, order.trade_no,
    order.paid_at, order.paid_at_from_query, user.digest, now, now + day - minute).first();
  requireThat(lease, 409, '退款正在处理或登录状态已变化，请刷新并核对订单');
  withinWindow(order, Date.now());
  const proof = await provider.refundPayment(env, order);
  requireThat(proof?.status === 'closed' && proof.orderId === id && proof.tradeNo === order.trade_no
    && proof.amountFen === order.amount_fen, 503, '退款结果未确认，请核对支付状态');
  // Settlement of an already confirmed refund is independent of the cutoff.
  return settle(env, proof, 'query', plan);
}
