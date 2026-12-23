const EXTENSION_VERSION = browser.runtime.getManifest().version;

function browserKind(): WebSyncTechnical["browserKind"] {
  const ua = navigator.userAgent.toLowerCase();
  if (ua.includes("zen")) return "zen";
  if (ua.includes("floorp")) return "floorp";
  if (ua.includes("iceweasel")) return "iceweasel";
  return "firefox";
}

async function allowsTechnicalData(signal: AbortSignal) {
  // A stalled permission lookup must not hold the worker or grant consent.
  try {
    const permissions = await Promise.race([
      browser.permissions.getAll(),
      new Promise<null>((resolve) => signal.addEventListener("abort", () => resolve(null), { once: true })),
    ]);
    return permissions?.data_collection?.includes("technicalAndInteraction") === true;
  } catch {
    return false;
  }
}

// Only the desktop may resolve this hint. Rebuild it from the page origin so
// the icon host, credentials, query and fragment never become part of the hint.
function desktopIconHint(pageUrl: string, source: string) {
  try {
    const page = new URL(pageUrl);
    if (page.protocol !== "https:" || page.port || page.username || page.password) return;
    const host = page.hostname;
    if (host.length > 253 || /^[\d.]+$/.test(host) || /\.(?:localhost|local|arpa|onion)$/.test(host)) return;
    const labels = host.split(".");
    if (labels.length < 2 || !labels.every((label) => /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/i.test(label))) return;

    const icon = new URL(source);
    const path = icon.pathname;
    const sameSiteImage = icon.origin === page.origin && !icon.username && !icon.password
      && path !== page.pathname && path.length <= 256 && !path.includes("//")
      && /^\/[A-Za-z0-9_./-]+\.(ico|png|jpe?g|gif)$/i.test(path);
    const candidate = sameSiteImage ? path : "/favicon.ico";
    if (candidate !== page.pathname) return page.origin + candidate;
  } catch {
    // Malformed icon metadata must not prevent ordinary activity reporting.
  }
}

async function firefoxFavicon(tab: WebSyncTab | null, signal: AbortSignal) {
  const source = tab?.favIconUrl;
  const url = tab?.url;
  if (!source || !/^https?:\/\//i.test(source)) return prepareFavicon(tab, signal);
  const hint = url && !tab.incognito && !signal.aborted ? desktopIconHint(url, source) : undefined;
  return (current: WebSyncTab) => !signal.aborted && !current.incognito
    && current.url === url && current.favIconUrl === source ? hint : undefined;
}

const adapter: WebSyncAdapter = {
  api: browser,
  async prepare(tab, clientId, signal) {
    const [permitted, favicon] = await Promise.all([allowsTechnicalData(signal), firefoxFavicon(tab, signal)]);
    return {
      technical: permitted
        ? { browserClientId: clientId, browserKind: browserKind(), extensionVersion: EXTENSION_VERSION }
        : null,
      favicon,
    };
  },
  listen({ queueActiveTab, sendActiveTab, confirmPage }) {
    // A permission change invalidates even a consent result already read in flight.
    browser.permissions.onRemoved?.addListener(() => queueActiveTab("permission-changed"));
    browser.permissions.onAdded?.addListener(() => queueActiveTab("permission-changed"));

    browser.runtime.onMessage.addListener((message) => {
      if (message?.type === "patina-confirm-page") {
        return Promise.resolve({ ok: confirmPage(message.key) });
      }
      if (message?.type === "patina-send-active-tab") {
        return sendActiveTab("manual").then(() => ({ ok: true }));
      }
      return false;
    });
  },
};
