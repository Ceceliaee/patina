import type { PrivacyKeys } from './types.ts';
import { encode, requireThat } from './common.ts';

const utf8 = new TextEncoder();
const unavailable = '账户服务暂时不可用';

// Reject aliases, padding and whitespace before passing credentials to Web Crypto.
function decode(value: unknown) {
  requireThat(typeof value === 'string' && /^[A-Za-z0-9_-]+$/.test(value)
    && value.length % 4 !== 1, 503, unavailable);
  const base64 = value.replaceAll('-', '+').replaceAll('_', '/');
  const raw = atob(base64.padEnd(Math.ceil(base64.length / 4) * 4, '='));
  const bytes = Uint8Array.from(raw, c => c.charCodeAt(0));
  requireThat(encode(bytes) === value, 503, unavailable);
  return bytes;
}

function keys(env: Partial<PrivacyKeys>) {
  const { AUTH_SECRET: auth, EMAIL_ENCRYPTION_KEY: encryption, EMAIL_INDEX_KEY: index } = env ?? {};
  requireThat(typeof auth === 'string' && auth.length >= 32
    && encryption?.length === 43 && index?.length === 43
    && encryption !== index && auth !== encryption && auth !== index, 503, unavailable);
  // common.mac imports AUTH_SECRET as UTF-8. Encoding that same key as
  // base64url for either of these fields would also reuse its key material.
  if (auth.length === 32) {
    const rawAuth = encode(utf8.encode(auth));
    requireThat(rawAuth !== encryption && rawAuth !== index, 503, unavailable);
  }
  return { encryption: decode(encryption), index: decode(index) };
}

export function requirePrivacyKeys(env: Partial<PrivacyKeys>) {
  keys(env);
}

// Callers normalize email before lookup. Keep this key separate from OTP and
// session secrets so rotating those cannot change an account's identity.
export async function emailIndex(env: PrivacyKeys, email: string) {
  requireThat(typeof email === 'string' && email.length > 0 && utf8.encode(email).length <= 254,
    503, unavailable);
  const key = await crypto.subtle.importKey('raw', keys(env).index,
    { name: 'HMAC', hash: 'SHA-256' }, false, ['sign']);
  return encode(await crypto.subtle.sign('HMAC', key, utf8.encode('patina:email-index:v1:' + email)));
}

function parameters(iv: Uint8Array<ArrayBuffer>, userId: string, index: string) {
  requireThat(typeof userId === 'string' && userId.length > 0
    && typeof index === 'string' && /^[A-Za-z0-9_-]{43}$/.test(index), 503, unavailable);
  const additionalData = utf8.encode(JSON.stringify(['patina:email:v1', userId, index]));
  return { name: 'AES-GCM', iv, additionalData, tagLength: 128 };
}

export async function encryptEmail(env: PrivacyKeys, email: string, userId: string, index: string) {
  requireThat(await emailIndex(env, email) === index, 503, unavailable);
  const key = await crypto.subtle.importKey('raw', keys(env).encryption, 'AES-GCM', false, ['encrypt']);
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const sealed = await crypto.subtle.encrypt(parameters(iv, userId, index), key, utf8.encode(email));
  return `v1.${encode(iv)}.${encode(sealed)}`;
}

export async function decryptEmail(env: PrivacyKeys, ciphertext: unknown, userId: string, index: string): Promise<string> {
  // A 12-byte IV, followed by 1–254 UTF-8 bytes plus the 16-byte GCM tag.
  const parts = typeof ciphertext === 'string'
    && /^v1\.([A-Za-z0-9_-]{16})\.([A-Za-z0-9_-]{23,360})$/.exec(ciphertext);
  requireThat(parts, 503, unavailable);
  const key = await crypto.subtle.importKey('raw', keys(env).encryption, 'AES-GCM', false, ['decrypt']);
  try {
    const bytes = await crypto.subtle.decrypt(parameters(decode(parts[1]), userId, index),
      key, decode(parts[2]));
    const email = new TextDecoder('utf-8', { fatal: true }).decode(bytes);
    // Authenticate the lookup key as well as the ciphertext before returning a profile.
    requireThat(await emailIndex(env, email) === index, 503, unavailable);
    return email;
  } catch {
    requireThat(false, 503, unavailable);
  }
}
