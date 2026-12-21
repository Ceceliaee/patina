import assert from 'node:assert/strict';
import { createDecipheriv, createHmac } from 'node:crypto';
import test from 'node:test';
import { HttpError, random } from '../src/common.ts';
import { decryptEmail, emailIndex, encryptEmail, requirePrivacyKeys } from '../src/privacy.ts';

const email = 'test+privacy@example.invalid';
const secrets = () => ({ AUTH_SECRET: random(), EMAIL_ENCRYPTION_KEY: random(), EMAIL_INDEX_KEY: random() });
const unavailable = (error: unknown) => error instanceof HttpError && error.status === 503
  && error.message === '账户服务暂时不可用';
const flip = (value: string) => (value[0] === 'A' ? 'B' : 'A') + value.slice(1);

test('privacy keys are independent canonical 256-bit secrets with no fallback', async () => {
  const env = secrets();
  requirePrivacyKeys(env);
  for (const name of ['EMAIL_ENCRYPTION_KEY', 'EMAIL_INDEX_KEY']) {
    const auth = random().slice(0, 32);
    const encoded = Buffer.from(auth).toString('base64url');
    assert.throws(() => requirePrivacyKeys({ ...env, AUTH_SECRET: auth, [name]: encoded }), unavailable);
    for (const value of [undefined, null, '', 123, random().slice(1), random() + '=', random().slice(0, 42) + 'B',
      ' ' + random().slice(1), '/' + random().slice(1), env.AUTH_SECRET]) {
      assert.throws(() => requirePrivacyKeys({ ...env, [name]: value }), unavailable);
    }
  }
  assert.throws(() => requirePrivacyKeys({ ...env, EMAIL_INDEX_KEY: env.EMAIL_ENCRYPTION_KEY }), unavailable);
  assert.throws(() => requirePrivacyKeys({ ...env, AUTH_SECRET: undefined }), unavailable);
  // Exercise malformed runtime bindings as supplied by a deployment.
  const missingIndex = { ...env };
  Reflect.set(missingIndex, 'EMAIL_INDEX_KEY', null);
  await assert.rejects(emailIndex(missingIndex, email), unavailable);
  const index = await emailIndex(env, email);
  const missingEncryption = { ...env };
  Reflect.set(missingEncryption, 'EMAIL_ENCRYPTION_KEY', null);
  await assert.rejects(encryptEmail(missingEncryption, email, 'u', index), unavailable);
});

test('only the dedicated lookup key and canonical address determine the email index', async () => {
  const env = secrets();
  const index = await emailIndex(env, email);
  assert.match(index, /^[A-Za-z0-9_-]{43}$/);
  assert.equal(index, createHmac('sha256', Buffer.from(env.EMAIL_INDEX_KEY, 'base64url'))
    .update('patina:email-index:v1:' + email).digest('base64url'));
  assert.equal(index, await emailIndex({ ...secrets(), EMAIL_INDEX_KEY: env.EMAIL_INDEX_KEY }, email));
  assert.notEqual(index, await emailIndex({ ...env, EMAIL_INDEX_KEY: random() }, email));
  assert.notEqual(index, await emailIndex(env, 'other@example.invalid'));
});

test('AES-256-GCM uses a new 96-bit nonce and authenticates the account and lookup on each write', async () => {
  const env = secrets();
  const id = random();
  const index = await emailIndex(env, email);
  const first = await encryptEmail(env, email, id, index);
  const second = await encryptEmail(env, email, id, index);
  const [version, iv, payload] = first.split('.');
  assert.equal(version, 'v1');
  assert.notEqual(iv, second.split('.')[1]);
  assert.equal(Buffer.from(iv, 'base64url').length, 12);
  const bytes = Buffer.from(payload, 'base64url');
  assert.equal(bytes.length, Buffer.byteLength(email) + 16);
  const decipher = createDecipheriv('aes-256-gcm',
    Buffer.from(env.EMAIL_ENCRYPTION_KEY, 'base64url'), Buffer.from(iv, 'base64url'));
  decipher.setAAD(Buffer.from(JSON.stringify(['patina:email:v1', id, index])));
  decipher.setAuthTag(bytes.subarray(-16));
  assert.equal(Buffer.concat([decipher.update(bytes.subarray(0, -16)), decipher.final()]).toString(), email);
  assert.equal(await decryptEmail(env, second, id, index), email);
  const longest = 'a@' + 'x'.repeat(249) + '.io';
  const other = await emailIndex(env, longest);
  assert.equal(await decryptEmail(env, await encryptEmail(env, longest, id, other), id, other), longest);
  await assert.rejects(emailIndex(env, longest + 'x'), unavailable);
});

test('invalid envelopes, wrong keys and swapped account fields fail without disclosing protected data', async () => {
  const env = secrets();
  const id = random();
  const index = await emailIndex(env, email);
  const other = await emailIndex(env, 'other@example.invalid');
  const sealed = await encryptEmail(env, email, id, index);
  const [, iv, payload] = sealed.split('.');
  for (const value of [null, email, index, '', 'v2' + sealed.slice(2), sealed + '=', sealed + '\n',
    sealed.slice(0, -1), 'v1.' + flip(iv) + '.' + payload, 'v1.' + iv + '.' + flip(payload)]) {
    await assert.rejects(decryptEmail(env, value, id, index), unavailable);
  }
  await assert.rejects(encryptEmail(env, email, id, other), unavailable);
  await assert.rejects(decryptEmail(env, sealed, random(), index), unavailable);
  await assert.rejects(decryptEmail(env, sealed, id, other), unavailable);
  await assert.rejects(decryptEmail({ ...env, EMAIL_ENCRYPTION_KEY: random() }, sealed, id, index), unavailable);
  await assert.rejects(decryptEmail({ ...env, EMAIL_INDEX_KEY: random() }, sealed, id, index), unavailable);
});
