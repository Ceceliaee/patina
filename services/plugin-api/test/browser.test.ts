import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import test, { type TestContext } from 'node:test';
import { runInNewContext } from 'node:vm';
import { build } from '../build.ts';
import { demo } from '../dev/local.ts';
import { digest, isObject, plan, random } from '../src/common.ts';
import type { CatalogItem } from '../src/types.ts';

const dist = build();
const script = readFileSync(new URL('account.js', dist), 'utf8');
const html = readFileSync(new URL('index.html', dist), 'utf8');

type TestLocation = URL & { replace?(url: string): void; assign?(url: string): void };
type HistoryState = { services: boolean } | null;
type PageEvent = { persisted?: boolean };
type Timer = () => void;
type PageOptions = {
  method?: string;
  headers?: Record<string, string>;
  body?: string;
  signal: AbortSignal;
  credentials: RequestCredentials;
  redirect: RequestRedirect;
};
type PageFetch = (path: string, options: PageOptions) => Response | Promise<Response>;

function requestBody(options: PageOptions): Record<string, unknown> {
  assert.ok(options.body);
  const data: unknown = JSON.parse(options.body);
  assert.ok(isObject(data));
  return data;
}

type Platform = {
  location?: TestLocation;
  onSubmit?(form: Control): void;
  confirm?(text: string): boolean;
  Date?: Pick<typeof Date, 'now'> & (new (value: number) => Date);
  setTimeout?(fn: Timer, delay: number): Timer | NodeJS.Timeout;
  clearTimeout?(fn: Timer): void;
  AbortSignal?: Pick<typeof AbortSignal, 'timeout'>;
  BroadcastChannel?: new () => { postMessage(data: string): void };
};
interface Challenge {
  action: string;
  sitekey: string;
  'response-field': boolean;
  callback(token: string): Promise<void> | void;
  'expired-callback'(): void;
  'timeout-callback'(): void;
  'error-callback'(): void;
}
interface Widget {
  render(target: Control, config: Challenge): string;
  remove(id: string): void;
}

function navigation(location: TestLocation, state: HistoryState = null) {
  const listeners = new Map<string, (event: PageEvent) => void>();
  const stack = [{ href: location.href, state }];
  let current = 0;
  function go(index: number) {
    if (!stack[index]) return;
    current = index;
    location.href = stack[index].href;
    listeners.get('popstate')?.({});
  }
  return {
    location,
    addEventListener(name: string, listener: (event: PageEvent) => void) { listeners.set(name, listener); },
    emit(name: string, event: PageEvent = {}) { listeners.get(name)?.(event); },
    history: {
      get state() { return stack[current].state; },
      replaceState(state: HistoryState, _: string, path: string) {
        location.href = new URL(path, location).href;
        stack[current] = { href: location.href, state };
      },
      pushState(state: HistoryState, title: string, path: string) {
        stack.length = ++current;
        this.replaceState(state, title, path);
      },
      back() { go(current - 1); },
      forward() { go(current + 1); },
    },
  };
}

// The page assigns the event handlers and element properties exercised by each test.
class Control {
  tag?: string;
  classList = { toggle() {} };
  hidden = true;
  children: Control[] = [];
  value = '';
  open = false;
  declare textContent: string;
  declare disabled: boolean;
  declare checked: boolean;
  declare required: boolean;
  declare readOnly: boolean;
  declare src: string;
  declare referrerPolicy: string;
  declare name: string;
  declare action: string;
  declare method: string;
  declare 'aria-expanded': string;
  declare 'aria-current': string;
  declare onclick: (event?: { isTrusted: boolean }) => void | Promise<void>;
  declare onsubmit: (event: { preventDefault(): void }) => Promise<void>;
  declare oninput: () => void;
  declare onchange: () => void;
  declare onerror: () => void;
  declare onload: () => void;
  declare remove: () => void;
  declare submit: () => void;
  focus() {}
  scrollIntoView() {}
  reportValidity() { return true; }
  setAttribute(name: string, value: string) { Object.assign(this, { [name]: value }); }
  showModal() { this.open = true; }
  close() { this.open = false; }
  replaceChildren(...items: Control[]) { this.children = items; }
  append(...items: Control[]) {
    for (const item of items) item.remove = () => this.children.splice(this.children.indexOf(item), 1);
    this.children.push(...items);
  }
}

// Exercise the shipped page script with no browser session or network.
async function page(fetch: PageFetch, route = '', origin = 'https://plugins.example.invalid', platform: Platform = {}) {
  const controls = new Map<string, Control>();
  const element = (tag?: string) => {
    const control = new Control();
    control.tag = tag;
    control.submit = () => platform.onSubmit?.(control);
    return control;
  };
  function get(id: string) {
    assert.ok(html.includes(`id="${id}"`), 'missing page control ' + id);
    const control = controls.get(id) ?? element();
    controls.set(id, control);
    return control;
  }
  const client = {
    document: { getElementById: get, createElement: element, head: element('head'), body: element('body'),
      querySelectorAll: () => [] },
    ...navigation(platform.location ?? new URL(origin + '/' + route)),
    turnstile: undefined as Widget | undefined,
    URLSearchParams, AbortSignal, AbortController, setTimeout, clearTimeout, fetch, crypto, confirm: () => true, ...platform,
  };
  await runInNewContext(script, client);
  get.client = client;
  return get;
}
type Page = Awaited<ReturnType<typeof page>>;

function displayedCode(get: Page, label = '验证码') {
  const match = get('message').textContent.match(new RegExp(label + '为 (\\d{6})$'));
  assert.ok(match);
  return match[1];
}

test('the hosted page refuses demo or live API responses before requesting an account', async () => {
  for (const mode of ['demo', 'live']) {
    const paths: string[] = [];
    const get = await page(async path => {
      paths.push(path);
      return Response.json({ mode, plugins: [plan], ready: true });
    });
    assert.deepEqual(paths, ['/v1/info']);
    assert.ok(get('buy').disabled && get('account').hidden && get('login').hidden);
  }
});

test('only the compiled page and its static assets are served', () => {
  assert.deepEqual(readdirSync(dist).sort(), ['_headers', '_redirects', 'account.css', 'account.js', 'index.html']);
  assert.match(html, /<script type="module" src="\/account\.js"><\/script>/);
  for (const name of ['_headers', '_redirects', 'account.css', 'index.html']) {
    assert.deepEqual(readFileSync(new URL(name, dist)), readFileSync(new URL('../public/' + name, import.meta.url)));
  }
});

test('account assets restrict external resources and never preload a challenge', () => {
  const headers = readFileSync(new URL('_headers', dist), 'utf8');
  assert.match(headers, /Cache-Control: no-store/);
  assert.match(headers, /Referrer-Policy: no-referrer/);
  assert.match(headers, /Cross-Origin-Opener-Policy: same-origin/);
  assert.match(headers, /Cross-Origin-Resource-Policy: same-origin/);
  assert.match(headers, /default-src 'none'; base-uri 'none'; frame-ancestors 'none'/);
  assert.match(headers, /connect-src 'self';/);
  assert.deepEqual(headers.split('; ').filter(rule => rule.includes('challenges.cloudflare.com')), [
    "script-src 'self' https://challenges.cloudflare.com", 'frame-src https://challenges.cloudflare.com',
  ]);
  assert.doesNotMatch(html, /challenges\.cloudflare\.com/);
  assert.match(html, /Cloudflare Turnstile/);
});

const challenge = () => Response.json({ error: '需要验证', turnstileSiteKey: 'demo_KEY-1' }, { status: 403 });
const hostedInfo = (plugins: CatalogItem[] = [plan]) => Response.json({ mode: 'sandbox', plugins, ready: true });
const anonymous = () => Response.json({ error: '登录已过期' }, { status: 401 });

async function challengePage(route: string, retry = () => Response.json({ ok: true })) {
  const calls: unknown[] = [], removed: string[] = [];
  const get = await page(async (path, options) => {
    if (path === '/v1/info') return hostedInfo();
    if (path === '/v1/me') return anonymous();
    assert.equal(path, '/v1/code');
    calls.push(requestBody(options));
    return calls.length === 1 ? challenge() : retry();
  }, route);
  const scripts = get.client.document.head.children;
  assert.equal(scripts.length, 0);
  get('email').value = 'buyer@example.invalid';
  await get('send').onclick();
  assert.equal(scripts.length, 1);
  const [asset] = scripts;
  assert.equal(asset.src, 'https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit');
  assert.equal(asset.referrerPolicy, 'no-referrer');
  const render = () => {
    let config: Challenge | undefined;
    get.client.turnstile = {
      render(node, options) { assert.equal(node, get('verification')); config = options; return 'widget'; },
      remove(id) { removed.push(id); },
    };
    asset.onload();
    return config;
  };
  return { calls, removed, asset, scripts, get, render };
}

test('only challenged email requests retry once with the same address and purpose', async () => {
  for (const route of ['login', 'register#register=' + random() + '&state=' + random() + '&port=49152']) {
    const { calls, removed, scripts, get, render } = await challengePage(route, route === 'login' ? challenge : undefined);
    const options = render();
    assert.ok(options);
    assert.equal(options.action, 'patina_code');
    assert.equal(options.sitekey, 'demo_KEY-1');
    assert.equal(options['response-field'], false);
    assert.doesNotMatch(JSON.stringify(options), /buyer|example|port|challenge|register/);
    assert.ok(get('send').disabled && !get('verification').hidden);
    await options.callback('solved');
    await options.callback('stale');
    const body: { email: string; purpose?: string } = { email: 'buyer@example.invalid' };
    if (route !== 'login') body.purpose = 'register';
    assert.deepEqual(calls, [body, { ...body, turnstileToken: 'solved' }]);
    assert.deepEqual(removed, ['widget']);
    assert.equal(scripts.length, 0);
    assert.ok(!get('send').disabled && get('verification').hidden);
    assert.match(get('message').textContent, route === 'login' ? /需要验证/ : /验证码已发送/);
  }
});

test('expired or abandoned challenges cannot retry after a navigation or changed address', async () => {
  for (const event of ['input', 'switch', 'pagehide', 'expired-callback', 'error-callback', 'timeout-callback'] as const) {
    const { calls, removed, scripts, get, render } = await challengePage('login');
    const options = render();
    assert.ok(options);
    if (event === 'input') {
      // Even changing back to the original input must not revive this request.
      get('email').oninput();
    } else if (event === 'switch') get('switch').onclick();
    else if (event === 'pagehide') get.client.emit('pagehide');
    else options[event]();
    await options.callback('stale');
    assert.equal(calls.length, 1);
    assert.deepEqual(removed, ['widget']);
    assert.equal(scripts.length, 0);
    assert.ok(get('verification').hidden && !get('send').disabled);
  }
  const { asset, scripts, get, render } = await challengePage('login');
  asset.onerror();
  assert.equal(scripts.length, 0);
  assert.ok(get('verification').hidden && !get('send').disabled);
  assert.equal(render(), undefined);
});

test('other endpoints and ordinary email requests never load the challenge script', async () => {
  for (const response of [Response.json({ ok: true }), Response.json({ turnstileSiteKey: 'unexpected' }, { status: 429 }),
    Response.json({ turnstileSiteKey: 'bad key' }, { status: 403 })]) {
    const get = await page(async path => {
      if (path === '/v1/info') return hostedInfo();
      if (path === '/v1/me') return anonymous();
      return path === '/v1/code' ? response : challenge();
    });
    get('email').value = 'buyer@example.invalid';
    await get('send').onclick();
    assert.equal(get.client.document.head.children.length, 0);
    get('code').value = '123456';
    await get('login').onsubmit({ preventDefault() {} });
    assert.equal(get.client.document.head.children.length, 0);
  }
});

test('reconnecting after a timeout never replays a desktop management ticket', async () => {
  for (const timeout of ['/v1/info', '/v1/browser/exchange', '/v1/me']) {
    let failed = false;
    const paths: string[] = [];
    const code = 'abcdef' + 'x'.repeat(37);
    const get = await page(async path => {
      paths.push(path);
      if (path === timeout && !failed) {
        failed = true;
        throw new Error('timeout');
      }
      if (path === '/v1/info') return hostedInfo();
      if (path === '/v1/me') return Response.json({ email: 'buyer@example.invalid', ownedPlugins: [], session: 'a' });
      return Response.json({ orders: [] });
    }, '#manage=' + code);
    assert.ok(!get('retry').hidden && get('account').hidden && get('buy').disabled);
    await get('retry').onclick();
    assert.ok(get('retry').hidden && !get('account').hidden);
    assert.equal(paths.filter(path => path === '/v1/browser/exchange').length, 1);
    assert.deepEqual(paths.slice(-2), ['/v1/me', '/v1/orders']);
  }
});

test('returning from history drops launch credentials, unsubmitted codes and pending redirects', async () => {
  const paths: string[] = [];
  const get = await page(async path => {
    paths.push(path);
    if (paths.length === 1) throw new Error('timeout');
    return path === '/v1/info' ? hostedInfo() : anonymous();
  }, 'account#manage=' + random());
  get.client.emit('pagehide');
  get.client.emit('pageshow', { persisted: true });
  await get('retry').onclick();
  assert.deepEqual(paths, ['/v1/info', '/v1/info', '/v1/me']);

  const registration = Promise.withResolvers<Response>();
  const route = 'register#register=' + random() + '&state=' + random() + '&port=49152';
  const redirects: string[] = [];
  let signal: AbortSignal | undefined;
  const reg = await page(async (path, options) => {
    if (path === '/v1/info') return hostedInfo();
    if (path === '/v1/me') return anonymous();
    signal = options.signal;
    return registration.promise;
  }, route);
  reg.client.location.replace = url => redirects.push(url);
  reg('email').value = 'buyer@example.invalid';
  reg('agree').checked = true;
  reg('code').value = '123456';
  const submit = reg('login').onsubmit({ preventDefault() {} });
  reg.client.emit('pagehide');
  assert.ok(signal?.aborted && !reg('agree').checked && reg('login').hidden);
  assert.equal(reg('email').value, '');
  reg('code').value = '123456';
  reg.client.emit('pageshow', { persisted: true });
  registration.resolve(Response.json({ ok: true, grant: random() }));
  await submit;
  assert.equal(reg('code').value, '');
  assert.deepEqual(redirects, []);
  await reg('retry').onclick();
  assert.ok(reg('registrationNote').hidden);
});

test('a different account on refresh or after login is not silently substituted', async () => {
  for (const flow of ['login', 'refresh']) {
    let rotated = false;
    const paths: string[] = [];
    const get = await page(async path => {
      paths.push(path);
      if (path === '/v1/info') return hostedInfo();
      if (path === '/v1/me') {
        if (rotated) return Response.json({ ownedPlugins: [], session: 'other', email: 'other@example.invalid' });
        return flow === 'login' ? anonymous() : Response.json({ ownedPlugins: [], session: 'first', email: 'first@example.invalid' });
      }
      if (path === '/v1/orders') return Response.json({ orders: [] });
      return Response.json({ ok: true });
    });
    rotated = true;
    if (flow === 'refresh') await get('refresh').onclick();
    else {
      get('email').value = 'first@example.invalid';
      get('code').value = '123456';
      await get('login').onsubmit({ preventDefault() {} });
    }
    assert.equal(paths.at(-1), '/v1/me');
    assert.equal(get('identity').textContent, '');
    assert.ok(get('account').hidden && !get('retry').hidden && get('buy').disabled);
  }
});

test('an uncertain logout clears local details and reconnects without replay', async () => {
  const requests: string[] = [];
  const get = await page(async path => {
    requests.push(path);
    if (path === '/v1/info') return hostedInfo();
    if (path === '/v1/me') return Response.json({ ownedPlugins: [], session: 'current', email: 'buyer@example.invalid' });
    if (path === '/v1/orders') return Response.json({ orders: [] });
    throw new Error('lost response');
  });
  await get('changeEmail').onclick();
  get('changeCode').value = '123456';
  await get('logout').onclick();
  assert.equal(get('changeAddress').value + get('changeCode').value + get('identity').textContent, '');
  assert.ok(get('account').hidden && !get('retry').hidden);
  assert.match(get('message').textContent, /未能确认退出结果/);
  await get('retry').onclick();
  assert.deepEqual(requests.slice(3), ['/v1/logout', '/v1/info', '/v1/me', '/v1/orders']);
});

function sandboxOrder(id = 'a'.repeat(32), plugin: CatalogItem = plan) {
  const origin = 'https://plugins.example.invalid';
  return {
    id, sku: plugin.sku, status: 'pending', payment: {
      action: 'https://openapi-sandbox.dl.alipaydev.com/gateway.do',
      fields: {
        app_id: '12345', method: 'alipay.trade.page.pay', format: 'JSON', charset: 'utf-8', sign_type: 'RSA2',
        timestamp: '2026-01-01 12:00:00', version: '1.0', notify_url: origin + '/v1/alipay/notify',
        return_url: origin + '/account/services', sign: 'a'.repeat(342) + '==',
        biz_content: JSON.stringify({
          out_trade_no: id, total_amount: (plugin.amount_fen / 100).toFixed(2),
          subject: plugin.subject, product_code: 'FAST_INSTANT_TRADE_PAY',
        }),
      },
    },
  };
}

test('only the exact sandbox order and payment fields reach the temporary POST form', async () => {
  const submissions: Control[] = [], attempts: [string, string | undefined, string | undefined][] = [];
  let result: unknown;
  const get = await page(async (path, options) => {
    if (path === '/v1/info') return hostedInfo();
    if (path === '/v1/me') return Response.json({ ownedPlugins: [], session: 'current', email: 'buyer@example.invalid' });
    if (!options.method) return Response.json({ orders: [] });
    const { requestId } = requestBody(options);
    assert.ok(requestId === undefined || typeof requestId === 'string');
    attempts.push([path, options.headers?.['X-Patina-Session'], requestId]);
    return Response.json(result);
  }, 'account/services', undefined, { onSubmit: form => submissions.push(form) });
  const order = sandboxOrder();
  const { payment: { action, fields } } = order;
  for (const patch of [
    { action: action + '?extra=1' }, { sign_type: 'RSA' }, { sign: '' }, { app_id: ['12345'] },
    { return_url: 'https://other.example.invalid/account/services' }, { notify_url: fields.notify_url + '/extra' },
    { extra: 'extra' }, { biz_content: fields.biz_content.replace('0.01', '1.00') },
    { biz_content: sandboxOrder('b'.repeat(32)).payment.fields.biz_content },
  ]) {
    result = { ...order, payment: { action: patch.action ?? action, fields: patch.action ? fields : { ...fields, ...patch } } };
    await get('buy').onclick();
    assert.match(get('message').textContent, /支付信息与当前订单不符/);
    assert.equal(submissions.length, 0);
    assert.equal(get.client.document.body.children.length, 0);
  }
  result = order;
  await get('buy').onclick();
  assert.equal(submissions.length, 1);
  for (const attempt of attempts) assert.deepEqual(attempt, ['/v1/orders', 'current', attempts[0][2]]);
  const [form] = submissions;
  assert.equal(form.method, 'post');
  const { biz_content, ...params } = fields;
  assert.equal(form.action, action + '?' + new URLSearchParams(params));
  assert.deepEqual(form.children.map(item => [item.name, item.value]), [['biz_content', biz_content]]);
  result = sandboxOrder('b'.repeat(32));
  await get('buy').onclick();
  assert.equal(attempts.at(-1)?.[0], '/v1/orders/' + order.id + '/resume');
  assert.equal(submissions.length, 1);
  get.client.emit('pagehide');
  assert.equal(get.client.document.body.children.length, 0);
  assert.equal(get('identity').textContent, '');
  assert.ok(get('account').hidden && get('buy').disabled);
});

function orderControls(get: Page) {
  const [row, details] = get('orders').children[0].children;
  const [, , toggle, action] = row.children[1].children;
  const refund = details.children.flatMap(item => item.children).find(item => item.textContent === '申请全额退款');
  return { details, toggle, action, refund };
}

// The second plugin exists only in these page fixtures, never the test store.
const second = {
  product: 'patina', sku: 'plugin:example.second', pluginId: 'example.second', subject: '另一个测试插件', amount_fen: 2,
};
function selectPlugin(get: Page, plugin: CatalogItem) {
  get('plugin').value = plugin.sku;
  get('plugin').onchange();
  assert.equal(get('offer').textContent, plugin.subject);
}

test('plugin checkout selection keeps ownership, pending orders and sandbox fields separate', async () => {
  const a = sandboxOrder(), b = sandboxOrder('b'.repeat(32), second);
  const profile = { email: 'buyer@example.invalid', session: 'current', ownedPlugins: [second.pluginId] };
  const calls: [string, string | undefined][] = [], submissions: string[] = [];
  let result = a;
  const get = await page(async (path, options) => {
    if (path === '/v1/info') return hostedInfo([plan, second]);
    if (path === '/v1/me') return Response.json(profile);
    if (path === '/v1/orders') return Response.json({ orders: [b, a] });
    calls.push([path, options.body]);
    return Response.json(result);
  }, 'account/services', undefined, { onSubmit: form => submissions.push(form.children[0].value) });
  assert.ok(!get('pluginPicker').hidden);
  assert.equal(get('buy').textContent, '继续付款');
  await get('buy').onclick();
  selectPlugin(get, second);
  assert.ok(!get('active').hidden && get('buy').hidden && get('buy').disabled);
  await get('buy').onclick();
  assert.deepEqual(calls, [['/v1/orders/' + a.id + '/resume', '{}']]);
  profile.ownedPlugins = [plan.pluginId];
  await get('refresh').onclick();
  assert.equal(get('plugin').value, second.sku);
  assert.ok(get('active').hidden && !get('buy').hidden && !get('buy').disabled);
  assert.match(get('terms').textContent, /¥0\.02.*买断/);
  result = { ...b, payment: a.payment };
  await get('buy').onclick();
  assert.match(get('message').textContent, /支付信息与当前订单不符/);
  result = b;
  await get('buy').onclick();
  assert.deepEqual(calls.slice(1), Array(2).fill(['/v1/orders/' + b.id + '/resume', '{}']));
  assert.deepEqual(submissions, [a.payment.fields.biz_content, b.payment.fields.biz_content]);
  selectPlugin(get, plan);
  assert.ok(!get('active').hidden && get('buy').hidden && get('buy').disabled);
});

test('lost checkout responses retain one request ID per plugin even after switching or refreshing', async () => {
  const attempts: { sku: string; requestId: string }[] = [];
  const get = await page(async (path, options) => {
    if (path === '/v1/info') return hostedInfo([plan, second]);
    if (path === '/v1/me') return Response.json({ email: 'buyer@example.invalid', session: 'current', ownedPlugins: [] });
    if (!options.method) return Response.json({ orders: [] });
    const data = requestBody(options);
    const { sku, requestId } = data;
    assert.ok(typeof sku === 'string' && typeof requestId === 'string');
    assert.deepEqual(data, { sku, requestId });
    attempts.push({ sku, requestId });
    throw new Error('lost response');
  }, 'account/services');
  for (const plugin of [plan, second, plan]) {
    selectPlugin(get, plugin);
    await get('buy').onclick();
    await get('refresh').onclick();
  }
  assert.deepEqual(attempts.map(a => a.sku), [plan.sku, second.sku, plan.sku]);
  assert.notEqual(attempts[0].requestId, attempts[1].requestId);
  assert.deepEqual(attempts[0], attempts[2]);
});

test('a paid plugin cannot be purchased between payment confirmation and the next ownership refresh', async () => {
  const paid = { id: 'c'.repeat(32), sku: plan.sku, subject: plan.subject, amount_fen: 1, status: 'paid' };
  const requests: string[] = [];
  const get = await page(async path => {
    requests.push(path);
    if (path === '/v1/info') return hostedInfo();
    if (path === '/v1/me') return Response.json({ email: 'buyer@example.invalid', session: 'current', ownedPlugins: [] });
    return Response.json({ orders: [paid] });
  }, 'account/services');
  assert.ok(get('pluginPicker').hidden);
  assert.ok(get('buy').hidden && get('buy').disabled && get('active').hidden);
  assert.match(get('terms').textContent, /刷新/);
  await get('buy').onclick();
  assert.deepEqual(requests, ['/v1/info', '/v1/me', '/v1/orders']);
  assert.doesNotMatch(html, /续费|到期|服务有效期|服务期限/);
  assert.match(html, /免费插件无需购买/);
});

test('a confirmed demo refund posts once with the displayed session and reloads the entitlement', async t => {
  const { login, fetch, origin, db } = browser(t);
  await login('buyer@example.invalid');
  const requests: [string, ...Array<string | undefined>][] = [], prompts: string[] = [];
  let approve = false;
  const get = await page(async (path, options) => {
    requests.push([path, options.method, options.headers?.['X-Patina-Session'], options.body]);
    return fetch(path, options);
  }, 'account/services', origin, {
    confirm(text) {
      if (!text.includes('退款')) return true;
      prompts.push(text);
      return approve;
    },
    setTimeout: (fn, ms) => setTimeout(fn, ms).unref(),
  });
  await get('buy').onclick();
  await orderControls(get).action.onclick();
  assert.ok(!get('active').hidden && get('buy').hidden && get('buy').disabled);
  const row = db.prepare('SELECT id FROM orders').first<{ id: string }>();
  assert.ok(row);
  const { id } = row;
  const session = requests.at(-1)?.[2];
  const { details, toggle, refund } = orderControls(get);
  assert.ok(refund);
  assert.ok(details.hidden && refund.hidden && session);
  toggle.onclick();
  assert.ok(!details.hidden && !refund.hidden);
  const start = requests.length;
  await refund.onclick();
  assert.equal(requests.length, start);
  assert.ok(prompts[0].includes(id));
  assert.match(prompts[0], /全额退款 ¥0\.01.*本机模拟.*授权失效，其他插件不受影响/s);
  approve = true;
  await refund.onclick();
  assert.deepEqual(requests.slice(start), [
    ['/v1/orders/' + id + '/refund', 'POST', session, '{}'],
    ['/v1/me', undefined, undefined, undefined], ['/v1/orders', undefined, session, undefined],
  ]);
  assert.equal(orderControls(get).refund, undefined);
  assert.ok(get('active').hidden && !get('buy').disabled && !get('buy').hidden);
  assert.match(get('message').textContent, /全额退款已确认/);
  assert.match(html, /支付宝沙箱。每笔订单自付款成功起最长 7 天内.*可退状态.*签约期限.*全额退款后.*授权失效，其他插件不受影响/);
  await get('buy').onclick();
  assert.equal(get('buy').textContent, '继续付款');
  assert.equal(db.prepare("SELECT count(*) AS n FROM orders WHERE status='pending'").first()?.n, 1);
});

test('only a paid order inside its server-supplied refund window is actionable', async () => {
  let now = Date.now();
  const order = { id: 'a'.repeat(32), sku: plan.sku, subject: plan.subject, amount_fen: 1, status: 'paid', paid_at: now, refundUntil: undefined as number | undefined };
  const timers = new Set<Timer>(), requests: string[] = [];
  const get = await page(async path => {
    if (path === '/v1/info') return hostedInfo();
    if (path === '/v1/me') return Response.json({ ownedPlugins: [], session: 'current', email: 'buyer@example.invalid' });
    if (path === '/v1/orders') return Response.json({ orders: [order] });
    requests.push(path);
    return Response.json({ status: 'closed' });
  }, 'account/services', undefined, {
    Date: class extends Date { static now() { return now; } },
    setTimeout(fn) { timers.add(fn); return fn; }, clearTimeout(fn) { timers.delete(fn); },
    confirm() { assert.ok(order.refundUntil); now = order.refundUntil; return true; },
  });
  assert.equal(orderControls(get).refund, undefined);
  for (const [status, until] of [['pending', now + 1], ['closed', now + 1], ['paid', null], ['paid', now]]) {
    Object.assign(order, { status, refundUntil: until });
    await get('refresh').onclick();
    assert.equal(orderControls(get).refund, undefined);
  }
  for (const expire of ['timer', 'confirm']) {
    order.refundUntil = now + 500;
    await get('refresh').onclick();
    const { toggle, refund } = orderControls(get);
    assert.ok(refund);
    toggle.onclick();
    assert.ok(!refund.hidden);
    if (expire === 'timer') {
      now = order.refundUntil;
      [...timers][0]();
    } else await refund.onclick();
    assert.ok(refund.hidden);
    assert.equal(timers.size, 0);
  }
  assert.deepEqual(requests, []);
});

test('an uncertain sandbox refund requires manual payment verification and never replays', async () => {
  for (const outcome of ['timeout', 'rejected', 'unexpected']) {
    const order = { id: 'a'.repeat(32), sku: plan.sku, subject: plan.subject, status: 'paid',
      amount_fen: 1, refundUntil: Date.now() + 60_000 };
    const requests: [string, number | undefined][] = [];
    let deadline: number | undefined;
    const get = await page(async path => {
      if (path === '/v1/info') return hostedInfo();
      if (path === '/v1/me') return Response.json({ ownedPlugins: [], session: 'current', email: 'buyer@example.invalid' });
      if (path === '/v1/orders') return Response.json({ orders: [order] });
      requests.push([path, deadline]);
      if (path.endsWith('/query')) return Response.json({ status: 'paid' });
      if (outcome === 'timeout') throw new Error('timeout');
      if (outcome === 'rejected') return Response.json({ error: '未确认' }, { status: 409 });
      return Response.json({ status: 'paid' });
    }, 'account/services', undefined, {
      AbortSignal: { timeout(ms) { deadline = ms; return AbortSignal.timeout(ms); } },
      setTimeout: (fn, ms) => setTimeout(fn, ms).unref(),
    });
    const { toggle, refund, action } = orderControls(get);
    assert.ok(refund);
    toggle.onclick();
    await refund.onclick();
    assert.match(get('message').textContent, /请先核对支付状态/);
    toggle.onclick();
    toggle.onclick();
    assert.ok(refund.hidden);
    await action.onclick();
    assert.deepEqual(requests, [
      ['/v1/orders/' + order.id + '/refund', 25_000],
      ['/v1/orders/' + order.id + '/query', 15_000],
    ]);
  }
});

test('a failed refresh clears stale orders, permits retry and drops the identity on 401', async () => {
  let failure: 'expired' | 'timeout' | null | undefined;
  const options: PageOptions[] = [];
  const get = await page(async (path, config) => {
    options.push(config);
    if (path === '/v1/info') return hostedInfo();
    if (failure === 'expired') return Response.json({ error: 'expired' }, { status: 401 });
    if (path === '/v1/me') return Response.json({ email: 'buyer@example.invalid', ownedPlugins: [], session: 'a' });
    if (failure === 'timeout') throw new Error('internal timeout detail');
    return Response.json({ orders: [{ status: 'pending', id: 'a'.repeat(32), sku: plan.sku, amount_fen: 1, created_at: 0 }] });
  });
  assert.equal(get('orders').children.length, 1);
  assert.equal(get('buy').disabled, false);
  failure = 'timeout';
  await get('refresh').onclick();
  assert.equal(get('orders').children.length, 0);
  assert.equal(get('buy').disabled, true);
  assert.doesNotMatch(get('message').textContent, /internal/);
  failure = null;
  await get('refresh').onclick();
  assert.equal(get('buy').disabled, false);
  failure = 'expired';
  await get('refresh').onclick();
  assert.equal(get('identity').textContent, '');
  assert.equal(get('orders').children.length, 0);
  assert.ok(get('account').hidden && !get('login').hidden && get('buy').disabled);
  for (const request of options) {
    assert.equal(request.redirect, 'error');
    assert.equal(request.credentials, 'same-origin');
    assert.ok(request.signal instanceof AbortSignal);
  }
});

// Model multiple tabs with independent page state and a shared HttpOnly cookie.
function browser(t: TestContext) {
  const origin = 'http://127.0.0.1:8787';
  const app = demo(origin);
  t.after(() => app.env.DB.close());
  let cookie = '';
  const fetch = async (path: string, options: Partial<PageOptions> = {}) => {
    const headers = { ...options.headers, cookie, origin, 'Content-Type': 'application/json' };
    const response = await app.fetch(new Request(origin + path, { ...options, headers }));
    const next = response.headers.get('set-cookie');
    if (next) cookie = next.split(';')[0];
    return response;
  };
  const post = async (path: string, data: object) => {
    const response = await fetch('/v1/' + path, { method: 'POST', body: JSON.stringify(data) });
    assert.equal(response.status, 200, path);
    return response.json();
  };
  const login = async (email: string) => {
    const { demoCode } = await post('code', { email, purpose: 'register' });
    await post('register', { email, code: demoCode, agreed: true });
    const session = app.env.DB.prepare('SELECT user_id FROM sessions WHERE digest=?')
      .bind(await digest(cookie.split('=')[1])).first<{ user_id: string }>();
    assert.ok(session);
    return session.user_id;
  };
  const native = (path: string, body: object, token?: string) => app.fetch(new Request(origin + '/v1/' + path, {
    method: 'POST', body: JSON.stringify(body), headers: {
      'Content-Type': 'application/json', ...(token ? { authorization: 'Bearer ' + token } : {}),
    },
  }));
  return { fetch, origin, login, db: app.env.DB, native };
}

test('web login is separate from registration and never offers legacy pairing', async t => {
  const { fetch, origin } = browser(t);
  const get = await page(fetch, '', origin);
  assert.match(html, /<title>Patina 账户中心<\/title>/);
  assert.doesNotMatch(html, /配对码|确认连接|账号|所有产品|各产品/);
  assert.equal(get('heading').textContent, '登录 Patina 账户');
  assert.ok(get('consent').hidden && get('registrationNote').hidden);
  await get('send').onclick();
  get('code').value = displayedCode(get);
  await get('login').onsubmit({ preventDefault() {} });
  assert.match(get('message').textContent, /尚未注册/);
  assert.equal((await fetch('/v1/me')).status, 401);
});

test('the retired host forwards only a known path and the launch fragment, without calling its API', async () => {
  const fragment = '#manage=' + random();
  for (const [path, expected] of [['/', '/account'], ['/register', '/register'],
    ['/account/services', '/account/services'], ['//other.example/login', '/account']]) {
    const location: TestLocation = new URL('https://account.ceceliaee.com' + path + '?payment=untrusted' + fragment);
    const redirects: string[] = [], requests: string[] = [];
    location.replace = url => redirects.push(url);
    await page(path => { requests.push(path); throw new Error('Unexpected request'); }, '', undefined, { location });
    assert.equal(location.hash + location.search, '');
    assert.deepEqual(redirects, ['https://patina.ceceliaee.com' + expected + fragment]);
    assert.deepEqual(requests, []);
  }
});

test('direct policy links work without fetching an account and strip incoming parameters', async () => {
  for (const [path, id] of [['/terms', 'agreement'], ['/privacy', 'privacy']]) {
    const location: TestLocation = new URL('https://patina.ceceliaee.com' + path + '?debug=1#manage=' + random());
    const requests: string[] = [];
    const get = await page(path => { requests.push(path); throw new Error('Unexpected request'); }, '', undefined, { location });
    assert.deepEqual(requests, []);
    assert.equal(location.href, location.origin + path);
    assert.ok(get('policy').open && !get(id).hidden && get('account').hidden && get('login').hidden);
  }
});

test('services deep link survives sign-in reload, registration, policies and history navigation', async t => {
  const { fetch, origin } = browser(t);
  const location: TestLocation = new URL(origin + '/account/services?next=https://other.example/');
  const first = navigation(location);
  const login = await page(fetch, '', origin, first);
  assert.equal(location.href, origin + '/login');
  assert.ok(!login('login').hidden && login('consent').hidden);
  assert.equal(JSON.stringify(first.history.state), '{"services":true}');
  const tab = navigation(location, first.history.state);
  const get = await page(fetch, '', origin, tab);
  get('switch').onclick();
  assert.equal(location.pathname, '/register');
  tab.history.back();
  assert.ok(get('consent').hidden);
  tab.history.forward();
  assert.ok(!get('consent').hidden);
  get('email').value = 'service@example.invalid';
  await get('send').onclick();
  const code = displayedCode(get);
  get('code').value = code;
  get('termsLink').onclick();
  assert.equal(location.pathname, '/terms');
  assert.ok(get('policy').open && !get('agreement').hidden);
  get('closePolicy').onclick();
  assert.equal(location.pathname, '/register');
  assert.equal(get('code').value, code);
  get('agree').checked = true;
  await get('login').onsubmit({ preventDefault() {} });
  assert.equal(location.pathname, '/account/services');
  assert.ok(!get('service').hidden && get('profile').hidden);
  assert.equal(tab.history.state, null);
  await get('profileTab').onclick();
  assert.equal(location.pathname, '/account');
  tab.history.back();
  assert.equal(location.pathname, '/account/services');
  assert.ok(!get('service').hidden);
  const refreshed = await page(fetch, 'account/services', origin);
  assert.ok(!refreshed('service').hidden && refreshed('profile').hidden);
  tab.history.forward();
  assert.ok(!get('profile').hidden);
  await get('logout').onclick();
  tab.history.back();
  assert.equal(location.pathname, '/login');
  assert.ok(get('account').hidden && !get('login').hidden);
  assert.equal(get('identity').textContent, '');
});

test('direct registration and legacy desktop registration both show consent with the right desktop scope', async t => {
  const { fetch, origin } = browser(t);
  const fragment = '#register=' + random() + '&state=' + random() + '&port=49152';
  for (const path of ['/register', '/' + fragment, '/account' + fragment]) {
    const location: TestLocation = new URL(origin + path);
    const get = await page(fetch, '', origin, { location });
    assert.equal(location.href, origin + '/register');
    assert.ok(!get('consent').hidden && get('agree').required);
    assert.equal(get('registrationNote').hidden, path === '/register');
  }
});

test('payment return drops query fields and restores services after signing into an existing account', async t => {
  const { fetch, origin, login, db } = browser(t);
  const email = 'payment@example.invalid';
  await login(email);
  db.prepare('DELETE FROM limits').run();
  const active = await page(fetch, 'account', origin);
  await active('logout').onclick();
  const location: TestLocation = new URL(origin + '/account/services?trade_status=TRADE_SUCCESS');
  const get = await page((path, options) => {
    assert.equal(location.search, '');
    return fetch(path, options);
  }, '', origin, { location });
  assert.equal(location.pathname, '/login');
  get('email').value = email;
  await get('send').onclick();
  get('code').value = displayedCode(get);
  await get('login').onsubmit({ preventDefault() {} });
  assert.equal(location.pathname, '/account/services');
  assert.equal(get('identity').textContent, email);
  assert.ok(!get('service').hidden && get('active').hidden);
});

test('desktop registration takes one code, requires consent and only returns the one-time grant on loopback', async t => {
  const { fetch, origin, db, login, native } = browser(t);
  await login('other@example.invalid');
  const verifier = random(), state = random();
  const hash = '#register=' + await digest(verifier) + '&state=' + state + '&port=49152';
  const location: TestLocation = new URL(origin + '/register' + hash);
  const redirects: URL[] = [], paths: string[] = [];
  location.replace = url => redirects.push(new URL(url));
  const get = await page((path, options) => {
    assert.equal(location.hash, '');
    paths.push(path);
    return fetch(path, options);
  }, hash, origin, { location });
  assert.equal(get('heading').textContent, '注册 Patina 账户');
  assert.equal(get('submit').textContent, '注册并登录 Patina');
  assert.ok(!get('consent').hidden && !get('registrationNote').hidden);
  get('privacyLink').onclick();
  assert.equal(location.pathname, '/privacy');
  assert.ok(get('policy').open && !get('privacy').hidden);
  get('closePolicy').onclick();
  assert.equal(location.pathname, '/register');
  get('email').value = 'desktop@example.invalid';
  await get('send').onclick();
  get('code').value = displayedCode(get);
  await get('login').onsubmit({ preventDefault() {} });
  assert.deepEqual(paths, ['/v1/info', '/v1/code']);
  get('agree').checked = true;
  await get('login').onsubmit({ preventDefault() {} });
  assert.deepEqual(paths, ['/v1/info', '/v1/code', '/v1/register']);
  assert.equal(redirects.length, 1);
  const [callback] = redirects;
  assert.equal(callback.origin + callback.pathname, 'http://127.0.0.1:49152/callback');
  assert.equal(callback.searchParams.size, 2);
  assert.equal(callback.searchParams.get('state'), state);
  assert.match(callback.searchParams.get('code') ?? '', /^[\w-]{43}$/);
  assert.equal(db.prepare('SELECT count(*) AS n FROM approvals').first()?.n, 1);
  const success = await page(fetch, 'account#registered', origin);
  assert.equal(success('identity').textContent, 'desktop@example.invalid');
  assert.match(success('message').textContent, /已登录本机 Patina/);
  const { token, email } = await (await native('desktop/exchange', {
    verifier, code: callback.searchParams.get('code'),
  })).json();
  assert.equal(email, 'desktop@example.invalid');
  const launchManage = async (confirm: () => boolean = () => { throw new Error('Unexpected switch'); }) => {
    const { ticket } = await (await native('desktop/browser-ticket', {}, token)).json();
    assert.ok(ticket);
    return page(fetch, 'account#manage=' + ticket, origin, { confirm });
  };
  await success('logout').onclick();
  const managed = await launchManage();
  assert.equal(managed('identity').textContent, email);
  assert.equal(managed('profile').hidden, false);
  await login('different@example.invalid');
  const cancelled = await launchManage(() => false);
  assert.equal(cancelled('identity').textContent, 'different@example.invalid');
  const switched = await launchManage(() => true);
  assert.equal(switched('identity').textContent, email);
  await switched('logoutAll').onclick();
  assert.equal((await native('desktop/browser-ticket', {}, token)).status, 401);
});

test('changing the account address verifies both inboxes and preserves the account', async t => {
  const { fetch, origin, login, db } = browser(t);
  const id = await login('before@example.invalid');
  const get = await page(fetch, '', origin);
  await get('changeEmail').onclick();
  assert.equal(get('changeAddress').value, 'before@example.invalid');
  assert.ok(get('changeAddress').readOnly);
  async function verify() {
    await get('sendChangeCode').onclick();
    get('changeCode').value = displayedCode(get);
    await get('change').onsubmit({ preventDefault() {} });
    assert.equal(get('changeCode').value, '');
  }
  await verify();
  assert.ok(!get('changeAddress').readOnly);
  assert.equal(get('changeAddress').value, '');
  get('changeAddress').value = 'after@example.invalid';
  await verify();
  assert.equal(get('identity').textContent, 'after@example.invalid');
  assert.ok(get('change').hidden && !get('profile').hidden);
  assert.deepEqual(db.prepare('SELECT id FROM users').all().results.map(r => r.id), [id]);
});

test('login with a previously registered email loads the profile without registration', async t => {
  const { fetch, origin, login, db } = browser(t);
  const email = 'existing@example.invalid';
  await login(email);
  db.prepare('DELETE FROM limits').run();
  const get = await page(fetch, '', origin);
  await get('logout').onclick();
  get('email').value = email;
  await get('send').onclick();
  get('code').value = displayedCode(get);
  await get('login').onsubmit({ preventDefault() {} });
  assert.equal(get('identity').textContent, email);
  assert.ok(get('login').hidden && !get('profile').hidden);
  assert.equal(db.prepare('SELECT count(*) AS n FROM users').first()?.n, 1);
});

test('legacy, malformed, ambiguous and non-loopback launches never exchange a ticket or link registration', async t => {
  const { fetch, origin } = browser(t);
  const key = random(), reg = '#register=' + key + '&state=' + key + '&port=';
  for (const launch of ['#link=' + key, '#manage=a', '#manage=' + key + '&manage=' + key,
    reg + '8080@evil.org', reg + '443', reg + '65536', reg + '8100&manage=' + key]) {
    const paths: string[] = [];
    const get = await page((path, options) => {
      paths.push(path);
      return fetch(path, options);
    }, launch, origin);
    assert.deepEqual(paths, ['/v1/info', '/v1/me']);
    assert.ok(get('registrationNote').hidden);
    assert.match(get('message').textContent, /链接已失效/);
  }
});

// Use a fake Location and a controllable clock. No navigation or network occurs.
async function launchedPage(hash: string, conflict = false) {
  let now = 1000;
  let expired = false;
  const location: TestLocation = new URL('https://plugins.example.invalid/' + hash);
  const navigations: string[] = [], exchanges: unknown[] = [];
  location.assign = value => navigations.push(value);
  const get = await page(async (path, options) => {
    assert.equal(location.hash, '');
    if (path === '/v1/info') return hostedInfo();
    if (path === '/v1/browser/exchange') {
      exchanges.push(requestBody(options));
      if (conflict) return Response.json({ error: 'switch' }, { status: 409 });
      return Response.json({ ok: true });
    }
    if (path === '/v1/me' && expired) return Response.json({ error: 'expired' }, { status: 401 });
    if (path === '/v1/me') return Response.json({ email: 'test@example.invalid', ownedPlugins: [], session: 'current' });
    if (path === '/v1/orders') return Response.json({ orders: [] });
    return Response.json({ ok: true });
  }, hash, undefined, {
    location,
    Date: class extends Date { static now() { return now; } },
    confirm: () => !conflict,
  });
  const back = () => get('back').onclick({ isTrusted: true });
  return { get, back, navigations, exchanges, advance: (ms: number) => { now += ms; }, expire: (value: boolean) => { expired = value; } };
}

test('return to Patina consumes only a valid loopback target once, on trusted click', async () => {
  const ticket = random(), state = random();
  for (const [start, port] of [['#registered', 1024], ['#manage=' + ticket, 65535]]) {
    const { get, back, navigations, exchanges, advance } = await launchedPage(
      start + '&back=' + state + '&port=' + port);
    assert.deepEqual(exchanges, start === '#registered' ? [] : [{ ticket }]);
    assert.ok(!get('profile').hidden);
    get('back').onclick({ isTrusted: false });
    await get('serviceTab').onclick();
    assert.deepEqual(navigations, []);
    advance(14 * 60_000 - 1);
    back();
    assert.deepEqual(navigations, ['http://127.0.0.1:' + port + '/return?state=' + state]);
    back();
    assert.equal(navigations.length, 1);
    assert.match(get('message').textContent, /切换到已打开的 Patina/);
  }
});

test('malformed or unbound return fragments never become a navigation target', async () => {
  const state = random(), ticket = random(), base = '#manage=' + ticket + '&back=' + state + '&port=';
  for (const hash of ['', '#registered', '#manage=' + ticket,
    base + '1023', base + '65536', base + '01234', base + '1234@evil.org', base + '1234&port=2345',
    '#registered=value&back=' + state + '&port=1234', '#registered&back=' + state + 'X&port=1234',
    '#registered&back=' + state.slice(1) + '&port=1234', '#registered&back=' + state.slice(1) + '/&port=1234',
    '#manage=' + ticket + '&back=' + ticket + '&port=1234',
    '#invalid&back=' + state + '&port=1234', base + '1234&registered']) {
    const { back, navigations, exchanges } = await launchedPage(hash);
    back();
    assert.deepEqual(navigations, []);
    assert.deepEqual(exchanges, hash === '#manage=' + ticket ? [{ ticket }] : []);
  }
});

test('return targets expire and cannot survive declining an account switch or logging out', async () => {
  const hash = '#manage=' + random() + '&back=' + random() + '&port=12345';
  for (const scenario of ['expired', 'declined', 'session', 'logout', 'logoutAll', 'delete']) {
    const { get, back, navigations, advance, expire } = await launchedPage(hash, scenario === 'declined');
    if (scenario === 'expired') advance(14 * 60_000);
    if (scenario === 'session') {
      expire(true);
      await get('refresh').onclick();
      assert.ok(!get('login').hidden);
      expire(false);
    }
    if (scenario === 'logout' || scenario === 'logoutAll') await get(scenario).onclick();
    if (scenario === 'delete') {
      await get('openDelete').onclick();
      await get('sendDeleteCode').onclick();
      await submitDeletion(get, '123456');
    }
    if (!get('login').hidden) {
      get('email').value = 'test@example.invalid';
      get('code').value = '123456';
      await get('login').onsubmit({ preventDefault() {} });
    }
    assert.ok(!get('account').hidden);
    back();
    assert.deepEqual(navigations, []);
    assert.match(get('message').textContent, /切换到已打开的 Patina/);
  }
});

test('switching tabs cannot sign out or buy against a different displayed account', async t => {
  const { fetch, origin, login, db } = browser(t);
  await login('first@example.invalid');
  const a = await page(fetch, '', origin);
  const b = await page(fetch, '', origin);
  assert.equal(a('identity').textContent, 'first@example.invalid');
  await login('second@example.invalid');
  await a('logout').onclick();
  await b('buy').onclick();
  for (const get of [a, b]) {
    assert.equal(get('identity').textContent, '');
    assert.ok(get('buy').disabled && !get('retry').hidden);
    assert.match(get('message').textContent, /账户已变化/);
  }
  assert.equal(db.prepare('SELECT count(*) AS n FROM approvals').first()?.n, 0);
  assert.equal(db.prepare('SELECT count(*) AS n FROM orders').first()?.n, 0);
  await a('retry').onclick();
  assert.equal(a('identity').textContent, 'second@example.invalid');
  await a('logout').onclick();
  assert.match(a('message').textContent, /当前浏览器/);
  assert.equal((await fetch('/v1/me')).status, 401);
});

const submitDeletion = (get: Page, code: string) => {
  get('deleteCode').value = code;
  return get('deletion').onsubmit({ preventDefault() {} });
};

test('the demo page clears login and deletion inputs and the deleted session cannot reconnect', async t => {
  const { fetch, origin } = browser(t);
  const get = await page(fetch, '', origin, { confirm: () => true });
  get('switch').onclick();
  get('agree').checked = true;
  get('email').value = 'buyer@example.invalid';
  await get('send').onclick();
  get('code').value = displayedCode(get);
  await get('login').onsubmit({ preventDefault() {} });
  assert.equal(get('identity').textContent, 'buyer@example.invalid');
  assert.equal(get('email').value, '');
  assert.equal(get('code').value, '');
  await get('openDelete').onclick();
  await get('sendDeleteCode').onclick();
  await submitDeletion(get, displayedCode(get, '注销码'));
  assert.match(get('message').textContent, /账户已注销/);
  assert.equal(get('identity').textContent, '');
  assert.equal(get('deleteCode').value, '');
  assert.equal((await fetch('/v1/me')).status, 401);
});

test('deletion requires a dedicated code, explicit confirmation and the displayed browser session', async () => {
  const calls: [string, string | undefined, string | undefined, unknown][] = [], prompts: string[] = [];
  let approve = false;
  const get = await page(async (path, config) => {
    if (path === '/v1/info') return hostedInfo();
    if (path === '/v1/me') return Response.json({ email: 'buyer@example.invalid', ownedPlugins: [], session: 'current' });
    if (path === '/v1/orders') return Response.json({ orders: [{ id: 'a'.repeat(32), sku: plan.sku, status: 'pending', amount_fen: 1 }] });
    calls.push([path, config.method, config.headers?.['X-Patina-Session'], requestBody(config)]);
    if (path === '/v1/account/delete-code') return Response.json({ ok: true, expiresIn: 300 });
    if (calls.length === 3) return Response.json({ error: '注销码无效' }, { status: 400 });
    return Response.json({ ok: true });
  }, '', undefined, { confirm: text => { prompts.push(text); return approve; } });
  assert.equal(get('hostedPrivacy').hidden, false);
  await get('openDelete').onclick();
  assert.ok(get('overview').hidden && !get('deletion').hidden && get('confirmDelete').disabled);
  await submitDeletion(get, '123456');
  assert.equal(calls.length, 0);
  await get('sendDeleteCode').onclick();
  get('deleteCode').value = '123456';
  await get('cancelDelete').onclick();
  assert.ok(!get('overview').hidden && get('deletion').hidden && get('confirmDelete').disabled);
  assert.equal(get('deleteCode').value, '');
  await get('openDelete').onclick();
  await get('sendDeleteCode').onclick();
  await submitDeletion(get, '012345');
  assert.equal(prompts.length, 1);
  assert.match(prompts[0], /永久注销账户/);
  assert.match(prompts[0], /buyer@example\.invalid/);
  assert.match(prompts[0], /Patina.*沙箱订单.*权益.*无法恢复/);
  assert.equal(calls.length, 2);
  approve = true;
  await submitDeletion(get, '123456');
  assert.equal(get('deleteCode').value, '');
  assert.match(get('message').textContent, /注销码无效/);
  assert.equal(get('deletion').hidden, false);
  await submitDeletion(get, '012345');
  assert.deepEqual(calls, [
    ['/v1/account/delete-code', 'POST', 'current', {}],
    ['/v1/account/delete-code', 'POST', 'current', {}],
    ['/v1/account/delete', 'POST', 'current', { code: '123456' }],
    ['/v1/account/delete', 'POST', 'current', { code: '012345' }],
  ]);
  assert.match(get('message').textContent, /账户已注销/);
  assert.ok(get('account').hidden && get('deletion').hidden && !get('login').hidden && get('buy').disabled);
  for (const id of ['email', 'code', 'deleteCode']) assert.equal(get(id).value, '');
  for (const id of ['identity', 'deleteIdentity', 'offer', 'terms']) assert.equal(get(id).textContent, '');
  assert.equal(get('orders').children.length, 0);
});

test('changing accounts while entering a deletion code cannot delete either account', async t => {
  const { fetch, origin, login, db } = browser(t);
  await login('first@example.invalid');
  const get = await page(fetch, '', origin, { confirm: () => true });
  assert.equal(get('hostedPrivacy').hidden, true);
  await get('openDelete').onclick();
  await get('sendDeleteCode').onclick();
  const code = displayedCode(get, '注销码');
  await login('second@example.invalid');
  await submitDeletion(get, code);
  assert.match(get('message').textContent, /账户已变化/);
  assert.ok(get('account').hidden && get('deletion').hidden && !get('retry').hidden);
  assert.equal(get('deleteCode').value, '');
  assert.equal(get('identity').textContent, '');
  await get('retry').onclick();
  assert.equal(get('identity').textContent, 'second@example.invalid');
  assert.equal(get('confirmDelete').disabled, true);
  assert.equal(db.prepare('SELECT count(*) AS n FROM users').first()?.n, 2);
});

test('deletion invalidates other tabs and discards a profile fetched before the notification', async () => {
  const peers: BroadcastChannel[] = [], notices: string[] = [];
  class BroadcastChannel {
    constructor() { peers.push(this); }
    declare onmessage: (message: { data: string }) => void;
    postMessage(data: string) {
      notices.push(data);
      for (const peer of peers) if (peer !== this) peer.onmessage({ data });
    }
  }
  const platform = { BroadcastChannel, confirm: () => true };
  const fetch = async (path: string) => {
    if (path === '/v1/info') return hostedInfo();
    if (path === '/v1/me') return Response.json({ ownedPlugins: [], session: 'current', email: 'buyer@example.invalid' });
    if (path === '/v1/orders') return Response.json({ orders: [] });
    return Response.json({ ok: true });
  };
  const active = await page(fetch, '', undefined, platform);
  const stale = await page(fetch, '', undefined, platform);
  let delayed: PromiseWithResolvers<Response> | undefined;
  const refreshing = await page(path => path === '/v1/me' && delayed ? delayed.promise : fetch(path),
    '', undefined, platform);
  delayed = Promise.withResolvers<Response>();
  const refresh = refreshing('refresh').onclick();
  for (const get of [active, stale]) {
    await get('openDelete').onclick();
    await get('sendDeleteCode').onclick();
  }
  stale('deleteCode').value = '123456';
  await submitDeletion(active, '123456');
  delayed.resolve(await fetch('/v1/me'));
  await refresh;
  assert.deepEqual(notices, ['invalidate']);
  for (const get of [stale, refreshing]) {
    assert.equal(get('identity').textContent, '');
    assert.equal(get('deleteCode').value, '');
    assert.ok(get('account').hidden && get('deletion').hidden && !get('retry').hidden);
  }
});

test('a lost deletion response clears private details and reconnects without replay or registration', async t => {
  const { fetch, origin, login, db } = browser(t);
  const paths: string[] = [];
  await login('buyer@example.invalid');
  const get = await page(async (path, options) => {
    paths.push(path);
    const response = await fetch(path, options);
    if (path === '/v1/account/delete' && response.ok) throw new Error('lost response');
    return response;
  }, '', origin, { confirm: () => true });
  await get('openDelete').onclick();
  await get('sendDeleteCode').onclick();
  const code = displayedCode(get, '注销码');
  await submitDeletion(get, code);
  assert.match(get('message').textContent, /未能确认注销结果/);
  assert.equal(get('identity').textContent, '');
  assert.equal(get('deleteCode').value, '');
  assert.ok(get('account').hidden && get('login').hidden && !get('retry').hidden);
  await get('retry').onclick();
  assert.ok(!get('login').hidden && get('account').hidden);
  assert.deepEqual(paths.slice(-3), ['/v1/account/delete', '/v1/info', '/v1/me']);
  assert.equal(db.prepare('SELECT count(*) AS n FROM users').first()?.n, 0);
});

test('stale continue payment and a lost checkout response cannot repurchase an owned plugin', async t => {
  const { fetch, origin, login, db } = browser(t);
  await login('buyer@example.invalid');
  let failed = false;
  const create = await page(async (path, options) => {
    const response = await fetch(path, options);
    if (path === '/v1/orders' && options.method === 'POST' && !failed) {
      assert.equal(response.status, 200);
      failed = true;
      throw new Error('lost response');
    }
    return response;
  }, '', origin);
  await create('buy').onclick();
  assert.ok(failed);
  const resume = await page(fetch, '', origin);
  const paid = await page(fetch, '', origin);
  assert.equal(resume('buy').textContent, '继续付款');
  assert.match(resume('terms').textContent, /不扣真实款项/);
  await paid('serviceTab').onclick();
  const [row, details] = paid('orders').children[0].children;
  const actions = row.children[1].children;
  const toggle = actions.find(item => item.textContent === '详情');
  assert.ok(toggle);
  toggle.onclick();
  assert.ok(!details.hidden && !paid('service').hidden && paid('profile').hidden);
  assert.equal(toggle['aria-expanded'], 'true');
  toggle.onclick();
  assert.ok(details.hidden);
  const confirmPayment = actions.find(item => item.textContent === '确认模拟付款');
  assert.ok(confirmPayment);
  await confirmPayment.onclick();
  assert.match(paid('message').textContent, /支付已确认/);
  await resume('buy').onclick();
  await create('buy').onclick();
  for (const get of [create, resume]) {
    assert.match(get('message').textContent, /已支付/);
    assert.ok(get('buy').hidden && get('buy').disabled && !get('active').hidden);
  }
  assert.deepEqual(db.prepare('SELECT status FROM orders').all().results.map(r => r.status), ['paid']);
});
