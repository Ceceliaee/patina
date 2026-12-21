import type { Env } from './types.ts';
import { body, HttpError, json, mac, requireThat } from './common.ts';

// Each namespace has a separate burst budget. Do not partition by URL, order
// ID or hostname. Migrating the desktop host must not double its allowance.
const mailRoutes = new Set(['POST /v1/code', 'POST /v1/desktop/code',
  'POST /v1/account/email-code', 'POST /v1/account/delete-code']);
const authRoutes = new Set(['POST /v1/login', 'POST /v1/register', 'POST /v1/desktop/login',
  'POST /v1/desktop/browser-ticket', 'POST /v1/desktop/exchange', 'POST /v1/browser/exchange',
  'POST /v1/account/email-verify', 'POST /v1/account/email', 'POST /v1/account/delete']);

export async function guardRequest(env: Env, request: Request, route: string) {
  const callback = route === 'POST /v1/alipay/notify';
  let binding = env.API_LIMITER;
  if (mailRoutes.has(route)) binding = env.MAIL_LIMITER;
  else if (authRoutes.has(route)) binding = env.AUTH_LIMITER;
  else if (route.startsWith('POST /v1/orders')) binding = env.ORDER_LIMITER;

  const ip = await mac(env, 'ip:' + (request.headers.get('cf-connecting-ip') ?? 'localhost'));
  requireThat(binding, 503, '服务暂时不可用');
  const result = await binding.limit({ key: (callback ? 'notify:' : 'api:') + ip });
  requireThat(typeof result?.success === 'boolean', 503, '服务暂时不可用');
  requireThat(result.success, 429, '操作太频繁，请稍后再试');
  return ip;
}

// Only the browser code form can display a challenge. Native login, deep
// links, account management and the payment provider never receive HTML.
export async function challenge(env: Env, attempts: number, token: unknown) {
  const sitekey = env.TURNSTILE_SITE_KEY;
  const secret = env.TURNSTILE_SECRET_KEY;
  if (sitekey === undefined && secret === undefined) {
    requireThat(token === undefined);
    return;
  }
  const unavailable = '安全验证暂时不可用，请稍后再试';
  requireThat(typeof sitekey === 'string' && /^[A-Za-z0-9_-]{1,100}$/.test(sitekey)
    && typeof secret === 'string' && secret.trim().length > 0, 503, unavailable);
  if (token === undefined) {
    if (attempts <= 3) return;
    return json({ error: '请先完成安全验证', turnstileSiteKey: sitekey }, 403);
  }
  requireThat(typeof token === 'string' && token.length > 0 && token.length <= 2048, 400);
  let proof;
  try {
    const response = await fetch('https://challenges.cloudflare.com/turnstile/v0/siteverify', {
      method: 'POST', body: new URLSearchParams({ secret, response: token }),
      redirect: 'manual', signal: AbortSignal.timeout(5000),
    });
    requireThat(response.ok);
    proof = await body(response);
  } catch {
    throw new HttpError(503, unavailable);
  }
  requireThat(proof.success === true && proof.hostname === new URL(env.PUBLIC_ORIGIN).hostname
    && proof.action === 'patina_code', 403, '安全验证未通过，请重新获取验证码');
}
