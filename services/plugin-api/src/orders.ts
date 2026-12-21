import type { CatalogItem, Checkout, Env, HistoryOrder, Input, Order, OrderStatus, PaymentProof, Product, Profile, Provider,
  QueryOrder, QueryProvider, SqlRow, User } from './types.ts';
import { day, limit, minute, productKey, requireThat, stmt } from './common.ts';
import { itemsFor, orderItem, patina } from './catalog.ts';

type HistoryRow = Omit<Order, 'user_id' | 'request_id' | 'trade_no' | 'mode'>;
type PaymentBuilder = Pick<Provider, 'buildPayment'>;

export function sessionProfile(env: Env, session: string, plan: Product) {
  // The current server catalog maps product-scoped SKUs to exact plugin IDs.
  // Closing a payment removes only that plugin, without an expiration clock.
  return stmt(env, `SELECT users.id, sessions.expires_at AS sessionExpiresAt, (
    SELECT json_group_array(json_extract(plugin.value, '$.pluginId'))
    FROM json_each(?) AS plugin WHERE EXISTS (
      SELECT 1 FROM orders WHERE user_id=users.id AND mode=? AND status='paid'
        AND sku=json_extract(plugin.value, '$.sku'))
  ) AS ownedPlugins FROM sessions JOIN users ON users.id=sessions.user_id
    WHERE sessions.digest=? AND sessions.expires_at>?`,
    JSON.stringify(itemsFor(plan)), env.PAYMENT_MODE, session, Date.now());
}

export function ownedPluginIds(profile: Profile): string[] {
  const ids: unknown = JSON.parse(profile.ownedPlugins);
  requireThat(Array.isArray(ids) && ids.every(id => typeof id === 'string'), 503);
  return ids;
}

export function refundUntil(order: HistoryRow) {
  if (order.status !== 'paid' || order.paid_at === null
    || !Number.isSafeInteger(order.paid_at) || order.paid_at <= 0) return null;
  // send_pay_date can be later than the buyer's payment. Use the earlier
  // bound until a payment notification supplies the actual time.
  const start = order.paid_at_from_query ? Math.min(order.created_at, order.paid_at) : order.paid_at;
  return start + 7 * day;
}

export async function history(env: Env, user: User): Promise<HistoryOrder[]> {
  // Never hide a refund or resume action behind a cap on historical orders.
  // The unique purchase index bounds open orders to one per catalog item.
  const { results } = await stmt(env, `WITH catalog(sku) AS (SELECT value FROM json_each(?)),
    recent AS (SELECT id FROM orders WHERE user_id=? AND mode=? AND status='closed'
      AND sku IN (SELECT sku FROM catalog) ORDER BY created_at DESC,id DESC LIMIT 20),
    visible AS (SELECT id FROM orders WHERE user_id=? AND mode=? AND status IN ('pending','paid')
      AND sku IN (SELECT sku FROM catalog) UNION ALL SELECT id FROM recent)
    SELECT id,sku,subject,amount_fen,status,created_at,paid_at,paid_at_from_query
    FROM orders WHERE id IN (SELECT id FROM visible) ORDER BY created_at DESC,id DESC`,
    JSON.stringify(itemsFor(user.plan).map(p => p.sku)),
    user.id, env.PAYMENT_MODE, user.id, env.PAYMENT_MODE).all<HistoryRow>();
  return results.map(row => {
    const { paid_at_from_query, ...order } = row;
    return { ...order, refundUntil: refundUntil(row) };
  });
}

export async function owned(env: Env, user: User, id: string) {
  const order = await stmt(env, 'SELECT * FROM orders WHERE id=? AND user_id=? AND mode=?',
    id, user.id, env.PAYMENT_MODE).first<Order>();
  requireThat(order, 404, '找不到订单');
  orderItem(user.plan, order.sku);
  return order;
}

export async function checkout(env: Env, user: User, input: Input, now: number, provider: PaymentBuilder) {
  const plan = itemsFor(user.plan).find(item => item.sku === input.sku);
  requireThat(plan && typeof input.requestId === 'string'
    && /^[a-zA-Z0-9_-]{16,64}$/.test(input.requestId)
    && Object.keys(input).every(key => key === 'sku' || key === 'requestId'));
  await limit(env, 'orders:' + user.id, 12, minute, now);
  const account = [user.id, env.PAYMENT_MODE];
  const requestId = productKey(plan, input.requestId);
  const id = crypto.randomUUID().replaceAll('-', '');
  // Every retry stays bound to its original order, even after a refund.
  const [, , read] = await env.DB.batch<[SqlRow, SqlRow, Order]>([
    stmt(env, `INSERT INTO orders(id,user_id,mode,request_id,sku,subject,amount_fen,created_at)
      SELECT ?,?,?,?,?,?,?,? WHERE NOT EXISTS (
        SELECT 1 FROM checkout_requests WHERE user_id=? AND mode=? AND request_id=?
      ) AND NOT EXISTS (
        SELECT 1 FROM orders WHERE user_id=? AND mode=? AND sku=? AND status IN ('pending','paid')
      ) ON CONFLICT DO NOTHING`,
      id, ...account, requestId, plan.sku, plan.subject, plan.amount_fen, now,
      ...account, requestId, ...account, plan.sku),
    stmt(env, `INSERT INTO checkout_requests(user_id,mode,request_id,order_id)
      SELECT user_id,mode,?,id FROM orders WHERE user_id=? AND mode=? AND sku=? AND
        (request_id=? OR status IN ('pending','paid')) ORDER BY (request_id=?) DESC LIMIT 1
      ON CONFLICT DO NOTHING`,
      requestId, ...account, plan.sku, requestId, requestId),
    stmt(env, `SELECT orders.* FROM checkout_requests AS r JOIN orders
      ON orders.id=r.order_id AND orders.user_id=r.user_id AND orders.mode=r.mode
      WHERE r.user_id=? AND r.mode=? AND r.request_id=? AND orders.sku=?`,
      ...account, requestId, plan.sku),
  ]);
  const order = read.results[0];
  requireThat(order, 409, '订单已变化，请刷新');
  return paymentFor(env, order, provider, plan);
}

export async function resume(env: Env, user: User, id: string, now: number, provider: PaymentBuilder) {
  await limit(env, 'orders:' + user.id, 12, minute, now);
  const order = await owned(env, user, id);
  return paymentFor(env, order, provider, orderItem(user.plan, order.sku));
}

async function paymentFor(env: Env, order: Order, provider: PaymentBuilder, plan: CatalogItem): Promise<Checkout> {
  const { id, status } = order;
  if (status !== 'pending') return { id, status, payment: null };
  requireThat(plan.pluginId && order.amount_fen === plan.amount_fen
    && order.subject === plan.subject, 409, '订单已变化或商品已下架');
  return { id, status, payment: await provider.buildPayment(env, order) };
}

export async function settle(env: Env, proof: PaymentProof, source: 'notification' | 'query' = 'notification',
  product: Product = patina, now = Date.now()) {
  const { orderId, amountFen, tradeNo, status, paidAt } = proof;
  requireThat(['notification', 'query'].includes(source)
    && typeof orderId === 'string' && /^[a-f0-9]{32}$/.test(orderId)
    && Number.isSafeInteger(amountFen) && amountFen > 0
    && typeof tradeNo === 'string' && /^[\w-]{1,80}$/.test(tradeNo)
    && ['paid', 'pending', 'closed'].includes(status)
    && (status !== 'paid' || (paidAt !== null && Number.isSafeInteger(paidAt) && paidAt > 0)));
  const stored = await stmt(env, 'SELECT sku FROM orders WHERE id=? AND mode=?',
    orderId, env.PAYMENT_MODE).first<{ sku: string }>();
  requireThat(stored, 409, '交易信息与订单不一致');
  const plan = orderItem(product, stored.sku);
  // The first paid notification may correct a provisional payout time,
  // but it cannot reopen a refunded trade or extend the refund window.
  const payment = status === 'paid' ? paidAt : null;
  // Require Alipay payment between order creation and now, allowing a minute
  // of clock skew at either end. Delayed delivery does not reset paid_at.
  const sandboxPayment = env.PAYMENT_MODE === 'sandbox' && payment !== null;
  if (sandboxPayment) requireThat(payment <= now + minute && amountFen === plan.amount_fen, 409);
  const latestCreation = sandboxPayment ? payment + minute : null;
  const provisional = status === 'paid' && source === 'query' ? 1 : 0;
  const confirmed = status === 'paid' && source === 'notification' ? 1 : 0;
  const result = await stmt(env, `UPDATE orders SET
      trade_no=COALESCE(trade_no, ?),
      paid_at=CASE WHEN status='pending' THEN ?
        WHEN status='paid' AND paid_at_from_query=1 AND ? THEN MIN(paid_at, ?)
        ELSE paid_at END,
      paid_at_from_query=CASE WHEN status='pending' THEN ?
        WHEN ? THEN 0 ELSE paid_at_from_query END,
      status=CASE WHEN status='closed' OR ?='closed' THEN 'closed'
        WHEN status='paid' OR ?='paid' THEN 'paid' ELSE 'pending' END
    WHERE id=? AND mode=? AND sku=? AND amount_fen=? AND (trade_no IS NULL OR trade_no=?)
      AND (? IS NULL OR created_at<=?)
    RETURNING status`, tradeNo, payment, confirmed, payment, provisional, confirmed,
    status, status, orderId, env.PAYMENT_MODE, plan.sku, amountFen, tradeNo,
    latestCreation, latestCreation).first<{ status: OrderStatus }>();
  requireThat(result, 409, '交易信息与订单不一致');
  return result.status;
}

export async function reconcile(env: Env, user: User, id: string, now: number, provider: QueryProvider) {
  const order = await owned(env, user, id);
  if (order.status === 'closed') return order.status;
  await limit(env, 'query:' + user.id, 20, minute, now);
  return queryAndSettle(env, order, provider, user.plan, now);
}

export async function queryAndSettle(env: Env, order: QueryOrder, provider: QueryProvider, product: Product, now: number) {
  requireThat(provider.mode === env.PAYMENT_MODE && order.mode === provider.mode, 409);
  const plan = orderItem(product, order.sku);
  const review = order.status === 'paid' && order.mode === 'sandbox'
    && await stmt(env, "SELECT expires_at FROM limits WHERE key='refund:' || ? AND expires_at>?",
      order.id, now).first<{ expires_at: number }>();
  // Leave time for the original request and the gateway's status update.
  if (review && now < review.expires_at - day + minute) return 'refund-pending';
  let proof: PaymentProof | null;
  if (review) {
    requireThat(provider.queryRefund, 503);
    proof = await provider.queryRefund(env, order);
    if (!proof) return 'refund-pending';
  } else {
    proof = await provider.queryPayment(env, order);
  }
  if (!proof) return order.status;
  requireThat(!review || proof.status === 'closed', 409);
  requireThat(proof.orderId === order.id && proof.amountFen === order.amount_fen
    && (order.trade_no === null || proof.tradeNo === order.trade_no), 409);
  return settle(env, proof, 'query', plan, now);
}
