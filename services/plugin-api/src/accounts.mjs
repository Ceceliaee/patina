import { day, digest, isSecret, json, limit, mac, minute, productKey, random, registrationKey,
  requireThat, stmt } from './common.mjs';
import { claimCode, codeProof, issueCode } from './codes.mjs';
import { decryptEmail, emailIndex, encryptEmail } from './privacy.mjs';
import { challenge } from './protection.mjs';
import { sessionProfile } from './orders.mjs';

const cookieName = env => env.PAYMENT_MODE === 'demo' ? 'patina_local' : '__Host-patina';
export const cookie = (env, value, seconds) => `${cookieName(env)}=${value}; Max-Age=${seconds}; Path=/; HttpOnly; SameSite=Lax${env.PAYMENT_MODE === 'demo' ? '' : '; Secure'}`;

export function address(input) {
  const email = typeof input === 'string' ? input.trim().toLowerCase() : '';
  requireThat(email.length <= 254 && /^[a-z0-9._+-]{1,64}@[a-z0-9.-]+\.[a-z]{2,63}$/.test(email),
    400, '请输入有效邮箱');
  return email;
}

export function accountEmail(env, user) {
  return decryptEmail(env, user.email_ciphertext, user.id, user.email_index);
}

export async function requestCode(env, emailInput, ip, now, sendMail, purpose = 'login', plan, turnstileToken) {
  requireThat(['register', 'login', 'desktop'].includes(purpose));
  const email = address(emailInput);
  const attempts = await limit(env, 'send-ip:' + ip, 10, 10 * minute, now);
  if (purpose !== 'desktop') {
    const prompt = await challenge(env, attempts, turnstileToken);
    if (prompt) return prompt;
  }
  return issueCode(env, email, await emailIndex(env, email), now, sendMail, purpose, plan.product);
}

async function attempt(env, data, ip, now, purpose, plan) {
  await limit(env, 'login:' + ip, 30, 10 * minute, now);
  const email = address(data.email);
  const index = await emailIndex(env, email);
  const proof = await codeProof(env, purpose, index, plan.product, data.code);
  const claim = random(), token = random();
  const key = await digest(token);
  const session = purpose === 'desktop' ? productKey(plan, key) : key;
  return { email, index, proof, claim, token, session };
}

function consumeCode(env, index, claim) {
  return stmt(env, "DELETE FROM login_codes WHERE email_index=? AND purpose='login' AND proof=?", index, claim);
}

function signedIn(env, token, grant) {
  return json({ ok: true, grant }, 200, { 'Set-Cookie': cookie(env, token, 7 * day / 1000) });
}

export async function register(env, data, ip, now, plan) {
  requireThat(data.agreed === true, 400, '请阅读并同意用户协议和隐私政策');
  const linked = data.challenge !== undefined;
  requireThat(!linked || isSecret(data.challenge));
  requireThat(Object.keys(data).length === (linked ? 4 : 3));
  const { email, index, proof, claim, token, session } = await attempt(env, data, ip, now, 'register', plan);
  const id = random();
  const ciphertext = await encryptEmail(env, email, id, index);
  const grant = linked ? random() : undefined;
  const key = linked ? await registrationKey(plan, data.challenge, grant) : null;
  const at = Date.now();
  // Only the freshly generated ID can get a session or desktop approval.
  // A concurrent registration for this address cannot sign us in as its owner.
  const [otp, created] = await env.DB.batch([
    claimCode(env, index, proof, claim, at),
    stmt(env, `INSERT INTO users(id,email_index,email_ciphertext,created_at)
      SELECT ?,?,?,? FROM login_codes WHERE email_index=? AND purpose='login' AND proof=?
      ON CONFLICT(email_index) DO NOTHING RETURNING id`, id, index, ciphertext, at, index, claim),
    stmt(env, `INSERT INTO sessions(digest,user_id,kind,expires_at)
      SELECT ?,id,'browser',? FROM users WHERE id=?`, session, at + 7 * day, id),
    ...(linked ? [stmt(env, `INSERT INTO approvals(challenge,user_id,expires_at)
      SELECT ?,user_id,? FROM sessions WHERE digest=?`, key, at + 2 * minute, session)] : []),
    consumeCode(env, index, claim),
  ]);
  requireThat(otp.results[0]?.proof === claim, 400, '验证码错误或已过期');
  requireThat(created.results.length === 1, 409, '邮箱已注册，请直接登录');
  return signedIn(env, token, grant);
}

export function login(env, data, ip, now, plan) {
  return signIn(env, data, ip, now, plan, 'login');
}

export function desktopLogin(env, data, ip, now, plan) {
  return signIn(env, data, ip, now, plan, 'desktop');
}

async function signIn(env, data, ip, now, plan, purpose) {
  requireThat(Object.keys(data).length === 2);
  const { email, index, proof, claim, token, session } = await attempt(env, data, ip, now, purpose, plan);
  const desktop = purpose === 'desktop';
  // Authenticate stored identity before issuing credentials. Only look up the
  // encrypted address for a live matching OTP. Recheck both in the transaction.
  const owner = await stmt(env, `SELECT users.id, users.email_index, users.email_ciphertext
    FROM users JOIN login_codes USING(email_index)
    WHERE email_index=? AND purpose='login' AND proof=? AND expires_at>? AND attempts<5`,
    index, proof, Date.now()).first();
  if (owner) requireThat(await accountEmail(env, owner) === email, 503);
  const at = Date.now();
  const [otp, linked, , profile] = await env.DB.batch([
    claimCode(env, index, proof, claim, at),
    stmt(env, `INSERT INTO sessions(digest,user_id,kind,expires_at)
      SELECT ?,users.id,?,? FROM users JOIN login_codes USING(email_index)
      WHERE email_index=? AND purpose='login' AND proof=? AND users.id=? AND users.email_ciphertext=?
      RETURNING kind`, session, desktop ? 'desktop' : 'browser', at + (desktop ? 30 : 7) * day,
      index, claim, owner?.id ?? null, owner?.email_ciphertext ?? null),
    consumeCode(env, index, claim),
    ...(desktop ? [sessionProfile(env, session, plan)] : []),
  ]);
  requireThat(otp.results[0]?.proof === claim, 400, '验证码错误或已过期');
  requireThat(linked.results.length === 1, 404, '此邮箱尚未注册，请先注册');
  if (!desktop) return signedIn(env, token);
  return json(desktopProfile(token, email, profile.results[0]));
}

function desktopProfile(token, email, profile) {
  return { token, email, ownedPlugins: JSON.parse(profile.ownedPlugins), sessionExpiresAt: profile.sessionExpiresAt };
}

function emailVerification(env, user, proof) {
  requireThat(isSecret(proof));
  return mac(env, `email-change:${user.id}:${user.email_index}:${user.digest}:${proof}`);
}

async function targetEmail(env, user, data) {
  const email = address(data.email);
  const index = await emailIndex(env, email);
  requireThat(index !== user.email_index, 400, '新邮箱与原邮箱相同');
  return { email, index, verified: await emailVerification(env, user, data.proof) };
}

export async function requestEmailCode(env, user, data, now, sendMail) {
  if (!Object.keys(data).length) {
    return issueCode(env, await accountEmail(env, user), user.email_index, now, sendMail,
      'email-old', user.digest, user);
  }
  requireThat(Object.keys(data).length === 2);
  const { email, index, verified } = await targetEmail(env, user, data);
  await limit(env, 'email-change:' + await mac(env, 'email-limit:' + user.id), 5, 10 * minute, now);
  return issueCode(env, email, index, now, sendMail, 'email-new', verified, user, verified);
}

export async function verifyEmail(env, user, data) {
  requireThat(Object.keys(data).length === 1);
  const otp = await codeProof(env, 'email-old', user.email_index, user.digest, data.code);
  const proof = random();
  const verified = await emailVerification(env, user, proof);
  const saved = await claimCode(env, user.email_index, otp, verified, Date.now(), user).first();
  requireThat(saved?.proof === verified, 400, '原邮箱验证码错误或已过期');
  return json({ proof });
}

export async function changeEmail(env, user, data) {
  requireThat(Object.keys(data).length === 3);
  const { email, index, verified } = await targetEmail(env, user, data);
  const otp = await codeProof(env, 'email-new', index, verified, data.code);
  const ciphertext = await encryptEmail(env, email, user.id, index);
  const claim = random();
  // Only this exact successful change can clear the old and new challenges.
  // Keep the immutable user id and all its sessions, orders and entitlements.
  const applied = 'EXISTS (SELECT 1 FROM users WHERE id=? AND email_index=? AND email_ciphertext=?)';
  const identity = [user.id, index, ciphertext];
  const [attempt, updated] = await env.DB.batch([
    claimCode(env, user.email_index, otp, claim, Date.now(), user, verified),
    stmt(env, `UPDATE users SET email_index=?,email_ciphertext=?
      WHERE id=? AND email_index=? AND NOT EXISTS (SELECT 1 FROM users WHERE email_index=?)
        AND EXISTS (SELECT 1 FROM login_codes WHERE email_index=? AND purpose='login' AND proof=?)
      RETURNING id`, index, ciphertext, user.id, user.email_index, index, user.email_index, claim),
    consumeCode(env, user.email_index, claim),
    stmt(env, `DELETE FROM approvals WHERE user_id=? AND ${applied}`, user.id, ...identity),
    stmt(env, `DELETE FROM login_codes WHERE email_index IN (?,?) AND ${applied}`,
      user.email_index, index, ...identity),
    stmt(env, `DELETE FROM limits WHERE key IN ('send:'||?, 'delete:'||?, 'hour:'||?) AND ${applied}`,
      user.email_index, user.email_index, user.email_index, ...identity),
  ]);
  requireThat(attempt.results[0]?.proof === claim, 400, '验证码错误或已过期，请重新验证');
  requireThat(updated.results.length === 1, 409, '新邮箱已被其他账户使用');
  return json({ ok: true });
}

export async function requestDeletionCode(env, user, now, sendMail) {
  return issueCode(env, await accountEmail(env, user), user.email_index, now, sendMail, 'delete', user.digest, user);
}

export async function deleteAccount(env, user, data) {
  requireThat(typeof data.code === 'string' && /^\d{6}$/.test(data.code) && Object.keys(data).length === 1);
  const proof = await codeProof(env, 'delete', user.email_index, user.digest, data.code);
  const now = Date.now();
  // The BEFORE DELETE trigger removes all dependent rows in this transaction.
  // Both the session and the one-time proof must still be valid at deletion.
  const [deleted] = await env.DB.batch([
    stmt(env, `DELETE FROM users WHERE id=? AND email_index=?
      AND EXISTS (SELECT 1 FROM sessions WHERE user_id=users.id AND digest=? AND kind='browser' AND expires_at>?)
      AND EXISTS (SELECT 1 FROM login_codes WHERE email_index=users.email_index AND purpose='delete'
        AND proof=? AND expires_at>? AND attempts<5) RETURNING id`,
      user.id, user.email_index, user.digest, now, proof, now),
    stmt(env, `UPDATE login_codes SET attempts=attempts+1
      WHERE email_index=? AND purpose='delete' AND attempts<5 AND expires_at>?`, user.email_index, now),
  ]);
  requireThat(deleted.results.length === 1, 400, '注销验证码错误或已过期');
  return json({ ok: true }, 200, { 'Set-Cookie': cookie(env, '', 0) });
}

export async function authenticate(env, request, now, plan) {
  const auth = request.headers.get('authorization');
  const name = cookieName(env) + '=';
  const value = auth !== null
    ? /^Bearer ([\w-]{43})$/.exec(auth)?.[1]
    : request.headers.get('cookie')?.split(';').map(v => v.trim()).find(v => v.startsWith(name))?.slice(name.length);
  requireThat(isSecret(value), 401, '请登录');
  const key = await digest(value);
  const current = await stmt(env, `SELECT users.id,users.email_index,users.email_ciphertext,sessions.kind,sessions.digest FROM sessions
    JOIN users ON users.id=sessions.user_id WHERE digest=? AND expires_at>? AND kind=?`,
    auth !== null ? productKey(plan, key) : key, now, auth !== null ? 'desktop' : 'browser').first();
  requireThat(current, 401, '登录已过期');
  return { ...current, plan };
}

export async function logout(env, user, all) {
  if (all) {
    requireThat(user.kind === 'browser', 403);
    // The initiating cookie may have been rotated while resolving the page
    // token. Keep that session until the last statement as the transaction's
    // guard. Bind the address too, in case it now belongs to another account.
    const live = `EXISTS (SELECT 1 FROM sessions s JOIN users u ON u.id=s.user_id
      WHERE s.digest=? AND s.kind='browser' AND s.expires_at>? AND u.id=? AND u.email_index=?)`;
    const args = [user.digest, Date.now(), user.id, user.email_index];
    const [, , , revoked] = await env.DB.batch([
      stmt(env, `DELETE FROM login_codes WHERE email_index=? AND ${live}`, user.email_index, ...args),
      stmt(env, `DELETE FROM approvals WHERE user_id=? AND ${live}`, user.id, ...args),
      stmt(env, `DELETE FROM sessions WHERE user_id=? AND digest<>? AND ${live}`,
        user.id, user.digest, ...args),
      stmt(env, `DELETE FROM sessions WHERE digest=? AND ${live} RETURNING kind`, user.digest, ...args),
    ]);
    requireThat(revoked.results.length === 1, 401, '登录已过期');
  } else {
    await stmt(env, 'DELETE FROM sessions WHERE digest=?', user.digest).run();
  }
  return json({ ok: true }, 200, user.kind === 'browser' ? { 'Set-Cookie': cookie(env, '', 0) } : {});
}

export async function approve(env, user, challenge, now) {
  requireThat(user.kind === 'browser', 403);
  requireThat(isSecret(challenge));
  await limit(env, 'approve:' + user.id, 10, 10 * minute, now);
  // The session may have been revoked while reading the body or applying the limit.
  const at = Date.now();
  const ok = await stmt(env, `INSERT INTO approvals(challenge,user_id,expires_at)
    SELECT ?,user_id,? FROM sessions WHERE digest=? AND user_id=? AND kind='browser' AND expires_at>?
    ON CONFLICT(challenge) DO NOTHING RETURNING user_id`,
    productKey(user.plan, challenge), at + 10 * minute, user.digest, user.id, at).first();
  requireThat(ok, 409, '授权已提交或登录已失效，请刷新账户状态后重新确认。');
  return json({ ok: true });
}

export async function exchange(env, verifier, ip, now, plan) {
  requireThat(isSecret(verifier));
  await limit(env, 'pair:' + ip, 60, minute, now);
  const challenge = productKey(plan, await digest(verifier));
  return redeemApproval(env, challenge, plan);
}

export async function redeemApproval(env, challenge, plan) {
  // Check the encrypted identity before committing the single-use exchange.
  const account = await stmt(env, `SELECT users.id,users.email_index,users.email_ciphertext,consumed,expires_at
    FROM approvals JOIN users ON users.id=approvals.user_id WHERE challenge=?`, challenge).first();
  if (!account) return null;
  requireThat(!account.consumed && account.expires_at > Date.now(), 410, '本次授权已失效，请重新登录。');
  const email = await accountEmail(env, account);
  const token = random();
  const session = productKey(plan, await digest(token));
  const at = Date.now();
  // A failed profile read must roll back both session creation and grant consumption.
  // A retry after a lost success response must never issue a second token.
  const [grant, , profile] = await env.DB.batch([
    stmt(env, `INSERT INTO sessions(digest,user_id,kind,expires_at)
      SELECT ?,user_id,'desktop',? FROM approvals WHERE challenge=? AND user_id=? AND consumed=0
        AND expires_at>? RETURNING kind`, session, at + 30 * day, challenge, account.id, at),
    stmt(env, 'UPDATE approvals SET consumed=1 WHERE challenge=? AND user_id=? AND consumed=0 AND expires_at>?',
      challenge, account.id, at),
    sessionProfile(env, session, plan),
  ]);
  requireThat(grant.results.length === 1, 410, '本次授权已失效，请重新登录。');
  requireThat(profile.results.length === 1, 503);
  return desktopProfile(token, email, profile.results[0]);
}
