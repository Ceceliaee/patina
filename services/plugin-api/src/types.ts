// The Worker uses D1. The development adapter executes the same statements
// synchronously with node:sqlite. All tables in this schema use TEXT or INTEGER.
export type Awaitable<T> = T | Promise<T>;
export type SqlValue = string | number | null;
export type SqlRow = Record<string, SqlValue>;
export type Results<Row> = { results: Row[] };
export type BatchResults<Rows extends SqlRow[]> = { [I in keyof Rows]: Results<Rows[I]> };

export interface Statement {
  bind(...values: SqlValue[]): Statement;
  first<Row extends SqlRow = SqlRow>(): Awaitable<Row | null>;
  all<Row extends SqlRow = SqlRow>(): Awaitable<Results<Row>>;
  run(): Awaitable<unknown>;
}

export interface Database {
  prepare(sql: string): Statement;
  batch<Rows extends SqlRow[] = SqlRow[]>(statements: Statement[]): Awaitable<BatchResults<Rows>>;
}

export interface RateLimiter {
  limit(input: { key: string }): Awaitable<{ success: boolean }>;
}

export interface PrivacyKeys {
  AUTH_SECRET: string;
  EMAIL_ENCRYPTION_KEY?: string;
  EMAIL_INDEX_KEY?: string;
}

export interface AlipaySettings {
  PAYMENT_MODE?: string;
  ALIPAY_APP_ID?: string;
  ALIPAY_SELLER_ID?: string;
  ALIPAY_PRIVATE_KEY?: string;
  ALIPAY_PUBLIC_KEY?: string;
}

export interface MailLimits {
  MAIL_DAILY_LIMIT?: string;
  MAIL_MONTHLY_LIMIT?: string;
}

export interface Env extends PrivacyKeys, AlipaySettings, MailLimits {
  DB: Database;
  PUBLIC_ORIGIN: string;
  PAYMENT_MODE: string;
  LEGACY_ORIGIN?: string;
  MAIL_LIMITER?: RateLimiter;
  AUTH_LIMITER?: RateLimiter;
  ORDER_LIMITER?: RateLimiter;
  API_LIMITER?: RateLimiter;
  TURNSTILE_SITE_KEY?: string;
  TURNSTILE_SECRET_KEY?: string;
  MAIL_FROM?: string;
  RESEND_API_KEY?: string;
  SECURITY_ALERT_TO?: string;
}

export type SignInPurpose = 'login' | 'desktop' | 'register';
export type Purpose = SignInPurpose | 'email-old' | 'email-new' | 'delete';
export type SendMail = (env: Env, email: string, code: string, purpose: Purpose) => Awaitable<void>;
export type Input = Record<string, unknown>;

export type CatalogItem = Readonly<{
  product: string;
  sku: string;
  pluginId: string;
  subject: string;
  amount_fen: number;
}>;
export type Catalog = CatalogItem | readonly CatalogItem[];
export type Plan = Readonly<{ product: string; plugins: readonly CatalogItem[] }>;
export type Product = Plan | CatalogItem;

export type Identity = { id: string; email_index: string; email_ciphertext: string };
export type Session = Identity & { kind: 'browser' | 'desktop'; digest: string };
export type User = Session & { plan: Product };
export type Profile = { id: string; sessionExpiresAt: number; ownedPlugins: string };

export type OrderStatus = 'pending' | 'paid' | 'closed';
export type QueryOrder = {
  id: string;
  sku: string;
  subject: string;
  amount_fen: number;
  created_at: number;
  mode: 'demo' | 'sandbox';
  status: OrderStatus;
  trade_no: string | null;
};
export type Order = QueryOrder & {
  user_id: string;
  request_id: string;
  paid_at: number | null;
  paid_at_from_query: 0 | 1;
};
export type PaidOrder = Order & { status: 'paid'; trade_no: string; paid_at: number };
export type PaymentProof = {
  orderId: string;
  tradeNo: string;
  amountFen: number;
  status: OrderStatus;
  paidAt: number | null;
};
export type Payment = { action: string; fields: Record<string, string> };
export type Checkout = { id: string; sku?: string; status: OrderStatus; payment: Payment | null };
export type HistoryOrder = Pick<Order, 'id' | 'sku' | 'subject' | 'status' | 'amount_fen' | 'created_at' | 'paid_at'> & {
  refundUntil: number | null;
};

export interface Provider {
  mode: 'sandbox' | 'demo';
  ready(env: Env): boolean;
  buildPayment(env: Env, order: Order): Awaitable<Payment | null>;
  queryPayment(env: Env, order: QueryOrder): Awaitable<PaymentProof | null>;
  queryRefundable(env: Env, order: PaidOrder): Awaitable<boolean>;
  refundPayment(env: Env, order: PaidOrder): Awaitable<PaymentProof | null>;
  queryRefund?(env: Env, order: QueryOrder): Awaitable<PaymentProof | null>;
  verifyNotification?(env: Env, params: URLSearchParams): Awaitable<PaymentProof>;
  simulate?(env: Env, user: User, id: string, now: number): Awaitable<OrderStatus>;
}
export type QueryProvider = Pick<Provider, 'mode' | 'ready' | 'queryPayment' | 'queryRefund'>;
