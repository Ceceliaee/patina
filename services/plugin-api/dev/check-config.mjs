import { readFileSync } from 'node:fs';
import { isDeepStrictEqual } from 'node:util';
import { mailBudget } from '../src/mail-budget.mjs';

// Pins come from the operator, independently of the file under review. A D1
// binding name alone cannot establish which database its ID selects.
export function checkSandbox(text, pins) {
  const id = pins.PATINA_SANDBOX_DATABASE_ID;
  const origin = pins.PATINA_SANDBOX_ORIGIN;
  if (typeof id !== 'string' || !/^[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}$/i.test(id)
    || !/[1-9a-f]/i.test(id)) {
    throw new Error('请独立核对并设置 PATINA_SANDBOX_DATABASE_ID。');
  }
  const url = typeof origin === 'string' && URL.canParse(origin) ? new URL(origin) : null;
  if (!url || origin !== 'https://' + url.hostname || url.hostname.endsWith('.invalid')
    || !/^(?:[a-z0-9](?:[a-z0-9-]*[a-z0-9])?\.)+[a-z]{2,}$/.test(url.hostname)) {
    throw new Error('请独立核对并设置 PATINA_SANDBOX_ORIGIN，使用不带路径的 HTTPS 域名。');
  }
  const routes = [{ pattern: url.hostname, custom_domain: true }];
  const vars = {
    PUBLIC_ORIGIN: origin, PAYMENT_MODE: 'sandbox',
    MAIL_DAILY_LIMIT: pins.PATINA_MAIL_DAILY_LIMIT ?? '100',
    MAIL_MONTHLY_LIMIT: pins.PATINA_MAIL_MONTHLY_LIMIT ?? '3000',
  };
  mailBudget(vars);
  const required = ['AUTH_SECRET', 'EMAIL_ENCRYPTION_KEY', 'EMAIL_INDEX_KEY', 'MAIL_FROM', 'RESEND_API_KEY'];
  if (pins.PATINA_TURNSTILE_SITE_KEY !== undefined) {
    if (typeof pins.PATINA_TURNSTILE_SITE_KEY !== 'string' || !/^[A-Za-z0-9_-]{1,100}$/.test(pins.PATINA_TURNSTILE_SITE_KEY)) {
      throw new Error('请核对 Turnstile 站点标识。');
    }
    vars.TURNSTILE_SITE_KEY = pins.PATINA_TURNSTILE_SITE_KEY;
    required.push('TURNSTILE_SECRET_KEY');
  }
  if (pins.PATINA_SANDBOX_LEGACY_ORIGIN) {
    if (origin !== 'https://patina.ceceliaee.com'
      || pins.PATINA_SANDBOX_LEGACY_ORIGIN !== 'https://account.ceceliaee.com') {
      throw new Error('请核对 Patina 沙箱迁移的新旧域名。');
    }
    vars.LEGACY_ORIGIN = pins.PATINA_SANDBOX_LEGACY_ORIGIN;
    routes.push({ pattern: new URL(vars.LEGACY_ORIGIN).hostname, custom_domain: true });
  }

  // Never include JSON.parse diagnostics or a config diff in logs. Both can
  // expose secrets accidentally written to the local file.
  let config;
  try { config = JSON.parse(text); }
  catch { throw new Error('沙箱配置必须使用标准 JSON。'); }

  const name = 'patina-plugin-sandbox';
  const date = config?.compatibility_date;
  if (typeof date !== 'string' || !/^\d{4}-\d\d-\d\d$/.test(date) || !isDeepStrictEqual(config, {
    name, main: 'src/index.mjs', compatibility_date: date,
    workers_dev: false, preview_urls: false, logpush: false,
    observability: {
      enabled: false, logs: { enabled: false, invocation_logs: false }, traces: { enabled: false },
    },
    routes,
    assets: { directory: './public', run_worker_first: ['/', '/v1/*'] },
    ratelimits: [
      { name: 'MAIL_LIMITER', namespace_id: '27101', simple: { limit: 12, period: 60 } },
      { name: 'AUTH_LIMITER', namespace_id: '27102', simple: { limit: 40, period: 60 } },
      { name: 'ORDER_LIMITER', namespace_id: '27103', simple: { limit: 60, period: 60 } },
      { name: 'API_LIMITER', namespace_id: '27104', simple: { limit: 120, period: 60 } },
    ],
    d1_databases: [{ binding: 'DB', database_name: 'patina-plugin-purchases-sandbox',
      database_id: id, migrations_dir: 'migrations' }],
    vars,
    secrets: { required },
    triggers: { crons: ['17 3 * * *', '*/10 * * * *'] },
  })) {
    throw new Error('沙箱配置与模板或已核实的绑定不符。密钥应单独存入 Workers Secrets。');
  }
}

if (import.meta.main) {
  try {
    const text = readFileSync(new URL('../wrangler.local.jsonc', import.meta.url), 'utf8');
    checkSandbox(text, process.env);
    console.log('沙箱配置离线检查通过。请在部署前另行核对 D1 环境标记。');
  } catch (error) {
    console.error(error.code ? '无法读取 wrangler.local.jsonc。' : error.message);
    process.exitCode = 1;
  }
}
