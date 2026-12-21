import type { Env, Input, Product, User } from './types.ts';
import { authenticate, cookie, redeemApproval } from './accounts.ts';
import { day, digest, HttpError, isSecret, json, limit, mac, minute, productKey, random, registrationKey,
  requireThat, stmt } from './common.ts';

export async function exchangeRegistration(env: Env, data: Input, ip: string, now: number, plan: Product) {
  await limit(env, 'registration:' + ip, 30, 10 * minute, now);
  requireThat(Object.keys(data).length === 2 && isSecret(data.verifier) && isSecret(data.code));
  // A link copied to another computer cannot complete a sign-in. Redemption
  // requires both the private verifier and the grant delivered over loopback.
  const key = await registrationKey(plan, await digest(data.verifier), data.code);
  const session = await redeemApproval(env, key, plan);
  requireThat(session, 410, '注册授权已失效，请在 Patina 中登录。');
  return json(session);
}

async function ticketPrefix(plan: Product, ticket: string) {
  return '!web:' + productKey(plan, await digest(ticket)) + ':';
}

export async function issueBrowserTicket(env: Env, user: User, now: number) {
  requireThat(user.kind === 'desktop', 403);
  await limit(env, 'browser:' + await mac(env, 'browser-limit:' + user.id), 12, minute, now);
  const ticket = random();
  const prefix = await ticketPrefix(user.plan, ticket);
  const at = Date.now();
  const issued = await stmt(env, `INSERT INTO approvals(challenge,user_id,expires_at)
    SELECT ? || digest,user_id,MIN(?,expires_at) FROM sessions
    WHERE digest=? AND kind='desktop' AND expires_at>? RETURNING expires_at`,
    prefix, at + minute, user.digest, at).first();
  requireThat(issued, 401, '请重新登录 Patina');
  return json({ ticket });
}

export async function exchangeBrowser(env: Env, request: Request, data: Input, ip: string, now: number, plan: Product) {
  await limit(env, 'redeem-web:' + ip, 30, minute, now);
  requireThat(isSecret(data.ticket) && Object.keys(data).every(k => k === 'ticket' || k === 'switchAccount')
    && (data.switchAccount === undefined || data.switchAccount === true));
  const prefix = await ticketPrefix(plan, data.ticket);
  const expired = '此链接已失效，请重新点击 Patina 中的「管理」。';
  // Prefix contains only a fixed namespace, product name and base64url digest.
  const grant = await stmt(env, `SELECT challenge,user_id FROM approvals
    WHERE challenge GLOB ? AND consumed=0 AND expires_at>?`, prefix + '*', now).first<{ challenge: string; user_id: string }>();
  requireThat(grant, 410, expired);
  let existing;
  if (request.headers.has('cookie')) {
    try {
      existing = await authenticate(env, request, now, plan);
    } catch (error) {
      if (!(error instanceof HttpError && error.status === 401)) throw error;
    }
  }
  requireThat(!existing || existing.id === grant.user_id || data.switchAccount === true, 409,
    '浏览器已登录其他账户，是否切换至 Patina 当前账户？');
  const token = random();
  const session = await digest(token);
  const at = Date.now();
  // Check both sessions in the transaction. A cookie that was rotated
  // or signed out while the exchange was pending cannot be replaced again.
  const [created] = await env.DB.batch([
    stmt(env, `INSERT INTO sessions(digest,user_id,kind,expires_at)
      SELECT ?,a.user_id,'browser',? FROM approvals a JOIN sessions s ON s.user_id=a.user_id
      WHERE a.challenge=? AND a.consumed=0 AND a.expires_at>?
        AND s.digest=? AND s.kind='desktop' AND s.expires_at>?
        AND (? IS NULL OR EXISTS (SELECT 1 FROM sessions
          WHERE digest=? AND user_id=? AND kind='browser' AND expires_at>?)) RETURNING kind`,
      session, at + 7 * day, grant.challenge, at, grant.challenge.slice(prefix.length), at,
      existing?.digest ?? null, existing?.digest ?? null, existing?.id ?? null, at),
    stmt(env, 'DELETE FROM approvals WHERE challenge=?', grant.challenge),
    stmt(env, `DELETE FROM sessions WHERE digest=? AND kind='browser'
      AND EXISTS(SELECT 1 FROM sessions WHERE digest=?)`, existing?.digest ?? '', session),
  ]);
  requireThat(created.results.length === 1, 410, expired);
  return json({ ok: true }, 200, { 'Set-Cookie': cookie(env, token, 7 * day / 1000) });
}
