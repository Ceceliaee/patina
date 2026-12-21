import type { CatalogItem, Checkout, HistoryOrder, OrderStatus, Payment } from '../src/types.ts';

type Info = { mode: 'demo' | 'sandbox'; ready: boolean; plugins: CatalogItem[] };
type Purchase = {
  plugin: CatalogItem;
  owned: boolean;
  needsRefresh: boolean;
  pendingOrder?: string;
  requestId?: string | null;
};
type CodeRequest = {
  email: string;
  register: boolean;
  timer?: number;
  script?: HTMLScriptElement;
  widget?: string;
};
interface Turnstile {
  render(box: HTMLElement, options: {
    sitekey: string;
    action: 'patina_code';
    'response-field': false;
    retry: 'never';
    'error-callback'(): boolean;
    'expired-callback'(): boolean;
    'timeout-callback'(): boolean;
    callback(token: string): void | boolean | Promise<void>;
  }): string;
  remove(widget: string): void;
}
const platform = globalThis as typeof globalThis & { turnstile?: Turnstile };

type Control<Id> =
  Id extends 'email' | 'code' | 'agree' | 'changeAddress' | 'changeCode' | 'deleteCode' ? HTMLInputElement :
  Id extends 'plugin' ? HTMLSelectElement : Id extends 'policy' ? HTMLDialogElement :
  Id extends 'buy' | 'confirmDelete' | 'send' ? HTMLButtonElement : HTMLElement;

function $<Id extends string>(id: Id): Control<Id> {
  const element = document.getElementById(id);
  if (!element) throw new Error('Missing account control ' + id);
  return element as Control<Id>;
}
const validToken = (value: unknown): value is string => typeof value === 'string' && /^[\w-]{43}$/.test(value);
const validOrderId = (value: unknown): value is string => typeof value === 'string' && /^[a-f0-9]{32}$/.test(value);
const validPort = (port: string | null): port is string => port !== null && /^[1-9]\d{3,4}$/.test(port) && Number(port) >= 1024 && Number(port) <= 65535;
const demo = location.protocol === 'http:' && location.hostname === '127.0.0.1';
const services = '/account/services';
const titles = {
  '/account': '个人资料', [services]: '插件与订单',
  '/login': '登录', '/register': '注册', '/terms': '用户协议', '/privacy': '隐私政策',
};
type Path = keyof typeof titles;
type Policy = '/terms' | '/privacy';
const isPath = (path: string): path is Path => Object.hasOwn(titles, path);
const isPolicy = (path: string): path is Policy => path === '/terms' || path === '/privacy';
const wantsServices = () => location.pathname === services || history.state?.services === true;

function navigate(path: Path, push = false) {
  // Keep only the intended account tab across an anonymous reload. Never put
  // tickets, callback data or an arbitrary return URL into history state.
  const state = (path === '/login' || path === '/register') && wantsServices() ? { services: true } : null;
  if (push && location.pathname !== path) history.pushState(state, '', path);
  else history.replaceState(state, '', path);
  document.title = titles[path] + ' · Patina 账户中心';
}

type Launch = {
  redirected?: true;
  policy?: Policy;
  invalid?: true;
  registered?: true;
  target?: { back: string; port: string; opened: number } | null;
  ticket?: string;
  opened?: number;
  registration?: { port: string; challenge: string; state: string };
};

function readLaunch(): Launch {
  const fragment = location.hash;
  const params = new URLSearchParams(fragment.slice(1));
  const path = location.pathname.replace(/\/$/, '');
  const entry = isPath(path) ? path : '/account';
  // Discard the fragment and unsigned payment return parameters before any API call.
  navigate(entry);
  if (location.origin === 'https://account.ceceliaee.com') {
    location.replace('https://patina.ceceliaee.com' + entry + fragment);
    return { redirected: true };
  }
  if (isPolicy(entry)) return { policy: entry };
  if (!params.size) return {};
  // The old desktop pointed at the root for all three launches. A redirect
  // from the old host can therefore also deliver registration to /account.
  if (entry !== '/account' && entry !== '/register') return { invalid: true };
  const port = params.get('port'), back = params.get('back');
  const target = params.size === 3 && validToken(back) && validPort(port)
    ? { back, port, opened: Date.now() } : null;
  if (entry === '/account' && (params.size === 1 || target)) {
    if (params.get('registered') === '') return { registered: true, target };
    const ticket = params.get('manage');
    if (validToken(ticket) && ticket !== back) return { ticket, target, opened: Date.now() };
  }
  const challenge = params.get('register'), state = params.get('state');
  if (params.size === 3 && validToken(challenge) && validToken(state) && validPort(port)) {
    return { registration: { challenge, port, state } };
  }
  return { invalid: true };
}
const launch = readLaunch();
let registering = false;
let emailProof: string | null = null;
let info: Info | undefined;
let session: string | null = null;
const purchases = new Map<string, Purchase>();
let deletionSession: string | null = null;
let paymentForm: HTMLFormElement | null = null;
let busy = false;
let navigationPending = false;
let ordersLoaded = false;
let accountVersion = 0;
let pendingRequest: AbortController | null = null;
let codeRequest: CodeRequest | null = null;
const refundTimers = new Set<number>();
const notices = globalThis.BroadcastChannel ? new BroadcastChannel('patina-plugin-account') : null;
const money = (fen: number) => '¥' + (fen / 100).toFixed(2);
const date = (ms: number) => new Date(ms).toLocaleString('zh-CN', { hour12: false });

function message(text: string, error = false) {
  $('message').textContent = text;
  $('message').classList.toggle('error', error);
}

function showSection(id: 'profile' | 'service' | 'change' | 'deletion', push = false) {
  if (session) navigate(id === 'service' ? services : '/account', push);
  $('profile').hidden = id !== 'profile';
  $('service').hidden = id !== 'service';
  for (const name of ['profile', 'service'] as const) {
    $(name + 'Tab').setAttribute('aria-current', name === id ? 'page' : 'false');
  }
  emailProof = null;
  $('changeCode').value = '';
  $('changeAddress').value = '';
  $('change').hidden = id !== 'change';
  deletionSession = null;
  $('deleteCode').value = '';
  $('deleteIdentity').textContent = id === 'deletion' ? $('identity').textContent : '';
  $('deletion').hidden = id !== 'deletion';
  $('overview').hidden = $('profile').hidden && $('service').hidden;
}

function authForm(register: boolean, push = false) {
  clearVerification();
  registering = register;
  navigate(register ? '/register' : '/login', push);
  $('code').value = '';
  $('agree').checked = false;
  $('agree').required = registering;
  $('consent').hidden = !registering;
  $('registrationNote').hidden = !launch.registration;
  $('heading').textContent = registering ? '注册 Patina 账户' : '登录 Patina 账户';
  $('submit').textContent = launch.registration ? '注册并登录 Patina' : registering ? '注册' : '登录';
  $('switchPrompt').textContent = launch.registration ? '已有账户？请回到 Patina 登录。' : registering ? '已有账户？' : '还没有账户？';
  $('switch').hidden = Boolean(launch.registration);
  $('switch').textContent = registering ? '登录' : '注册';
  $('login').hidden = false;
}

function clearAccount(showLogin: boolean) {
  clearVerification();
  delete launch.target;
  delete launch.ticket;
  session = null;
  purchases.clear();
  ordersLoaded = false;
  paymentForm?.remove();
  paymentForm = null;
  showSection('profile');
  if ($('policy').open) $('policy').close();
  $('email').value = '';
  $('code').value = '';
  $('agree').checked = false;
  $('identity').textContent = '';
  $('plugin').replaceChildren();
  $('plugin').value = '';
  $('pluginPicker').hidden = true;
  $('offer').textContent = '';
  $('terms').textContent = '';
  $('buy').textContent = '购买';
  $('buy').hidden = true;
  $('active').hidden = true;
  clearOrders();
  $('buy').disabled = true;
  $('confirmDelete').disabled = true;
  $('account').hidden = true;
  $('login').hidden = !showLogin;
  if (showLogin) authForm(Boolean(launch.registration) || location.pathname === '/register');
}

// A different tab may have signed out or deleted this account while we
// were fetching a profile. Never broadcast the email, session or order IDs.
function invalidatePage() {
  accountVersion++;
  pendingRequest?.abort();
  delete launch.registration;
  delete launch.registered;
  clearAccount(false);
  $('retry').hidden = false;
  message('登录状态可能已变化，请重新连接并核对账户。');
}
if (notices) notices.onmessage = event => {
  if (event.data === 'invalidate' && !launch.policy && !launch.redirected) invalidatePage();
};
// Clear the DOM before a history snapshot, and again if a browser restores
// persisted form values. Never resume a checkout or desktop exchange on Back.
globalThis.addEventListener?.('pagehide', () => {
  if (!launch.policy && !launch.redirected) invalidatePage();
});
globalThis.addEventListener?.('pageshow', event => {
  if (event.persisted && !launch.policy) invalidatePage();
});

class RequestError extends Error {
  status: number;
  sitekey?: string;

  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

type EmptyBody = Record<string, never>;
type CodeResult = { demoCode?: string };
type Success = { ok: true };
function api(path: 'info'): Promise<Info>;
function api(path: 'me'): Promise<{ email: string; session: string; ownedPlugins: string[] }>;
function api(path: 'orders'): Promise<{ orders: HistoryOrder[] }>;
function api(path: 'orders', body: { sku: string; requestId: string }): Promise<Checkout>;
function api(path: `orders/${string}/resume`, body: EmptyBody): Promise<Checkout>;
function api(path: `orders/${string}/${'refund' | 'simulate' | 'query'}`, body: EmptyBody): Promise<{ status: OrderStatus | 'refund-pending' }>;
function api(path: 'login' | 'register', body: { email: string; code: string; agreed?: boolean; challenge?: string }): Promise<{ grant?: string }>;
function api(path: 'code', body: { email: string; purpose?: 'register'; turnstileToken?: string }): Promise<CodeResult>;
function api(path: 'account/email-code', body: EmptyBody | { email: string; proof: string }): Promise<CodeResult>;
function api(path: 'account/delete-code', body: EmptyBody): Promise<CodeResult>;
function api(path: 'account/email-verify', body: { code: string }): Promise<{ proof: string }>;
function api(path: 'account/email', body: { email: string; code: string; proof: string }): Promise<Success>;
function api(path: 'account/delete', body: { code: string }): Promise<Success>;
function api(path: 'logout' | 'logout-all', body: EmptyBody): Promise<Success>;
function api(path: 'browser/exchange', body: { ticket: string; switchAccount?: boolean }): Promise<Success>;
async function api(path: string, body?: object): Promise<unknown> {
  const version = accountVersion;
  const options: Omit<RequestInit, 'headers'> & { signal: AbortSignal; headers?: Record<string, string> } = {
    cache: 'no-store', credentials: 'same-origin', redirect: 'error',
    signal: AbortSignal.timeout(path.endsWith('/refund') ? 25_000 : 15_000),
  };
  if (typeof AbortController !== 'undefined' && typeof AbortSignal.any === 'function') {
    pendingRequest = new AbortController();
    options.signal = AbortSignal.any([options.signal, pendingRequest.signal]);
  }
  if (body !== undefined) {
    options.method = 'POST';
    options.headers = { 'Content-Type': 'application/json' };
    options.body = JSON.stringify(body);
  }
  if (session && !['info', 'me', 'login', 'register', 'code', 'browser/exchange'].includes(path)) {
    options.headers = { ...options.headers, 'X-Patina-Session': session };
  }
  const response = await fetch('/v1/' + path, options);
  if (version === accountVersion && (response.status === 401 || response.status === 412) && info) {
    clearAccount(response.status === 401);
  }
  const data: unknown = await response.json();
  if (version !== accountVersion) {
    throw new RequestError(401, '登录状态可能已变化，请重新连接并核对账户。');
  }
  if (!response.ok) {
    const details = data && typeof data === 'object' ? data : {};
    const error = new RequestError(response.status,
      'error' in details && typeof details.error === 'string' ? details.error : '请求失败');
    if (!demo && path === 'code' && response.status === 403 &&
        'turnstileSiteKey' in details && typeof details.turnstileSiteKey === 'string' && /^[\w-]{1,100}$/.test(details.turnstileSiteKey)) {
      error.sitekey = details.turnstileSiteKey;
    }
    throw error;
  }
  return data;
}

async function run(task: () => void | Promise<void>) {
  if (busy) return;
  const version = accountVersion;
  busy = true;
  // A cancelled checkout can leave the document open without pagehide.
  paymentForm?.remove();
  paymentForm = null;
  message('');
  $('plugin').disabled = true;
  document.querySelectorAll('button').forEach(button => button.disabled = true);
  try {
    await task();
  } catch (error) {
    if (version === accountVersion) message(error instanceof RequestError ? error.message : '连接失败，请稍后重试', true);
  } finally {
    pendingRequest = null;
    busy = false;
    document.querySelectorAll('button').forEach(button => button.disabled = false);
    $('send').disabled = Boolean(codeRequest);
    $('plugin').disabled = false;
    $('buy').disabled = !canBuy(selectedPurchase());
    $('confirmDelete').disabled = !session || deletionSession !== session;
    $('retry').hidden = !$('account').hidden || !$('login').hidden;
    if (navigationPending) restorePage();
  }
}

function clearOrders() {
  for (const timer of refundTimers) clearTimeout(timer);
  refundTimers.clear();
  $('orders').replaceChildren();
}

const selectedPurchase = () => purchases.get($('plugin').value);
const canBuy = (item: Purchase | undefined): item is Purchase => Boolean(session && ordersLoaded && info?.ready &&
  item && !item.owned && !item.needsRefresh);

function showPlugin() {
  const item = selectedPurchase();
  $('offer').textContent = item?.plugin.subject ?? '暂无可购买的插件';
  $('terms').textContent = !item ? '' : item.needsRefresh ? '订单状态已变化，请刷新后核对。'
    : !info?.ready && !item.owned ? '支付宝沙箱尚未配置，暂时不能下单。'
    : `${money(item.plugin.amount_fen)} · 单独买断，仅供测试，不扣真实款项。`;
  $('active').hidden = !item?.owned;
  $('buy').hidden = !item || item.owned || item.needsRefresh;
  $('buy').disabled = busy || !canBuy(item);
  $('buy').textContent = item?.pendingOrder ? '继续付款' : '购买';
}

$('plugin').onchange = () => {
  message('');
  showPlugin();
};

function loadPlugins(ownedPlugins: string[], orders: HistoryOrder[]) {
  if (!info) throw new Error('Missing catalog');
  const previous = $('plugin').value;
  const options = info.plugins.map(plugin => {
    const { sku, pluginId, subject } = plugin;
    const owned = ownedPlugins.includes(pluginId);
    const pending = orders.find(order => order.sku === sku && order.status === 'pending');
    // The two reads can straddle a payment. Do not offer another purchase
    // while the order list and the authenticated entitlement disagree.
    const needsRefresh = !owned && (orders.some(order => order.sku === sku && order.status === 'paid')
      || Boolean(pending && !validOrderId(pending.id)));
    purchases.set(sku, {
      plugin, owned, needsRefresh, pendingOrder: pending?.id,
      requestId: !owned && !pending && !needsRefresh ? purchases.get(sku)?.requestId : undefined,
    });
    const option = document.createElement('option');
    option.value = sku;
    option.textContent = subject;
    return option;
  });
  $('plugin').replaceChildren(...options);
  $('plugin').value = purchases.has(previous) ? previous : info.plugins[0]?.sku ?? '';
  $('pluginPicker').hidden = options.length < 2;
  showPlugin();
}

function refundDetails(order: HistoryOrder, details: HTMLElement, add: (title: string, value: string) => HTMLElement) {
  // Only the server knows if a signed payment notification has arrived.
  // Never infer eligibility from a provisional payment time on this page.
  const until = order.refundUntil;
  if (!info?.ready || order.status !== 'paid' || until == null || !Number.isSafeInteger(until) || until <= Date.now() ||
      !validOrderId(order.id) ||
      !Number.isSafeInteger(order.amount_fen) || order.amount_fen <= 0) return;
  const owner = session;
  const row = add('退款申请截止', date(until));
  row.className = 'row';
  const button = document.createElement('button');
  button.textContent = '申请全额退款';
  button.hidden = true;
  row.append(button);
  let timer: number | undefined, submitted = false;
  const update = () => {
    clearTimeout(timer);
    if (timer !== undefined) refundTimers.delete(timer);
    const remaining = until - Date.now();
    button.hidden = details.hidden || submitted || remaining <= 0;
    if (!button.hidden) {
      timer = setTimeout(update, Math.min(remaining, 7 * 86_400_000));
      refundTimers.add(timer);
    }
  };
  const canSubmit = () => {
    if (!ordersLoaded || session !== owner || button.hidden || timer === undefined || !refundTimers.has(timer)) return false;
    if (Date.now() < until) return true;
    update();
    message('该订单已超过退款申请期限。', true);
    return false;
  };
  button.onclick = () => run(async () => {
    if (!canSubmit()) return;
    const source = info?.mode === 'demo' ? '本机模拟' : '支付宝沙箱';
    if (!confirm(
      `确认申请全额退款 ${money(order.amount_fen)}？\n${order.subject}\n${source}订单 ${order.id}\n退款成功后，该订单对应的授权失效，其他插件不受影响。`
    )) return;
    // The deadline can pass while the confirmation dialog is open.
    if (!canSubmit()) return;
    submitted = true;
    update();
    let refunded = false;
    try {
      const result = await api(`orders/${order.id}/refund`, {});
      if (result.status !== 'closed') throw new Error('Unconfirmed refund');
      refunded = true;
      await load();
      message('全额退款已确认，该订单对应的授权已失效。');
    } catch (error) {
      if (session !== owner) throw error;
      // A lost response can follow a completed refund. Never replay it.
      message(refunded ? '全额退款已确认，刷新失败。请刷新订单记录并核对支付状态。'
        : '未能确认退款结果，请先核对支付状态。', true);
    }
  });
  return update;
}

function orderRow(order: HistoryOrder) {
  const article = document.createElement('article');
  const row = document.createElement('div');
  row.className = 'row';
  const label = document.createElement('div');
  const created = document.createElement('small');
  const state = { pending: '待付款', paid: '已支付', closed: '已关闭' }[order.status];
  label.textContent = order.subject;
  created.textContent = date(order.created_at);
  label.append(created);
  const actions = document.createElement('div');
  actions.className = 'buttons';
  const status = document.createElement('span');
  status.className = order.status;
  status.textContent = state;
  const amount = document.createElement('strong');
  amount.textContent = money(order.amount_fen);
  const toggle = document.createElement('button');
  const details = document.createElement('dl');
  details.id = 'order-' + order.id;
  details.hidden = true;
  const add = (title: string, value: string) => {
    const dt = document.createElement('dt'), dd = document.createElement('dd');
    dt.textContent = title;
    dd.textContent = value;
    details.append(dt, dd);
    return dd;
  };
  add('订单号', order.id);
  add('支付方式', info?.mode === 'demo' ? '本机模拟' : '支付宝沙箱');
  if (order.paid_at) add('支付时间', date(order.paid_at));
  const updateRefund = refundDetails(order, details, add);
  toggle.textContent = '详情';
  toggle.setAttribute('aria-controls', details.id);
  toggle.setAttribute('aria-expanded', 'false');
  toggle.onclick = () => {
    details.hidden = !details.hidden;
    updateRefund?.();
    toggle.textContent = details.hidden ? '详情' : '收起';
    toggle.setAttribute('aria-expanded', String(!details.hidden));
  };
  actions.append(status, amount, toggle);
  row.append(label, actions);
  article.append(row, details);
  const item = purchases.get(order.sku);
  if (item && validOrderId(order.id) && (order.status === 'paid' ||
      (order.status === 'pending' && item.pendingOrder === order.id && !item.owned && !item.needsRefresh))) {
    const action = document.createElement('button');
    const demo = order.status === 'pending' && info?.mode === 'demo';
    action.textContent = demo ? '确认模拟付款' : '核对支付状态';
    action.onclick = () => run(async () => {
      if (!ordersLoaded || purchases.get(order.sku) !== item) return;
      const result = await api(`orders/${order.id}/${demo ? 'simulate' : 'query'}`, {});
      await load();
      message(result.status === 'paid' ? '支付已确认。'
        : result.status === 'refund-pending' ? '退款结果尚未确认，请稍后再核对。'
        : result.status === 'closed' ? '交易已关闭。' : '暂未确认付款，请稍后再试。');
    });
    actions.append(action);
  }
  return article;
}

async function load(expectedSession = session, expectedEmail = $('identity').textContent) {
  ordersLoaded = false;
  clearOrders();
  const user = await api('me');
  // A cookie rotation can happen without a BroadcastChannel notification.
  // Do not render a different user's profile or reuse the previous checkout.
  if (!user.session || !user.email || (expectedSession && user.session !== expectedSession)
      || (expectedEmail && user.email !== expectedEmail.trim().toLowerCase())) {
    invalidatePage();
    throw new Error('Account changed');
  }
  session = user.session;
  showSection(wantsServices() ? 'service' : 'profile');
  $('email').value = '';
  $('code').value = '';
  $('identity').textContent = user.email;
  $('agree').checked = false;
  $('login').hidden = true;
  $('account').hidden = false;
  if (!Array.isArray(user.ownedPlugins)) throw new Error('Missing plugin ownership');
  const { orders } = await api('orders');
  loadPlugins(user.ownedPlugins, orders);
  $('orders').replaceChildren(...orders.map(orderRow));
  if (!orders.length) {
    const empty = document.createElement('p');
    empty.textContent = '暂无订单';
    $('orders').append(empty);
  }
  ordersLoaded = true;
}

for (const section of ['profile', 'service'] as const) {
  $(section + 'Tab').onclick = () => run(() => showSection(section, true));
}
$('back').onclick = event => {
  if (!event?.isTrusted || busy || !session) return;
  const target = launch.target;
  delete launch.target;
  const age = target ? Date.now() - target.opened : -1;
  if (target && age >= 0 && age < 14 * 60_000) {
    // A single explicit click gives the local listener permission to show Patina.
    // Its 204 leaves this account page open. No sign-in credential is forwarded.
    location.assign(`http://127.0.0.1:${target.port}/return?state=${target.back}`);
    return;
  }
  message('请切换到已打开的 Patina 窗口，可关闭此网页。');
};
function policy(path: Policy, push = false) {
  navigate(path, push);
  const privacy = path === '/privacy';
  $('agreement').hidden = privacy;
  $('privacy').hidden = !privacy;
  $('policyHeading').textContent = titles[path];
  if (launch.policy) {
    $('policy').open = true;
    $('closePolicy').textContent = '前往账户中心';
  } else if (!$('policy').open) $('policy').showModal();
}
$('termsLink').onclick = () => policy('/terms', true);
$('viewPrivacy').onclick = $('privacyLink').onclick = () => policy('/privacy', true);
$('closePolicy').onclick = () => {
  if (launch.policy) location.assign('/account');
  else history.back();
};
$('policy').oncancel = event => {
  event.preventDefault();
  history.back();
};

function restorePage() {
  navigationPending = busy;
  if (busy || launch.policy) return;
  const path = location.pathname;
  if (isPolicy(path)) return policy(path);
  const wasOpen = $('policy').open;
  if (wasOpen) $('policy').close();
  if (session) showSection(wantsServices() ? 'service' : 'profile');
  else if (!$('login').hidden) {
    const register = Boolean(launch.registration) || path === '/register';
    // Closing a policy must not clear an in-progress registration.
    if (wasOpen && register === registering) navigate(register ? '/register' : '/login');
    else authForm(register);
  }
  if (!wasOpen) message('');
}
globalThis.addEventListener?.('popstate', restorePage);
$('switch').onclick = () => {
  if (launch.registration) return;
  message('');
  authForm(!registering, true);
  $('email').focus();
};
$('email').oninput = () => { clearVerification(); $('code').value = ''; message(''); };

function clearVerification() {
  const current = codeRequest;
  codeRequest = null;
  if (!current) return;
  if (current.timer) clearTimeout(current.timer);
  current.script?.remove();
  if (current.widget != null) {
    try {
      platform.turnstile?.remove(current.widget);
    } catch {
      // A failed third-party cleanup must not interrupt local sign-out.
    }
  }
  $('verification').replaceChildren();
  $('verification').hidden = true;
  $('send').disabled = busy;
}

// Only an explicit challenge from the hosted code endpoint loads Turnstile.
// Never pass account data or launch parameters to the widget, or put its
// response in a form. A solved token belongs to one request and one retry.
function verifySender(current: CodeRequest, sitekey: string) {
  const fail = () => {
    if (codeRequest === current) {
      clearVerification();
      message('安全验证未完成，请重新获取验证码。', true);
    }
    return true;
  };
  const render = () => {
    if (codeRequest !== current) return;
    if (current.timer) clearTimeout(current.timer);
    const box = $('verification');
    box.hidden = false;
    try {
      if (!platform.turnstile) { fail(); return; }
      current.widget = platform.turnstile.render(box, {
        sitekey, action: 'patina_code', 'response-field': false, retry: 'never',
        'error-callback': fail, 'expired-callback': fail, 'timeout-callback': fail,
        callback(token) {
          if (codeRequest !== current) return;
          if (typeof token !== 'string' || !token.length || token.length > 2048 ||
              current.email !== $('email').value || current.register !== registering || $('login').hidden) return fail();
          clearVerification();
          return run(() => sendCode(token));
        },
      });
    } catch {
      fail();
    }
  };
  message('请完成安全验证以获取验证码。');
  if (platform.turnstile) return render();
  const script = document.createElement('script');
  current.script = script;
  current.timer = setTimeout(fail, 15_000);
  script.src = 'https://challenges.cloudflare.com/turnstile/v0/api.js?render=explicit';
  script.referrerPolicy = 'no-referrer';
  script.onload = render;
  script.onerror = fail;
  document.head.append(script);
}

async function sendCode(turnstileToken?: string) {
  const email = $('email').value;
  const current = { email, register: registering };
  codeRequest = current;
  try {
    const result = await api('code', { email, turnstileToken, purpose: registering ? 'register' : undefined });
    if (current !== codeRequest) return;
    clearVerification();
    if ($('email').value !== email) return;
    message(info?.mode === 'demo' ? '本机模拟验证码为 ' + result.demoCode : '验证码已发送，请查看邮箱。');
    $('code').focus();
  } catch (error) {
    if (current !== codeRequest) return;
    if (error instanceof RequestError && error.sitekey && !turnstileToken) return verifySender(current, error.sitekey);
    clearVerification();
    throw error;
  }
}

$('send').onclick = () => run(async () => {
  if (codeRequest || $('login').hidden || !$('email').reportValidity()) return;
  $('code').value = '';
  await sendCode();
});

$('login').onsubmit = event => {
  event.preventDefault();
  return run(async () => {
    if (registering && !$('agree').checked) return message('请阅读并同意用户协议和隐私政策。', true);
    clearVerification();
    const code = $('code').value;
    $('code').value = '';
    const data = { email: $('email').value, code, agreed: registering || undefined, challenge: launch.registration?.challenge };
    const result = await api(registering ? 'register' : 'login', data);
    $('email').value = '';
    $('code').value = '';
    $('agree').checked = false;
    $('login').hidden = true;
    notices?.postMessage('invalidate');
    if (launch.registration) {
      const { port, state } = launch.registration;
      delete launch.registration;
      if (!validToken(result.grant)) {
        return message('注册已完成，未能自动登录 Patina。请回到桌面端登录。', true);
      }
      message('注册成功，正在返回 Patina…');
      location.replace(`http://127.0.0.1:${port}/callback?code=${result.grant}&state=${state}`);
      return;
    }
    await load(null, data.email);
    if (registering) message('注册成功，已登录 Patina 账户中心。');
  });
};

// Accept only the sandbox pageExecute payload issued for the displayed offer.
// Compare the exact business JSON generated by buildPayment and submit it
// unchanged. Only the server and gateway handle signature verification.
function checkedPayment({ id, status, payment, sku }: Checkout, { plugin, pendingOrder }: Purchase): Payment {
  const { action, fields } = payment ?? {};
  const { amount_fen, subject } = plugin;
  const business = JSON.stringify({
    out_trade_no: id, total_amount: (amount_fen / 100).toFixed(2),
    subject, product_code: 'FAST_INSTANT_TRADE_PAY',
  });
  if (info?.mode !== 'sandbox' || status !== 'pending' || (pendingOrder && pendingOrder !== id) ||
      (sku !== undefined && sku !== plugin.sku) || !validOrderId(id) ||
      !Number.isSafeInteger(amount_fen) || amount_fen < 1 || !subject ||
      action !== 'https://openapi-sandbox.dl.alipaydev.com/gateway.do' ||
      !fields || Object.keys(fields).length !== 11 || Object.values(fields).some(v => typeof v !== 'string') ||
      fields.method !== 'alipay.trade.page.pay' || fields.format !== 'JSON' ||
      fields.charset !== 'utf-8' || fields.sign_type !== 'RSA2' || fields.version !== '1.0' ||
      !/^\d{1,32}$/.test(fields.app_id) || !/^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d$/.test(fields.timestamp) ||
      !/^[A-Za-z0-9+/]{342,}={0,2}$/.test(fields.sign) ||
      fields.notify_url !== location.origin + '/v1/alipay/notify' ||
      fields.return_url !== location.origin + services || fields.biz_content !== business) {
    throw new RequestError(400, '支付信息与当前订单不符，请刷新后重试。');
  }
  return { action, fields };
}

$('buy').onclick = () => run(async () => {
  const item = selectedPurchase();
  if (!canBuy(item)) return;
  const { plugin, pendingOrder } = item;
  if (!confirm(`确认用 ${$('identity').textContent} ${$('buy').textContent}「${plugin.subject}」？\n${money(plugin.amount_fen)} · 单独买断，仅供测试，不扣真实款项。`)) return;
  if (item !== selectedPurchase() || !canBuy(item)) return;
  // Keep retries separate for each plugin. Never create a new order from
  // a stale "continue" action or forward a checkout after switching plugins.
  let result: Checkout;
  try {
    if (pendingOrder) {
      result = await api(`orders/${pendingOrder}/resume`, {});
    } else {
      item.requestId ??= crypto.randomUUID();
      result = await api('orders', { sku: plugin.sku, requestId: item.requestId });
    }
  } catch (error) {
    if (!(error instanceof RequestError) || error.status !== 409) throw error;
    await load();
    return message(error.message, true);
  }
  if (item !== selectedPurchase() || !canBuy(item)) return;
  if (!result.payment && (info?.mode === 'demo' || ['paid', 'closed'].includes(result.status))) {
    item.requestId = null;
    await load();
    if (result.status === 'pending') {
      message('请在订单记录中确认模拟付款。');
      $('orders').scrollIntoView({ block: 'nearest' });
    } else {
      message(result.status === 'paid' ? '该订单已支付，无需重复付款。' : '该订单已关闭。');
    }
    return;
  }
  const { action, fields } = checkedPayment(result, item);
  item.pendingOrder = result.id;
  item.requestId = null;
  $('buy').textContent = '继续付款';
  // Match Alipay pageExecute POST. Keep the signed business JSON byte-for-byte.
  const { biz_content, ...params } = fields;
  const form = document.createElement('form');
  form.hidden = true;
  form.method = 'post';
  form.action = action + '?' + new URLSearchParams(params).toString();
  const field = document.createElement('input');
  field.type = 'hidden';
  field.name = 'biz_content';
  field.value = biz_content;
  form.append(field);
  paymentForm = form;
  document.body.append(form);
  try {
    form.submit();
  } catch (error) {
    form.remove();
    paymentForm = null;
    throw error;
  }
});

$('refresh').onclick = () => run(load);
for (const [id, route] of [['logout', 'logout'], ['logoutAll', 'logout-all']] as const) {
  $(id).onclick = () => run(async () => {
    if (id === 'logoutAll' && !confirm('在所有浏览器和设备上退出 Patina 账户 ' + $('identity').textContent + '？')) return;
    try {
      await api(route, {});
    } catch (error) {
      if (!session || (error instanceof RequestError && error.status < 500)) throw error;
      invalidatePage();
      notices?.postMessage('invalidate');
      return message('未能确认退出结果，请重新连接后核对。', true);
    }
    clearAccount(true);
    notices?.postMessage('invalidate');
    message(id === 'logout' ? '已在当前浏览器退出登录。' : '已退出所有设备。');
  });
}

function emailStep(proof: string | null) {
  emailProof = proof;
  $('changeHeading').textContent = proof ? '验证新邮箱' : '验证原邮箱';
  $('changeNote').textContent = proof ? '验证后请使用新邮箱登录。已有订单和插件授权将保留。' : '更换邮箱前，请先验证当前邮箱。';
  $('changeLabel').textContent = proof ? '新邮箱' : '原邮箱';
  $('changeAddress').readOnly = !proof;
  $('changeAddress').value = proof ? '' : $('identity').textContent;
  $('changeCode').value = '';
  $('confirmChange').textContent = proof ? '确认更换' : '下一步';
  $(proof ? 'changeAddress' : 'changeCode').focus();
}

$('changeEmail').onclick = () => run(() => {
  showSection('change');
  emailStep(null);
});
$('cancelChange').onclick = () => run(() => showSection('profile'));
$('changeAddress').oninput = () => { $('changeCode').value = ''; message(''); };
$('sendChangeCode').onclick = () => run(async () => {
  if (!session || $('change').hidden || !$('changeAddress').reportValidity()) return;
  const email = $('changeAddress').value;
  $('changeCode').value = '';
  const result = await api('account/email-code', emailProof ? { email, proof: emailProof } : {});
  if ($('changeAddress').value !== email) return;
  message(info?.mode === 'demo' ? '本机模拟验证码为 ' + result.demoCode : '验证码已发送，5 分钟内有效。');
  $('changeCode').focus();
});
$('change').onsubmit = event => {
  event.preventDefault();
  return run(async () => {
    if (!session || $('change').hidden) return;
    const code = $('changeCode').value;
    $('changeCode').value = '';
    if (!emailProof) {
      const { proof } = await api('account/email-verify', { code });
      if (!validToken(proof)) throw new Error('Missing verification');
      emailStep(proof);
      return;
    }
    const email = $('changeAddress').value;
    try {
      await api('account/email', { email, code, proof: emailProof });
    } catch (error) {
      if (!session || (error instanceof RequestError && error.status < 500)) throw error;
      invalidatePage();
      notices?.postMessage('invalidate');
      return message('未能确认邮箱更换结果，请重新连接后核对。', true);
    }
    const previous = session, target = launch.target;
    clearAccount(false);
    notices?.postMessage('invalidate');
    await load(previous, email);
    launch.target = target;
    message('邮箱已更换。');
  });
};

$('openDelete').onclick = () => run(() => {
  if (!session) return;
  showSection('deletion');
  $('deleteIdentity').scrollIntoView({ block: 'nearest' });
});

$('cancelDelete').onclick = () => run(() => showSection('profile'));

$('sendDeleteCode').onclick = () => run(async () => {
  if (!session || $('deletion').hidden) return;
  const result = await api('account/delete-code', {});
  deletionSession = session;
  $('deleteCode').value = '';
  message(info?.mode === 'demo' ? '本机模拟注销码为 ' + result.demoCode : '注销码已发送至当前账户邮箱，5 分钟内有效。');
  $('deleteCode').focus();
});

$('deletion').onsubmit = event => {
  event.preventDefault();
  return run(async () => {
    if (!session || $('deletion').hidden || deletionSession !== session) return;
    const code = $('deleteCode').value;
    $('deleteCode').value = '';
    if (!/^\d{6}$/.test(code)) return message('请输入 6 位注销码。', true);
    if (!confirm('永久注销账户 ' + $('identity').textContent + '？Patina 的沙箱订单和剩余权益都将无法恢复。')) return;
    try {
      const result = await api('account/delete', { code });
      if (!result.ok) throw new Error();
    } catch (error) {
      if (!session || (error instanceof RequestError && error.status < 500)) throw error;
      // A lost response can follow a successful removal. Never replay it.
      clearAccount(false);
      notices?.postMessage('invalidate');
      return message('未能确认注销结果，请重新连接以核对当前登录状态。', true);
    }
    clearAccount(true);
    notices?.postMessage('invalidate');
    message('账户已注销。');
  });
};

async function exchangeTicket(ticket: string) {
  try {
    await api('browser/exchange', { ticket });
  } catch (error) {
    if (!(error instanceof RequestError) || error.status !== 409) throw error;
    if (!confirm('此浏览器已登录其他账户，是否切换至 Patina 当前账户？')) return false;
    await api('browser/exchange', { ticket, switchAccount: true });
  }
  notices?.postMessage('invalidate');
  return true;
}

async function connect() {
  info = undefined;
  const response = await api('info');
  if (response.mode !== (demo ? 'demo' : 'sandbox') || (!demo && location.protocol !== 'https:')) {
    throw new Error('Unexpected plugin service environment');
  }
  const { plugins } = response;
  if (!Array.isArray(plugins) || !plugins.every(p => p?.product === 'patina' &&
      typeof p.pluginId === 'string' && /^[a-z][a-z0-9._-]{0,79}$/.test(p.pluginId) && p.sku === 'plugin:' + p.pluginId &&
      typeof p.subject === 'string' && p.subject.trim() && Number.isSafeInteger(p.amount_fen) && p.amount_fen > 0) ||
      new Set(plugins.map(p => p.sku)).size !== plugins.length) {
    throw new Error('Invalid plugin catalog');
  }
  info = response;
  if (demo) {
    $('mailnote').textContent = '请用示例邮箱测试，模拟验证码会显示在页面上。';
  }
  if (launch.ticket) {
    const { ticket, target, opened } = launch;
    delete launch.ticket;
    delete launch.target;
    const age = opened === undefined ? -1 : Date.now() - opened;
    if (age < 0 || age >= 60_000) {
      return message('此链接已失效，请重新点击 Patina 中的「管理」。', true);
    }
    if (await exchangeTicket(ticket)) launch.target = target;
  }
  if (launch.registration) {
    clearAccount(true);
  } else {
    try {
      await load();
      if (launch.registered) message('注册成功，已登录本机 Patina。');
    } catch (e) {
      delete launch.target;
      delete launch.registered;
      if (!(e instanceof RequestError) || e.status !== 401) throw e;
    }
    delete launch.registered;
  }
  if (launch.invalid) message('链接已失效，请回到 Patina 重新操作。', true);
  delete launch.invalid;
  if (demo && !$('login').hidden) $('email').value = 'tester@example.test';
}

$('retry').onclick = () => run(connect);
$('hostedPrivacy').hidden = demo;
$('verificationPrivacy').hidden = demo;
$('demoPrivacy').hidden = !demo;
$('mode').textContent = demo ? '本机模拟 · 不扣款' : '支付宝沙箱 · 不扣款';
if (launch.policy) {
  message('');
  policy(launch.policy);
} else if (!launch.redirected) {
  run(connect);
}
