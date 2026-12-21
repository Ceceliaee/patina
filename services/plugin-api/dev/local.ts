import type { BatchResults, Catalog, Provider, Purpose, SqlRow, SqlValue, Statement } from '../src/types.ts';
// The local harness is not imported by the deployed Worker.
import { readFileSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import { handler } from '../src/api.ts';
import { random } from '../src/common.ts';
import { owned, settle } from '../src/orders.ts';

export function database({ sandbox = true } = {}) {
  const sqlite = new DatabaseSync(':memory:');
  sqlite.exec(readFileSync(new URL('../migrations/0001_accounts.sql', import.meta.url), 'utf8'));
  if (sandbox) sqlite.exec(readFileSync(new URL('../migrations/0002_sandbox.sql', import.meta.url), 'utf8'));
  return wrapDatabase(sqlite);
}

export function wrapDatabase(sqlite: DatabaseSync) {
  return {
    prepare(sql: string) {
      let args: SqlValue[] = [];
      return {
        bind(...values: SqlValue[]) { args = values; return this; },
        first<Row extends SqlRow = SqlRow>() { return (sqlite.prepare(sql).get(...args) as Row | undefined) ?? null; },
        run() { return sqlite.prepare(sql).run(...args); },
        all<Row extends SqlRow = SqlRow>() { return { results: sqlite.prepare(sql).all(...args) as Row[] }; },
      };
    },
    batch<Rows extends SqlRow[] = SqlRow[]>(statements: Statement[]) {
      sqlite.exec('BEGIN');
      try {
        const rows = statements.map(q => {
          const result = q.all();
          if (result instanceof Promise) throw new Error('Expected a local SQLite statement');
          return result;
        });
        sqlite.exec('COMMIT');
        return rows as BatchResults<Rows>;
      } catch (error) {
        sqlite.exec('ROLLBACK');
        throw error;
      }
    },
    close() { sqlite.close(); },
  };
}

export function ephemeralKeys() {
  return { AUTH_SECRET: random(), EMAIL_ENCRYPTION_KEY: random(), EMAIL_INDEX_KEY: random() };
}

export const demoProvider: Provider = {
  mode: 'demo', ready: () => true,
  buildPayment: () => null, queryPayment: () => null,
  queryRefundable: () => true,
  refundPayment: (_env, order) => ({ orderId: order.id, amountFen: order.amount_fen,
    tradeNo: order.trade_no, status: 'closed', paidAt: null }),
  async simulate(env, user, id, now) {
    const order = await owned(env, user, id);
    return settle(env, {
      tradeNo: 'demo_' + id, amountFen: order.amount_fen, orderId: id, status: 'paid', paidAt: now,
    }, 'notification', user.plan, now);
  },
};

type Deliver = (email: string, code: string, purpose: Purpose) => void;

export function demo(origin: string, deliver: Deliver = () => {}, plugins?: Catalog) {
  const env = { PUBLIC_ORIGIN: origin, DB: database({ sandbox: false }), ...ephemeralKeys(), PAYMENT_MODE: 'demo' };
  async function localFetch(request: Request) {
    let demoCode: string | undefined;
    const response = await handler(demoProvider, (_env, email, code, purpose) => {
      demoCode = code;
      return deliver(email, code, purpose);
    }, plugins)(request, env);
    if (!demoCode || !response.ok) return response;
    return Response.json({ demoCode }, { headers: { 'Cache-Control': 'no-store' } });
  }
  return { env, fetch: localFetch };
}
