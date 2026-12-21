import type { Env, Purpose, SendMail, User } from './types.ts';
import { json, limit, mac, minute, requireThat, stmt } from './common.ts';
import { reserveMail } from './mail-budget.ts';

function otp() {
  const sample = new Uint32Array(1);
  do { crypto.getRandomValues(sample); } while (sample[0] >= 4_294_000_000);
  return String(sample[0] % 1_000_000).padStart(6, '0');
}

// Existing databases have two code slots per address. Keep the sensitive
// current-address checks separate from sign-in. The MAC, not the slot,
// determines which action, product or browser session can redeem a code.
export function codeProof(env: Env, purpose: Purpose, index: string, binding: string, code: unknown) {
  requireThat(typeof code === 'string' && /^\d{6}$/.test(code), 400, '请输入 6 位验证码');
  return mac(env, `otp:${purpose}:${index}:${binding}:${code}`);
}

// Recheck identity and live session at the write. When changing email,
// only that same browser's first verification may authorize the second.
function currentBrowser(user: User | null, verified: string | null, at: number) {
  if (!user) return { sql: '1', args: [] };
  return {
    sql: `EXISTS (SELECT 1 FROM sessions JOIN users ON users.id=sessions.user_id
      WHERE sessions.digest=? AND sessions.kind='browser' AND sessions.expires_at>?
        AND users.id=? AND users.email_index=? AND (? IS NULL OR EXISTS (
          SELECT 1 FROM login_codes WHERE email_index=users.email_index AND purpose='delete'
            AND proof=? AND expires_at>?)))`,
    args: [user.digest, at, user.id, user.email_index, verified, verified, at],
  };
}

export async function issueCode(env: Env, email: string, index: string, now: number, sendMail: SendMail,
  purpose: Purpose, binding: string, user: User | null = null, verified: string | null = null) {
  const slot = purpose === 'delete' || purpose === 'email-old' ? 'delete' : 'login';
  if (verified) {
    const guard = currentBrowser(user, verified, Date.now());
    requireThat(await stmt(env, `SELECT 1 WHERE ${guard.sql}`, ...guard.args).first(),
      400, '原邮箱验证已失效，请重新验证');
  }
  await limit(env, (slot === 'delete' ? 'delete:' : 'send:') + index, 1, minute, now);
  await limit(env, 'hour:' + index, 5, 60 * minute, now);
  await reserveMail(env, purpose, now);
  const code = otp();
  const proof = await codeProof(env, purpose, index, binding, code);
  const live = currentBrowser(user, verified, Date.now());
  // Pending email changes belong to the source account. This also lets
  // account deletion erase them without disturbing the recipient's codes.
  const owner = user?.email_index ?? index;
  const saved = await stmt(env, `INSERT INTO login_codes(email_index,purpose,proof,expires_at)
    SELECT ?,?,?,? WHERE ${live.sql}
    ON CONFLICT(email_index,purpose) DO UPDATE SET
      proof=excluded.proof,expires_at=excluded.expires_at,attempts=0 RETURNING purpose`,
    owner, slot, proof, now + 5 * minute, ...live.args).first();
  requireThat(saved, 401, '验证已过期');
  try {
    await sendMail(env, email, code, purpose);
  } catch {
    await stmt(env, 'DELETE FROM login_codes WHERE email_index=? AND purpose=? AND proof=?',
      owner, slot, proof).run();
    requireThat(false, 503, '验证码暂时无法发送，请稍后再试');
  }
  return json({ ok: true, expiresIn: 300 });
}

// A random claim exists only within one DB.batch transaction. An old-address
// verification instead replaces its OTP with a short-lived, session-bound MAC.
export function claimCode(env: Env, index: string, proof: string, claim: string, at: number,
  user: User | null = null, verified: string | null = null) {
  const guard = currentBrowser(user, verified, at);
  const oldEmail = user && !verified;
  return stmt(env, `UPDATE login_codes SET attempts=attempts+1,
      expires_at=CASE WHEN proof=? THEN ? ELSE expires_at END,
      proof=CASE WHEN proof=? THEN ? ELSE proof END
    WHERE email_index=? AND purpose=? AND expires_at>? AND attempts<5 AND ${guard.sql}
    RETURNING proof`, proof, at + 5 * minute, proof, claim, index, oldEmail ? 'delete' : 'login', at, ...guard.args);
}
