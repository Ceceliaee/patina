import type { AlipaySettings, Awaitable, Input, OrderStatus, PaymentProof } from './types.ts';
import { isObject } from './common.ts';

type Merchant = AlipaySettings & { ALIPAY_APP_ID: string; ALIPAY_SELLER_ID: string };
type Fields = Record<string, string>;
type TradeOrder = { id: string; amount_fen: number; subject?: string; trade_no?: string | null };
type RefundOrder = TradeOrder & { mode: string; status: string };
export type GatewayFetch = (url: string, init: RequestInit & { body: string }) => Awaitable<Response>;

// Vibe Pay web checkout, public-key mode. Only the sandbox gateway is available.
const gateway = 'https://openapi-sandbox.dl.alipaydev.com/gateway.do';
const encoder = new TextEncoder();
const algorithm = { name: 'RSASSA-PKCS1-v1_5', hash: 'SHA-256' };
const maxFen = 10_000_000_000;
const maxResponseBytes = 64 * 1024;

function requireSandbox(env: AlipaySettings): asserts env is Merchant {
  if (env.PAYMENT_MODE !== 'sandbox') throw new Error('Alipay sandbox only');
  for (const id of [env.ALIPAY_APP_ID, env.ALIPAY_SELLER_ID]) {
    if (typeof id !== 'string' || !/^[0-9]{1,32}$/.test(id)) throw new Error('Invalid Alipay configuration');
  }
}

function decodeBase64(value: string) {
  return Uint8Array.from(atob(value), (c) => c.charCodeAt(0));
}

async function importKey(value: string | undefined, usage: 'sign' | 'verify') {
  if (!value) throw new Error('Missing Alipay key');
  const format = usage === 'sign' ? 'pkcs8' : 'spki';
  const der = value.replace(/-----(?:BEGIN|END) (?:PRIVATE|PUBLIC) KEY-----|\s/g, '');
  const key = await crypto.subtle.importKey(format, decodeBase64(der), algorithm, false, [usage]);
  if (!('modulusLength' in key.algorithm) || typeof key.algorithm.modulusLength !== 'number'
      || key.algorithm.modulusLength < 2048) {
    throw new Error('RSA2 requires a 2048-bit key or stronger');
  }
  return key;
}

async function verify(env: AlipaySettings, bytes: Uint8Array<ArrayBuffer>, signature: unknown) {
  if (typeof signature !== 'string' || !/^[A-Za-z0-9+/]+={0,2}$/.test(signature)) {
    throw new Error('Missing or malformed Alipay signature');
  }
  const key = await importKey(env.ALIPAY_PUBLIC_KEY, 'verify');
  if (!await crypto.subtle.verify(algorithm, key, decodeBase64(signature), bytes)) {
    throw new Error('Invalid Alipay signature');
  }
}

function canonical(fields: Fields) {
  return encoder.encode(Object.keys(fields).sort().map((k) => k + '=' + fields[k]).join('&'));
}

function checkOrderId(id: unknown): asserts id is string {
  if (typeof id !== 'string' || !/^[A-Za-z0-9_]{1,64}$/.test(id)) throw new Error('Invalid Alipay order ID');
}

function amountFen(value: unknown) {
  if (typeof value !== 'string' || !/^(0|[1-9][0-9]{0,8})(\.[0-9]{1,2})?$/.test(value)) {
    throw new Error('Invalid Alipay amount');
  }
  const [yuan, fraction = ''] = value.split('.');
  const fen = Number(yuan) * 100 + Number(fraction.padEnd(2, '0'));
  if (fen > maxFen) throw new Error('Alipay amount exceeds limit');
  return fen;
}

function yuan(fen: number) {
  const digits = String(fen).padStart(3, '0');
  return digits.slice(0, -2) + '.' + digits.slice(-2);
}

async function signedFields(env: AlipaySettings, method: string, order: TradeOrder, business: Fields = {}, urls: Fields = {}): Promise<Fields> {
  requireSandbox(env);
  checkOrderId(order.id);
  if (!Number.isSafeInteger(order.amount_fen) || order.amount_fen <= 0 || order.amount_fen > maxFen) {
    throw new Error('Invalid order amount');
  }
  const fields = {
    app_id: env.ALIPAY_APP_ID, method, format: 'JSON', charset: 'utf-8', sign_type: 'RSA2',
    timestamp: new Date(Date.now() + 8 * 3_600_000).toISOString().slice(0, 19).replace('T', ' '),
    version: '1.0', ...urls,
    biz_content: JSON.stringify({ out_trade_no: order.id, ...business }),
  };
  const key = await importKey(env.ALIPAY_PRIVATE_KEY, 'sign');
  const signature = await crypto.subtle.sign(algorithm, key, canonical(fields));
  return { ...fields, sign: btoa(String.fromCharCode(...new Uint8Array(signature))) };
}

export async function buildPayment(env: AlipaySettings & { PUBLIC_ORIGIN: string }, order: TradeOrder & { subject: string }) {
  const origin = new URL(env.PUBLIC_ORIGIN);
  const loopback = ['localhost', '127.0.0.1', '[::1]'].includes(origin.hostname);
  if (origin.origin !== env.PUBLIC_ORIGIN.replace(/\/$/, '') ||
      (origin.protocol !== 'https:' && !(origin.protocol === 'http:' && loopback))) {
    throw new Error('Invalid checkout origin');
  }
  if (typeof order.subject !== 'string' || !order.subject.trim() || order.subject.length > 256 ||
      /[\/=&\x00-\x1f]/.test(order.subject)) throw new Error('Invalid order subject');
  const fields = await signedFields(env, 'alipay.trade.page.pay', order, {
    total_amount: yuan(order.amount_fen),
    subject: order.subject, product_code: 'FAST_INSTANT_TRADE_PAY',
  }, loopback ? {} : {
    notify_url: origin.origin + '/v1/alipay/notify',
    return_url: origin.origin + '/account/services',
  });
  return { action: gateway, fields };
}

function checkMerchant(env: AlipaySettings, data: Input) {
  // Query responses do not normally echo the app or seller. Notifications must provide both.
  for (const key of ['app_id', 'auth_app_id', 'seller_id']) {
    const expected = key === 'seller_id' ? env.ALIPAY_SELLER_ID : env.ALIPAY_APP_ID;
    if (key in data && data[key] !== expected) throw new Error('Alipay merchant mismatch');
  }
}

// Both signed fields use Beijing local time with second precision. Reject calendar
// overflows rather than letting Date normalize them into a later payment time.
function paymentTime(value: unknown) {
  if (typeof value === 'string' && /^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d$/.test(value)) {
    const ms = Date.parse(value.replace(' ', 'T') + '+08:00');
    if (ms > 0 && new Date(ms + 8 * 3_600_000).toISOString().slice(0, 19).replace('T', ' ') === value) {
      return ms;
    }
  }
  throw new Error('Invalid Alipay payment time');
}

function evidence(data: Input, paidTime: unknown): PaymentProof {
  checkOrderId(data.out_trade_no);
  const amount = amountFen(data.total_amount);
  if (!amount || (data.trans_currency !== undefined && data.trans_currency !== 'CNY')) {
    throw new Error('Invalid Alipay order amount or currency');
  }
  if (typeof data.trade_no !== 'string' || !/^[0-9]{1,64}$/.test(data.trade_no)) {
    throw new Error('Invalid Alipay trade number');
  }
  let status: OrderStatus;
  switch (data.trade_status) {
    case 'WAIT_BUYER_PAY': status = 'pending'; break;
    case 'TRADE_CLOSED': status = 'closed'; break;
    case 'TRADE_SUCCESS':
    case 'TRADE_FINISHED': status = data.additional_status ? 'pending' : 'paid'; break;
    default: throw new Error('Unknown Alipay trade status');
  }
  const refund = data.refund_fee === undefined ? 0 : amountFen(data.refund_fee);
  if (refund === amount) status = 'closed';
  else if (refund || (status === 'paid' && (data.gmt_refund || data.out_biz_no))) {
    throw new Error('Ambiguous Alipay refund');
  }
  const paidAt = status === 'paid' ? paymentTime(paidTime) : null;
  return { orderId: data.out_trade_no, tradeNo: data.trade_no, amountFen: amount, status, paidAt };
}

// The caller must bind this evidence to its stored order and process retries idempotently.
export async function verifyNotification(env: AlipaySettings, params: URLSearchParams) {
  requireSandbox(env);
  const fields: Fields = Object.create(null);
  for (const [key, value] of params) {
    if (!/^[A-Za-z0-9_]+$/.test(key) || key in fields) throw new Error('Ambiguous Alipay notification');
    fields[key] = value;
  }
  const { sign, sign_type, ...data } = fields;
  if (sign_type !== 'RSA2') throw new Error('Expected RSA2 notification');
  await verify(env, canonical(data), sign);
  if (data.notify_type !== 'trade_status_sync' || !data.app_id || !data.seller_id) {
    throw new Error('Incomplete Alipay trade notification');
  }
  checkMerchant(env, data);
  return evidence(data, data.gmt_payment);
}

async function verifiedResponse(env: AlipaySettings, method: string, bytes: Uint8Array<ArrayBuffer>) {
  const decoder = new TextDecoder('utf-8', { fatal: true });
  const envelope: unknown = JSON.parse(decoder.decode(bytes));
  if (!isObject(envelope)) throw new Error('Unexpected Alipay response envelope');
  const node = envelope[method.replaceAll('.', '_') + '_response'];
  if (!isObject(node) || Object.keys(envelope).length !== 2) {
    throw new Error('Unexpected Alipay response envelope');
  }
  // In public-key mode the only other member is a base64 signature. Keep the entire
  // response object byte-for-byte, including whitespace, escapes and nested objects.
  const start = bytes.indexOf(0x7b, bytes.indexOf(0x7b) + 1);
  const end = bytes.lastIndexOf(0x7d, bytes.lastIndexOf(0x7d) - 1);
  const raw = bytes.subarray(start, end + 1);
  await verify(env, raw, envelope.sign);
  const data: unknown = JSON.parse(decoder.decode(raw));
  if (!isObject(data)) throw new Error('Unexpected Alipay response');
  return data;
}

// Bound the decoded stream as well as the optional Content-Length. Keep the
// original bytes intact for signature verification.
async function responseBytes(response: Response) {
  if (response.status !== 200 || response.redirected || (response.url && response.url !== gateway)
      || !response.body || Number(response.headers.get('content-length')) > maxResponseBytes) {
    await response.body?.cancel();
    throw new Error('Alipay query failed');
  }
  const reader = response.body.getReader();
  const bytes = new Uint8Array(maxResponseBytes);
  let length = 0;
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) return bytes.subarray(0, length);
      if (length + value.byteLength > maxResponseBytes) {
        await reader.cancel();
        throw new Error('Alipay response too large');
      }
      bytes.set(value, length);
      length += value.byteLength;
    }
  } finally {
    reader.releaseLock();
  }
}

async function gatewayRequest(env: AlipaySettings, method: string, order: TradeOrder, fetcher: GatewayFetch, business?: Fields) {
  const fields = await signedFields(env, method, order, business);
  const response = await fetcher(gateway, {
    method: 'POST', redirect: 'manual', signal: AbortSignal.timeout(8000),
    headers: { 'Content-Type': 'application/x-www-form-urlencoded;charset=UTF-8' },
    body: new URLSearchParams(fields).toString(),
  });
  const data = await verifiedResponse(env, method, await responseBytes(response));
  checkMerchant(env, data);
  return data;
}

async function queryTrade(env: AlipaySettings, order: TradeOrder, fetcher: GatewayFetch) {
  const data = await gatewayRequest(env, 'alipay.trade.query', order, fetcher);
  if (data.code === '40004' && data.sub_code === 'ACQ.TRADE_NOT_EXIST') return null;
  if (data.code !== '10000' || data.sub_code) throw new Error('Alipay query unsuccessful');
  if (data.out_trade_no !== order.id || amountFen(data.total_amount) !== order.amount_fen ||
      (order.trade_no && data.trade_no !== order.trade_no) ||
      (data.subject !== undefined && data.subject !== order.subject)) {
    throw new Error('Alipay order mismatch');
  }
  if (data.trade_status === 'WAIT_BUYER_PAY' && !data.trade_no) return null;
  const proof = evidence(data, data.send_pay_date);
  const refundable = proof.status === 'paid' && data.trade_status === 'TRADE_SUCCESS'
    && !data.refund_status && data.refund_amount === undefined;
  return { proof, refundable };
}

export async function queryPayment(env: AlipaySettings, order: TradeOrder, fetcher: GatewayFetch = fetch) {
  return (await queryTrade(env, order, fetcher))?.proof ?? null;
}

function paidSandboxOrder(order: RefundOrder): order is RefundOrder & { trade_no: string } {
  return order.mode === 'sandbox' && order.status === 'paid' &&
    typeof order.trade_no === 'string' && /^[0-9]{1,64}$/.test(order.trade_no);
}

export async function queryRefundable(env: AlipaySettings, order: RefundOrder, fetcher: GatewayFetch = fetch) {
  if (!paidSandboxOrder(order)) return false;
  try {
    return (await queryTrade(env, order, fetcher))?.refundable === true;
  } catch {
    throw new Error('Alipay refund eligibility unconfirmed');
  }
}

function refundReference(order: RefundOrder) {
  const requestNo = 'refund_' + order.id;
  if (!paidSandboxOrder(order) || requestNo.length > 64) throw new Error('Invalid refund order');
  return { trade_no: order.trade_no, out_request_no: requestNo };
}

function checkRefundFields(data: Input, order: RefundOrder, reference: ReturnType<typeof refundReference>) {
  const expected = { ...reference, out_trade_no: order.id, trans_currency: 'CNY', refund_currency: 'CNY' };
  for (const [key, value] of Object.entries(expected)) {
    if (key in data && data[key] !== value) throw new Error('Inconsistent refund receipt');
  }
  for (const key of ['refund_fee', 'refund_amount', 'total_amount']) {
    if (key in data && amountFen(data[key]) !== order.amount_fen) throw new Error('Inconsistent refund amount');
  }
}

function closedRefund(order: RefundOrder, tradeNo: string): PaymentProof {
  return { orderId: order.id, amountFen: order.amount_fen, tradeNo, status: 'closed', paidAt: null };
}

// The caller checks ownership, the refund window and trade eligibility first.
// Never retry here. A later explicit retry must use the same request number.
export async function refundPayment(env: AlipaySettings, order: RefundOrder, fetcher: GatewayFetch = fetch) {
  try {
    const reference = refundReference(order);
    const data = await gatewayRequest(env, 'alipay.trade.refund', order, fetcher, {
      ...reference, refund_amount: yuan(order.amount_fen),
    });
    checkRefundFields(data, order, reference);
    // code=10000 only acknowledges the request. A missing or negative
    // fund_change requires separate confirmation, even for an idempotent retry.
    if (data.code !== '10000' || data.sub_code || data.fund_change !== 'Y'
        || !data.out_trade_no || !data.trade_no || !data.refund_fee) {
      throw new Error('Inconsistent refund receipt');
    }
    return closedRefund(order, reference.trade_no);
  } catch {
    throw new Error('Alipay refund unconfirmed');
  }
}

// Query the original request without sending another refund. A successful
// gateway response alone does not establish that the refund succeeded.
export async function queryRefund(env: AlipaySettings, order: RefundOrder, fetcher: GatewayFetch = fetch) {
  try {
    const reference = refundReference(order);
    const data = await gatewayRequest(env, 'alipay.trade.fastpay.refund.query', order, fetcher, reference);
    checkRefundFields(data, order, reference);
    if (data.code === '40004' && data.sub_code === 'ACQ.TRADE_NOT_EXIST' && !data.refund_status) return null;
    if (data.code !== '10000' || data.sub_code) throw new Error('Refund query failed');
    if (data.refund_status !== 'REFUND_SUCCESS') return null;
    if (!data.out_trade_no || !data.trade_no || !data.out_request_no || !data.total_amount || !data.refund_amount) {
      throw new Error('Incomplete refund receipt');
    }
    return closedRefund(order, reference.trade_no);
  } catch {
    throw new Error('Alipay refund query unconfirmed');
  }
}
