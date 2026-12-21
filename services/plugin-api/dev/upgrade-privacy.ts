import type { Env } from '../src/types.ts';
// One-off maintenance Worker for the stopped plugin sandbox. No fetch handler,
// routes or assets. Load the same definitions as a new database via a Text rule.
import schema from '../migrations/0001_accounts.sql';
import { address } from '../src/accounts.ts';
import { stmt } from '../src/common.ts';
import { keyFingerprint } from '../src/database.ts';
import { emailIndex, encryptEmail } from '../src/privacy.ts';

type MigrationEnv = Env & { PRIVACY_MIGRATION?: string };

function definition(prefix: string, terminator = ') STRICT;') {
  const start = schema.indexOf('CREATE ' + prefix);
  const end = schema.indexOf(terminator, start);
  if (start < 0 || end < 0) throw new Error('Missing schema definition');
  return schema.slice(start, end + terminator.length);
}

// Recheck the binding in the write transaction. Rebuilding the parent table is
// safe only with the original deferred NO ACTION references to user IDs.
// D1 lists its private _cf_KV table but denies foreign_key_list on it.
const sandbox = `(SELECT count(*) FROM plugin_environment)=1
  AND EXISTS (SELECT 1 FROM plugin_environment WHERE id=1 AND mode='sandbox')
  AND NOT EXISTS (SELECT 1 FROM orders WHERE mode IS NOT 'sandbox' OR paid_at_from_query NOT IN (0,1))
  AND NOT EXISTS (SELECT 1 FROM checkout_requests WHERE mode IS NOT 'sandbox')
  AND (SELECT count(*) FROM pragma_table_info('users'))=3
  AND NOT EXISTS (SELECT 1 FROM sqlite_schema WHERE type='trigger' AND tbl_name='users')
  AND NOT EXISTS (SELECT 1 FROM sqlite_schema s, pragma_foreign_key_list(s.name) fk
    WHERE s.type='table' AND s.name<>'_cf_KV' AND fk."table"='users' COLLATE NOCASE AND fk.on_delete<>'NO ACTION')`;

async function upgrade(env: MigrationEnv) {
  if (env.PRIVACY_MIGRATION !== 'encrypt-sandbox' || env.PAYMENT_MODE !== 'sandbox') {
    throw new Error('Maintenance disabled');
  }
  const fingerprint = await keyFingerprint(env);
  const ready = await stmt(env, `SELECT 1 WHERE ${sandbox}
    AND NOT EXISTS (SELECT 1 FROM sqlite_schema WHERE name='privacy_keys')`).first();
  if (!ready) throw new Error('Unexpected database');

  // The legacy service has no change-email operation. Stop all writers first,
  // then check the complete set of immutable account identities at commit.
  const { results } = await stmt(env, 'SELECT id, email, created_at FROM users').all<{ id: string; email: string; created_at: number }>();
  const rows = [];
  for (const { id, email, created_at } of results) {
    if (typeof id !== 'string' || !/^[\w-]+$/.test(id) || !Number.isSafeInteger(created_at)) {
      throw new Error('Unexpected identity');
    }
    const normalized = address(email);
    const index = await emailIndex(env, normalized);
    rows.push({ id, created_at, index, ciphertext: await encryptEmail(env, normalized, id, index) });
  }
  const payload = JSON.stringify(rows);
  await env.DB.batch([
    stmt(env, 'PRAGMA defer_foreign_keys=ON'),
    stmt(env, definition('TABLE privacy_keys')),
    // A mismatched snapshot yields NULL and the NOT NULL constraint aborts
    // the whole batch. The original email never appears in a bound parameter.
    stmt(env, `INSERT INTO privacy_keys(id,fingerprint)
      SELECT 1,CASE WHEN ${sandbox} AND (SELECT count(*) FROM users)=? AND NOT EXISTS (
        SELECT id,created_at FROM users EXCEPT
        SELECT json_extract(value,'$.id'),json_extract(value,'$.created_at') FROM json_each(?)
      ) THEN ? END`, rows.length, payload, fingerprint),
    stmt(env, 'DROP TABLE users'),
    stmt(env, definition('TABLE users')),
    stmt(env, `INSERT INTO users(id,email_index,email_ciphertext,created_at)
      SELECT json_extract(value,'$.id'),json_extract(value,'$.index'),
        json_extract(value,'$.ciphertext'),json_extract(value,'$.created_at') FROM json_each(?)`, payload),
    stmt(env, 'DROP TABLE login_codes'),
    stmt(env, definition('TABLE login_codes')),
    stmt(env, definition('INDEX codes_expiry', ';')),
    stmt(env, 'DELETE FROM limits'),
    stmt(env, definition('TRIGGER delete_plugin_account', 'END;')),
  ]);
}

export default {
  async scheduled(event: { noRetry?(): void }, env: MigrationEnv) {
    event?.noRetry?.();
    try {
      await upgrade(env);
    } catch {
      // Do not expose D1, schema or account details to the runtime log.
      throw new Error('Plugin sandbox privacy migration refused or failed');
    }
  },
};
