import { plan, requireThat } from './common.mjs';

// Only the signed test build of Counter opts into payment. Do not infer
// paid products from uploaded manifests or accept a client-supplied price.
export const catalog = Object.freeze([plan]);

export function productCatalog(service = catalog) {
  const plugins = (Array.isArray(service) ? service : [service]).map(item => Object.freeze({ ...item }));
  const product = plugins[0]?.product;
  // Keep the complete owned ID set within the desktop response limit.
  requireThat(plugins.length <= 256 && typeof product === 'string' && /^[a-z][a-z0-9-]{0,31}$/.test(product));
  const ids = new Set(), skus = new Set();
  for (const item of plugins) {
    requireThat(item.product === product && typeof item.pluginId === 'string'
      && /^[a-z][a-z0-9._-]{0,79}$/.test(item.pluginId) && !ids.has(item.pluginId)
      && typeof item.subject === 'string' && item.subject.trim()
      && typeof item.sku === 'string' && !skus.has(item.sku)
      && (product === plan.product ? item.sku === 'plugin:' + item.pluginId : item.sku.startsWith(product + ':'))
      && Number.isSafeInteger(item.amount_fen) && item.amount_fen > 0);
    ids.add(item.pluginId);
    skus.add(item.sku);
  }
  return Object.freeze({ product, plugins: Object.freeze(plugins) });
}

export const patina = productCatalog();

export function orderItem(product, sku) {
  const item = (product.plugins ?? [product]).find(entry => entry.sku === sku);
  requireThat(item, 404, '找不到订单');
  return item;
}
