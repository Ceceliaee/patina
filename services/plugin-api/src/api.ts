import type { Catalog, Env, Profile, Provider, SendMail } from './types.ts';
import { accountEmail, approve, authenticate, changeEmail, deleteAccount, desktopLogin, exchange, login,
  logout, register, requestCode, requestDeletionCode, requestEmailCode, verifyEmail } from './accounts.ts';
import { exchangeBrowser, exchangeRegistration, issueBrowserTicket } from './handoff.ts';
import { checkEnvironment } from './database.ts';
import { body, checkSize, HttpError, json, mac, productKey, requireThat, stmt } from './common.ts';
import { productCatalog } from './catalog.ts';
import { checkout, history, ownedPluginIds, reconcile, resume, sessionProfile, settle } from './orders.ts';
import { guardRequest } from './protection.ts';
import { refund } from './refunds.ts';
import { recordFailure } from './signals.ts';

export function handler(provider: Provider, sendMail: SendMail, service?: Catalog) {
  // The server selects the product. Never accept a product or SKU mapping from a client.
  const plan = productCatalog(service);
  return async (request: Request, env: Env) => {
    const url = new URL(request.url);
    const { pathname, origin } = url;
    const route = request.method + ' ' + pathname;
    const notify = route === 'POST /v1/alipay/notify';
    const now = Date.now();
    let verified = false;
    try {
      checkSize(request);
      const source = provider.mode === 'sandbox' ? await guardRequest(env, request, route) : null;
      await checkEnvironment(env, provider.mode, origin);
      verified = true;
      if (notify) {
        const params = await body(request, 'application/x-www-form-urlencoded');
        requireThat(provider.verifyNotification, 503);
        const proof = await provider.verifyNotification(env, params);
        await settle(env, proof, 'notification', plan);
        return new Response('success');
      }
      if (route === 'GET /v1/info') return json({ plugins: plan.plugins, mode: provider.mode, ready: provider.ready(env) });

      // Browser and desktop credentials must never be interchangeable.
      const native = ['POST /v1/device/exchange', 'POST /v1/desktop/code',
        'POST /v1/desktop/login', 'POST /v1/desktop/exchange'].includes(route);
      const manage = route === 'POST /v1/desktop/browser-ticket';
      const bearer = request.headers.has('authorization');
      requireThat(!bearer || !request.headers.has('cookie'), 403);
      if (request.method === 'POST') {
        if (native) {
          requireThat(!request.headers.has('origin') && !bearer && !request.headers.has('cookie'), 403);
        } else if (bearer || manage) {
          requireThat(bearer && !request.headers.has('origin') && (manage || route === 'POST /v1/logout'), 403);
        } else {
          requireThat(request.headers.get('origin') === origin, 403);
        }
      }
      if (native || ['POST /v1/code', 'POST /v1/login', 'POST /v1/register', 'POST /v1/browser/exchange'].includes(route)) {
        const ip = source ?? await mac(env, 'ip:' + (request.headers.get('cf-connecting-ip') ?? 'localhost'));
        const data = await body(request);
        if (route === 'POST /v1/device/exchange') {
          requireThat(Object.keys(data).length === 1);
          const result = await exchange(env, data.verifier, ip, now, plan);
          if (!result) return json({ pending: true }, 202);
          return json(result);
        }
        if (route === 'POST /v1/desktop/exchange') return await exchangeRegistration(env, data, ip, now, plan);
        if (route === 'POST /v1/browser/exchange') return await exchangeBrowser(env, request, data, ip, now, plan);
        if (route === 'POST /v1/register') return await register(env, data, ip, now, plan);
        if (route === 'POST /v1/desktop/login') return await desktopLogin(env, data, ip, now, plan);
        if (route === 'POST /v1/login') return await login(env, data, ip, now, plan);
        const purpose = native ? 'desktop' : data.purpose ?? 'login';
        requireThat(purpose === 'login' || purpose === 'register' || (native && purpose === 'desktop'));
        requireThat(Object.keys(data).every(key => key === 'email'
          || (!native && ['purpose', 'turnstileToken'].includes(key))));
        return await requestCode(env, data.email, ip, now, sendMail, purpose, plan, data.turnstileToken);
      }
      const user = await authenticate(env, request, now, plan);
      if (manage) return await issueBrowserTicket(env, user, now);
      // Bind operations to the session the user actually saw on this page. A shared
      // browser cookie can change in another tab without updating the displayed email.
      const session = user.kind === 'browser' ? await mac(env, 'page:' + productKey(plan, user.digest)) : null;
      if (route === 'GET /v1/me' || route === 'GET /v1/service/access') {
        const profile = await sessionProfile(env, user.digest, plan).first<Profile>();
        requireThat(profile, 401, '登录已过期');
        const ownedPlugins = ownedPluginIds(profile);
        if (route === 'GET /v1/me') {
          return json({ email: await accountEmail(env, user), ownedPlugins, session: session ?? undefined,
            sessionExpiresAt: user.kind === 'desktop' ? profile.sessionExpiresAt : undefined });
        }
        const requested = url.searchParams.getAll('pluginId');
        requireThat(requested.length === 1, 400, '请指定插件');
        const plugin = plan.plugins.find(p => p.pluginId === requested[0]);
        requireThat(plugin && ownedPlugins.includes(plugin.pluginId), 403, '尚未购买该插件');
        return json({ sku: plugin.sku, pluginId: plugin.pluginId });
      }
      requireThat(!session || request.headers.get('x-patina-session') === session, 412,
        '登录账户已变化，请重新加载并核对账户后再操作。');
      if (route === 'POST /v1/logout') return await logout(env, user, false);
      requireThat(user.kind === 'browser', 403);
      if (route === 'POST /v1/logout-all') return await logout(env, user, true);
      if (route === 'POST /v1/account/email-code') return await requestEmailCode(env, user, await body(request), now, sendMail);
      if (route === 'POST /v1/account/email-verify') return await verifyEmail(env, user, await body(request));
      if (route === 'POST /v1/account/email') return await changeEmail(env, user, await body(request));
      if (route === 'POST /v1/account/delete-code') {
        requireThat(Object.keys(await body(request)).length === 0);
        return await requestDeletionCode(env, user, now, sendMail);
      }
      if (route === 'POST /v1/account/delete') return await deleteAccount(env, user, await body(request));
      if (route === 'POST /v1/device/approve') {
        const data = await body(request);
        requireThat(Object.keys(data).length === 1);
        return await approve(env, user, data.challenge, now);
      }
      if (route === 'GET /v1/orders') return json({ orders: await history(env, user) });
      requireThat(provider.ready(env), 503, '支付沙箱尚未配置');
      if (route === 'POST /v1/orders') return json(await checkout(env, user, await body(request), now, provider));
      const match = /^\/v1\/orders\/([a-f0-9]{32})\/(query|simulate|resume|refund)$/.exec(pathname);
      if (request.method === 'POST' && match) {
        const id = match[1];
        if (match[2] === 'refund') {
          requireThat(Object.keys(await body(request)).length === 0);
          return json({ status: await refund(env, user, id, provider) });
        }
        if (match[2] === 'resume') return json(await resume(env, user, id, now, provider));
        if (match[2] === 'simulate') {
          requireThat(provider.mode === 'demo' && provider.simulate, 404);
          return json({ status: await provider.simulate(env, user, id, now) });
        }
        return json({ status: await reconcile(env, user, id, now, provider) });
      }
      return json({ error: '找不到请求的服务' }, 404);
    } catch (error) {
      const status = error instanceof HttpError ? error.status : 503;
      if (verified && provider.mode === 'sandbox') await recordFailure(env, route, status, now);
      if (notify) return new Response('failure', { status: 400 });
      if (error instanceof HttpError) return json({ error: error.message }, status,
        status === 429 && !verified ? { 'Retry-After': '60' } : {});
      return json({ error: '服务暂时不可用，请稍后重试' }, 503);
    }
  };
}

export async function cleanup(env: Env, now: number, mode = 'sandbox') {
  try {
    await checkEnvironment(env, mode, env.PUBLIC_ORIGIN);
    await env.DB.batch(['sessions', 'limits', 'login_codes', 'approvals']
      .map(table => stmt(env, `DELETE FROM ${table} WHERE expires_at <= ?`, now)));
  } catch {
    // Scheduled exceptions can be collected by the runtime. Never include
    // the original database exception or any of its parameters.
    throw new Error('Plugin account cleanup failed');
  }
}
