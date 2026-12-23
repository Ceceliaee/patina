importScripts("background-status.js");

const EXTENSION_VERSION = chrome.runtime.getManifest().version;

function browserKind(): WebSyncTechnical["browserKind"] {
  const ua = navigator.userAgent.toLowerCase();
  if (ua.includes("edg/")) return "edge";
  if (ua.includes("opr/") || ua.includes("opera")) return "opera";
  if (ua.includes("vivaldi")) return "vivaldi";
  if (ua.includes("brave")) return "brave";
  return "chrome";
}

// Chrome can report WINDOW_ID_NONE while the toolbar popup owns focus.
// Ask that live popup on each check. No answer must still revoke the page.
async function toolbarHasFocus(windowId: number) {
  let timer: number | undefined;
  try {
    const reply = await Promise.race([
      chrome.runtime.sendMessage({ type: "patina-popup-focus", windowId }),
      new Promise<undefined>((resolve) => { timer = setTimeout(resolve, 300); }),
    ]);
    return reply?.ok === true;
  } catch {
    return false;
  } finally {
    clearTimeout(timer);
  }
}

function chromeCachedFaviconUrl(pageUrl: string) {
  const faviconUrl = new URL(chrome.runtime.getURL("/_favicon/"));
  faviconUrl.searchParams.set("pageUrl", pageUrl);
  faviconUrl.searchParams.set("size", "32");
  return faviconUrl;
}

async function readCachedFavicon(pageUrl: string, signal: AbortSignal) {
  const response = await fetch(chromeCachedFaviconUrl(pageUrl), { cache: "force-cache", redirect: "error", signal });
  return response.ok ? response.blob() : undefined;
}

const adapter: WebSyncAdapter = {
  api: chrome,
  toolbarHasFocus,
  async prepare(tab, clientId, signal) {
    const favicon = await prepareFavicon(tab, signal, readCachedFavicon);
    return {
      technical: { browserClientId: clientId, browserKind: browserKind(), extensionVersion: EXTENSION_VERSION },
      favicon,
    };
  },
  listen({ queueActiveTab, sendActiveTab, confirmPage }) {
    chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
      if (message?.type === "patina-popup-changed") {
        queueActiveTab("window-focus-changed");
        sendResponse({ ok: true });
        return true;
      }
      if (message?.type === "patina-confirm-page") {
        sendResponse({ ok: confirmPage(message.key) });
        return true;
      }
      if (message?.type === "patina-send-active-tab") {
        void sendActiveTab("manual").then(() => sendResponse({ ok: true }));
        return true;
      }
      return false;
    });
  },
};
