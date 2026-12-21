import assert from 'node:assert/strict';
import type { TestContext } from 'node:test';
import type { checkout, history } from '../src/orders.ts';
import type { Catalog, CatalogItem, Env, OrderStatus } from '../src/types.ts';
import { type database, demo } from '../dev/local.ts';
import { emailIndex } from '../src/privacy.ts';

export type LocalEnv = Omit<Env, 'DB'> & { DB: ReturnType<typeof database> };

const origin = 'http://127.0.0.1:8787';

type Bucket = 'MAIL' | 'AUTH' | 'ORDER' | 'API';
type Limit = (bucket: Bucket, input: { key: string }) => { success: boolean };

export function edgeBindings(limit: Limit = () => ({ success: true })) {
  const bucket = (name: Bucket) => ({ limit: async (input: { key: string }) => limit(name, input) });
  return {
    MAIL_LIMITER: bucket('MAIL'), AUTH_LIMITER: bucket('AUTH'),
    ORDER_LIMITER: bucket('ORDER'), API_LIMITER: bucket('API'),
  };
}

type Profile = { email: string; ownedPlugins: string[]; session?: string; sessionExpiresAt?: number };
type Purchase = Awaited<ReturnType<typeof checkout>>;
type History = { orders: Awaited<ReturnType<typeof history>> };

// The tests send intentionally invalid request bodies. Only the expected response
// depends on the route, the method (body present) and expected status.
export type AccountResult<Path extends string, Input, Status extends number = 200> =
  Status extends 202 ? { pending: true }
  : Status extends 200 ? (
      Path extends 'code' | 'desktop/code' | 'account/email-code' | 'account/delete-code' ? { demoCode: string }
    : Path extends 'register' ? { ok: true; grant?: string }
    : Path extends 'device/exchange' | 'desktop/exchange' | 'desktop/login' ? Profile & { token: string }
    : Path extends 'desktop/browser-ticket' ? { ticket: string }
    : Path extends 'account/email-verify' ? { proof: string }
    : Path extends 'info' ? { plugins: CatalogItem[]; ready: boolean; mode: string }
    : Path extends 'me' | `me?${string}` ? Profile
    : Path extends `service/access?${string}` ? { sku: string; pluginId: string }
    : Path extends 'orders' ? Input extends undefined ? History : Purchase
    : Path extends `orders/${string}/resume` ? Purchase
    : Path extends `orders/${string}/${string}` ? { status: OrderStatus | 'refund-pending' }
    : { ok: true }
  ) : { error: string; token?: never; grant?: never };

export type Client = ReturnType<typeof accountClient>;

export async function responseString(response: Response, field: string) {
  const body: Record<string, unknown> = await response.json();
  const value = body[field];
  assert.ok(typeof value === 'string', `Expected a string for ${field}`);
  return value;
}

export function accountClient(send: (request: Request) => Promise<Response>) {
  return async function call<Path extends string, Input = undefined, Status extends number = 200>(
    path: Path, input?: Input, auth: Record<string, string> = {}, status?: Status, source: string | null = origin,
  ) {
    const headers: Record<string, string> = { ...auth };
    if (input !== undefined) {
      headers['content-type'] = 'application/json';
      if (source) headers.origin = source;
    }
    const result = await send(new Request(origin + '/v1/' + path, {
      method: input === undefined ? 'GET' : 'POST', headers, body: JSON.stringify(input),
    }));
    assert.equal(result.status, status ?? 200, path);
    const data = await result.json() as AccountResult<Path, Input, Status>;
    return { ...data, cookieHeader: result.headers.get('set-cookie') };
  };
}

export function harness(t: TestContext, deliver?: Parameters<typeof demo>[1], plugins?: Catalog) {
  const app = demo(origin, deliver, plugins);
  t.after(() => app.env.DB.close());
  const call = accountClient(app.fetch);
  async function login(email = 'person@example.test') {
    const index = await emailIndex(app.env, email.trim().toLowerCase());
    const known = app.env.DB.prepare('SELECT id FROM users WHERE email_index=?').bind(index).first();
    const purpose = known ? 'login' : 'register';
    const { demoCode } = await call('code', { email, purpose });
    const { cookieHeader } = await call(purpose, { email, code: demoCode, agreed: known ? undefined : true });
    assert.ok(cookieHeader);
    assert.match(cookieHeader, /HttpOnly; SameSite=Lax/);
    const cookie = cookieHeader.split(';')[0];
    const { session } = await call('me', undefined, { cookie });
    assert.ok(session);
    assert.equal(session.length, 43);
    assert.ok(!cookie.includes(session));
    return { cookie, 'x-patina-session': session };
  }
  return { env: app.env, call, login };
}
