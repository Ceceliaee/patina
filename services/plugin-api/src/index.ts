import type { Env, Provider, Purpose } from './types.ts';
import { handler, cleanup } from './api.ts';
import { buildPayment, queryPayment, queryRefund, queryRefundable, refundPayment, verifyNotification } from './alipay.ts';
import { json } from './common.ts';
import { checkEnvironment } from './database.ts';
import { reconcilePending } from './reconciliation.ts';
import { recordFailure, sendSummary } from './signals.ts';

const sandbox: Provider = {
  mode: 'sandbox', buildPayment, queryPayment, queryRefund, queryRefundable, refundPayment, verifyNotification,
  ready: env => Boolean(env.ALIPAY_APP_ID && env.ALIPAY_SELLER_ID && env.ALIPAY_PRIVATE_KEY && env.ALIPAY_PUBLIC_KEY),
};

async function sendMail(env: Env, email: string, code: string, purpose: Purpose) {
  const action = {
    register: 'Patina 账户注册',
    login: 'Patina 账户登录',
    desktop: 'Patina 桌面端登录',
    'email-old': 'Patina 账户更换邮箱',
    'email-new': 'Patina 账户绑定新邮箱',
    delete: 'Patina 账户注销',
  }[purpose];
  const warning = purpose === 'delete'
    ? '注销将永久删除 Patina 账户及沙箱订单，剩余权益将立即失效，无法恢复。' : '';
  return deliver(env, email, action + '验证码',
    `${warning}${action}验证码为 ${code}，5 分钟内有效。请勿转发。如非本人操作，请忽略此邮件。`);
}

async function deliver(env: Env, email: string, subject: string, text: string) {
  if (!env.RESEND_API_KEY || !env.MAIL_FROM) throw new Error('Email is not configured');
  const response = await fetch('https://api.resend.com/emails', {
    method: 'POST',
    redirect: 'manual',
    signal: AbortSignal.timeout(8000),
    headers: { Authorization: 'Bearer ' + env.RESEND_API_KEY, 'Content-Type': 'application/json' },
    body: JSON.stringify({ from: env.MAIL_FROM, to: [email], subject, text }),
  });
  if (!response.ok) throw new Error('Email delivery failed');
}

const api = handler(sandbox, sendMail);
// Older native clients intentionally reject redirects. Never forward browser
// sessions or accept web sign-ins at the retiring origin.
const desktopRoutes = new Set([
  'POST /v1/desktop/code', 'POST /v1/desktop/login', 'POST /v1/desktop/exchange',
  'POST /v1/desktop/browser-ticket', 'GET /v1/me', 'POST /v1/logout',
]);

function fetchAccount(request: Request, env: Env) {
  const { origin, pathname, protocol } = new URL(request.url);
  const legacy = protocol === 'https:' && origin === env.LEGACY_ORIGIN;
  if (pathname === '/' && ['GET', 'HEAD'].includes(request.method)
    && (origin === env.PUBLIC_ORIGIN || legacy)) {
    // Temporary landing until the Patina homepage ships. The browser retains
    // desktop handoff fragments on this redirect. Drop unsigned query data.
    return new Response(null, { status: 302, headers: {
      Location: env.PUBLIC_ORIGIN + '/account', 'Cache-Control': 'no-store', 'Referrer-Policy': 'no-referrer',
    } });
  }
  if (!pathname.startsWith('/v1/')) return new Response('Not Found', { status: 404 });
  if (!legacy) return api(request, env);
  const route = request.method + ' ' + pathname;
  if (route !== 'POST /v1/alipay/notify' && (!desktopRoutes.has(route)
    || request.headers.has('origin') || request.headers.has('cookie'))) {
    return json({ error: '请前往 Patina 账户中心' }, 410);
  }
  return api(new Request(env.PUBLIC_ORIGIN + pathname, request), env);
}

async function scheduled(event: { cron?: string }, env: Env) {
  const now = Date.now();
  if (event.cron !== '*/10 * * * *') return cleanup(env, now);
  try {
    const counts = await reconcilePending(env, sandbox, now);
    if (counts.failed) await recordFailure(env, 'scheduled', 503, now);
    if (env.SECURITY_ALERT_TO) {
      await checkEnvironment(env, 'sandbox', env.PUBLIC_ORIGIN);
      await sendSummary(env, now, deliver);
    }
  } catch {
    throw new Error('Plugin sandbox maintenance failed');
  }
}

export default { fetch: fetchAccount, scheduled };
