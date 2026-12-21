import type { Env, Input, Product, SqlValue } from './types.ts';

export const minute = 60_000;
export const day = 24 * 60 * minute;
export const plan = Object.freeze({
  product: 'patina', sku: 'plugin:example.counter', pluginId: 'example.counter', subject: 'Counter 测试插件', amount_fen: 1,
});

// Unprefixed device and checkout keys belong to Patina.
// Client identifiers are base64url or UUIDs, so they cannot contain a colon.
export function productKey({ product }: Product, key: string) {
  return product === plan.product ? key : product + ':' + key;
}

export class HttpError extends Error {
  readonly status: number;

  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

export function requireThat(ok: unknown, status = 400, message = '请求无效'): asserts ok {
  if (!ok) throw new HttpError(status, message);
}

export function json(data: unknown, status = 200, headers: Record<string, string> = {}) {
  return Response.json(data, { status, headers: {
    'Cache-Control': 'no-store',
    'X-Content-Type-Options': 'nosniff',
    ...headers,
  } });
}

export function stmt(env: Pick<Env, 'DB'>, sql: string, ...args: SqlValue[]) {
  const statement = env.DB.prepare(sql);
  return args.length ? statement.bind(...args) : statement;
}

export function isObject(value: unknown): value is Input {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

const maxBytes = 16 * 1024;

export function checkSize(request: Request) {
  const encoding = request.headers.get('content-encoding');
  requireThat(encoding === null || encoding.toLowerCase() === 'identity', 415);
  const length = request.headers.get('content-length');
  if (length !== null) {
    requireThat(/^\d+$/.test(length));
    requireThat(Number(length) <= maxBytes, 413, '请求过大');
  }
}

export function body(request: Request | Response): Promise<Input>;
export function body(request: Request, type: 'application/x-www-form-urlencoded'): Promise<URLSearchParams>;
export async function body(request: Request | Response, type = 'application/json') {
  requireThat(request.headers.get('content-type')?.split(';')[0].trim().toLowerCase() === type, 415);
  const reader = request.body?.getReader();
  requireThat(reader);
  const bytes = new Uint8Array(maxBytes);
  let length = 0;
  while (true) {
    const { done, value } = await reader.read();
    if (done) break;
    if (length + value.length > bytes.length) {
      await reader.cancel();
      throw new HttpError(413, '请求过大');
    }
    bytes.set(value, length);
    length += value.length;
  }
  try {
    const text = new TextDecoder('utf-8', { fatal: true }).decode(bytes.subarray(0, length));
    if (type !== 'application/json') return new URLSearchParams(text);
    const data: unknown = JSON.parse(text);
    requireThat(isObject(data));
    return data;
  } catch {
    throw new HttpError(400, '请求格式有误');
  }
}

export const encode = (data: ArrayBuffer | Uint8Array) => btoa(String.fromCharCode(...new Uint8Array(data)))
  .replaceAll('+', '-').replaceAll('/', '_').replaceAll('=', '');
export const random = () => encode(crypto.getRandomValues(new Uint8Array(32)));
const utf8 = (value: string) => new TextEncoder().encode(value);
export const digest = async (value: string) => encode(await crypto.subtle.digest('SHA-256', utf8(value)));
export const isSecret = (value: unknown): value is string => typeof value === 'string' && /^[A-Za-z0-9_-]{43}$/.test(value);

// Keep one-time grants in the approvals table so logout-all, account
// deletion and scheduled cleanup cover both directions of the handoff.
export async function registrationKey(plan: Product, challenge: unknown, grant: unknown) {
  requireThat(isSecret(challenge) && isSecret(grant));
  return '!register:' + productKey(plan, await digest(challenge + ':' + grant));
}

export async function mac(env: Env, input: string) {
  const key = await crypto.subtle.importKey('raw', utf8(env.AUTH_SECRET),
    { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']);
  return encode(await crypto.subtle.sign('HMAC', key, utf8(input)));
}

export async function limit(env: Env, key: string, count: number, span: number, now: number) {
  const row = await stmt(env, `INSERT INTO limits(key, expires_at, hits) VALUES(?, ?, 1)
    ON CONFLICT(key) DO UPDATE SET
      hits=CASE WHEN limits.expires_at <= ? THEN 1 ELSE limits.hits+1 END,
      expires_at=CASE WHEN limits.expires_at <= ? THEN excluded.expires_at ELSE limits.expires_at END
    WHERE limits.expires_at <= ? OR limits.hits < ? RETURNING hits`,
    key, now + span, now, now, now, count).first<{ hits: number }>();
  requireThat(row, 429, '操作太频繁，请稍后再试');
  return row.hits;
}
