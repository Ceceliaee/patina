import type { Env } from './types.ts';
import { digest, requireThat, stmt } from './common.ts';
import { requirePrivacyKeys } from './privacy.ts';

const unavailable = '账户服务尚未配置';

export async function keyFingerprint(env: Env) {
  requirePrivacyKeys(env);
  return digest(JSON.stringify(['patina:privacy:v1', env.PAYMENT_MODE,
    env.EMAIL_ENCRYPTION_KEY, env.EMAIL_INDEX_KEY]));
}

// The deployed entry point only supplies 'sandbox'. Demo runs in memory on
// loopback and cannot use a database bearing any deployment marker.
export async function checkEnvironment(env: Env, mode: string, origin: string) {
  requireThat(mode === env.PAYMENT_MODE && origin === env.PUBLIC_ORIGIN && env.DB, 503, unavailable);
  const url = new URL(origin);
  requireThat(url.origin === origin, 503, unavailable);
  const demo = mode === 'demo';
  requireThat(demo ? url.protocol === 'http:' && url.hostname === '127.0.0.1' && url.port
    : mode === 'sandbox' && url.protocol === 'https:', 503, unavailable);
  const fingerprint = await keyFingerprint(env);
  const marker = demo
    ? "SELECT 'demo' AS mode WHERE NOT EXISTS (SELECT 1 FROM sqlite_schema WHERE name='plugin_environment')"
    : 'SELECT mode FROM plugin_environment WHERE id=1';
  const state = await stmt(env, `SELECT mode, (SELECT fingerprint FROM privacy_keys WHERE id=1) AS fingerprint
    FROM (${marker}) WHERE EXISTS (SELECT 1 FROM sqlite_schema WHERE type='index'
      AND tbl_name='orders' AND name='one_plugin_purchase')`).first<{ mode: string; fingerprint: string | null }>();
  requireThat(state?.mode === mode, 503, unavailable);
  if (state.fingerprint === null) {
    // Bind only an empty, already verified database. Never claim a legacy DB
    // or silently regenerate a lost fingerprint with a different lookup key.
    await stmt(env, `INSERT INTO privacy_keys(id,fingerprint)
      SELECT 1,? WHERE NOT EXISTS (SELECT 1 FROM users) AND NOT EXISTS (SELECT 1 FROM login_codes)
      ON CONFLICT(id) DO NOTHING`, fingerprint).run();
    const stored = await stmt(env, 'SELECT fingerprint FROM privacy_keys WHERE id=1').first<{ fingerprint: string }>();
    state.fingerprint = stored?.fingerprint ?? null;
  }
  requireThat(state.fingerprint === fingerprint, 503, unavailable);
}
