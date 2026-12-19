import assert from 'node:assert/strict';
import { demo } from '../dev/local.mjs';
import { emailIndex } from '../src/privacy.mjs';

const origin = 'http://127.0.0.1:8787';

export function edgeBindings(limit = async () => ({ success: true })) {
  return Object.fromEntries(['MAIL', 'AUTH', 'ORDER', 'API'].map(name =>
    [name + '_LIMITER', { limit: input => limit(name, input) }]));
}

export function accountClient(send) {
  return async function call(path, input, auth = {}, status = 200, source = origin) {
    const headers = { ...auth };
    if (input !== undefined) {
      headers['content-type'] = 'application/json';
      if (source) headers.origin = source;
    }
    const result = await send(new Request(origin + '/v1/' + path, {
      method: input === undefined ? 'GET' : 'POST', headers, body: JSON.stringify(input),
    }));
    assert.equal(result.status, status, path);
    return { ...await result.json(), cookieHeader: result.headers.get('set-cookie') };
  };
}

export function harness(t, deliver, plugins) {
  const app = demo(origin, deliver, plugins);
  t.after(() => app.env.DB.close());
  const call = accountClient(app.fetch);
  async function login(email = 'person@example.test') {
    const index = await emailIndex(app.env, email.trim().toLowerCase());
    const known = app.env.DB.prepare('SELECT id FROM users WHERE email_index=?').bind(index).first();
    const purpose = known ? 'login' : 'register';
    const { demoCode } = await call('code', { email, purpose });
    const { cookieHeader } = await call(purpose, { email, code: demoCode, agreed: known ? undefined : true });
    assert.match(cookieHeader, /HttpOnly; SameSite=Lax/);
    const cookie = cookieHeader.split(';')[0];
    const { session } = await call('me', undefined, { cookie });
    assert.equal(session.length, 43);
    assert.ok(!cookie.includes(session));
    return { cookie, 'x-patina-session': session };
  }
  return { env: app.env, call, login };
}
