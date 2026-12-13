importScripts("background-status.js");

const PROTOCOL_VERSION = 1;
const statusModel = globalThis.PatinaStatus;
const EXTENSION_VERSION = chrome.runtime.getManifest().version;
const FAVICON_DATA_URL_MAX_CHARS = 8192;
const FAVICON_DATA_URL_MAX_BYTES = 6144;

// The 200 ms coalescing window and the one-shot native retry have independent deadlines.
let pendingActiveTabTimer: number | null = null;
let nativeRetryTimer: number | null = null;
let focusedWindowId: number | null | undefined;
let observationGeneration = 0;
let confirmedPage = "";
let pendingReason: WebSyncTrigger | null = null;
let syncPromise: Promise<void> | null = null;
let activeRequest: AbortController | null = null;

function browserKind(): WebSyncTechnical["browserKind"] {
  const ua = navigator.userAgent.toLowerCase();
  if (ua.includes("edg/")) return "edge";
  if (ua.includes("opr/") || ua.includes("opera")) return "opera";
  if (ua.includes("vivaldi")) return "vivaldi";
  if (ua.includes("brave")) return "brave";
  return "chrome";
}

async function getSettings(generation: number): Promise<WebSyncSettings | null> {
  const stored = await chrome.storage.local.get(null);
  if (generation !== observationGeneration) return null;
  const migration = statusModel.normalizeStoredState(stored);
  const clientId = String(stored.clientId || "").trim() || crypto.randomUUID();
  if (clientId !== stored.clientId) migration.patch.clientId = clientId;
  if (Object.keys(migration.patch).length) await chrome.storage.local.set(migration.patch);
  if (migration.removeKeys.length) await chrome.storage.local.remove(migration.removeKeys);
  return {
    ...migration.state,
    clientId,
    port: statusModel.normalizePort(stored.port),
    token: statusModel.normalizeToken(stored.token),
  };
}

// Storage can already contain the newly saved pair before onChanged reaches us.
async function pairingIsCurrent(settings: WebSyncSettings, generation: number) {
  if (generation !== observationGeneration) return false;
  const stored = await chrome.storage.local.get({ port: "", token: "" });
  return generation === observationGeneration
    && statusModel.normalizePort(stored.port) === settings.port
    && statusModel.normalizeToken(stored.token) === settings.token;
}

function toTrackableUrl(rawUrl: string | undefined) {
  const value = String(rawUrl || "").trim();
  try {
    const url = new URL(value);
    if (url.protocol !== "http:" && url.protocol !== "https:") return "";
    return value;
  } catch {
    return "";
  }
}

function isTrackableTab(tab: WebSyncTab | undefined): tab is WebSyncTab {
  if (isPrivateTab(tab)) return false;
  return tab?.active === true && Boolean(toTrackableUrl(tab?.url));
}

function isPrivateTab(tab: WebSyncTab | undefined) {
  return tab?.incognito === true;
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

async function getActiveTrackableTab(generation: number) {
  // On closing the last window the API may reject instead of returning an unfocused window.
  const window = await chrome.windows.getLastFocused().catch(() => null);
  const focused = window && (window.focused || (!window.incognito && await toolbarHasFocus(window.id)));
  if (generation !== observationGeneration) return { tab: null, reason: "none" };
  focusedWindowId = focused ? window.id : null;
  if (!focused) return { tab: null, reason: "none" };
  if (window.incognito === true) return { tab: null, reason: "private" };
  const activeTabs = await chrome.tabs.query({ active: true, windowId: window.id });
  const activeTab = activeTabs[0];
  if (isPrivateTab(activeTab)) return { tab: null, reason: "private" };
  return isTrackableTab(activeTab) ? { tab: activeTab, reason: "" } : { tab: null, reason: "none" };
}

async function blobToDataUrl(blob: Blob) {
  const bytes = new Uint8Array(await blob.arrayBuffer());
  let binary = "";
  const chunkSize = 0x8000;
  for (let index = 0; index < bytes.length; index += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(index, index + chunkSize));
  }
  return `data:${blob.type || "image/png"};base64,${btoa(binary)}`;
}

function chromeCachedFaviconUrl(pageUrl: string) {
  const faviconUrl = new URL(chrome.runtime.getURL("/_favicon/"));
  faviconUrl.searchParams.set("pageUrl", pageUrl);
  faviconUrl.searchParams.set("size", "32");
  return faviconUrl.toString();
}

async function resolveFaviconSource(tab: WebSyncTab) {
  const raw = String(tab?.favIconUrl || "").trim();
  if (raw.startsWith("data:")) {
    return raw.length <= FAVICON_DATA_URL_MAX_CHARS ? raw : undefined;
  }

  const pageUrl = String(tab?.url || "").trim();
  if (!pageUrl.startsWith("http://") && !pageUrl.startsWith("https://")) return raw || undefined;

  const controller = new AbortController();
  activeRequest = controller;
  const timeout = setTimeout(() => controller.abort(), 2_000);
  try {
    const response = await fetch(chromeCachedFaviconUrl(pageUrl), {
      cache: "force-cache",
      signal: controller.signal,
    });
    if (!response.ok) return raw || undefined;
    const blob = await response.blob();
    if (blob.size <= 0 || blob.size > FAVICON_DATA_URL_MAX_BYTES) return raw || undefined;
    const dataUrl = await blobToDataUrl(blob);
    if (dataUrl.length > FAVICON_DATA_URL_MAX_CHARS) return raw || undefined;
    return dataUrl;
  } catch {
    return raw || undefined;
  } finally {
    clearTimeout(timeout);
    activeRequest = null;
  }
}

function writeStatus(settings: WebSyncSettings, generation: number, patch: WebSyncStatusPatch, page = "") {
  return statusModel.withPairingLock(async () => {
    if (!await pairingIsCurrent(settings, generation)) return false;
    confirmedPage = page;
    await chrome.storage.local.set(patch);
    return true;
  });
}

async function sendObservation(eventReason: WebSyncTrigger, generation: number, settings: WebSyncSettings | null) {
  if (!settings || generation !== observationGeneration) return;
  if (!settings.port || !settings.token) {
    const error = settings.port && !settings.token ? "missing-token" : "none";
    if (settings.lastStatus === "needs-config" && settings.lastErrorCode === error && !settings.webActivityPublished) return;
    await writeStatus(settings, generation, { ...statusModel.statusPatch("needs-config", error), webActivityPublished: false });
    return;
  }

  const { tab, reason } = await getActiveTrackableTab(generation);
  if (generation !== observationGeneration) return;
  const inactiveStatus = reason === "private" ? "private" : "disconnected";
  if (!tab && settings.webActivityPublished !== true) {
    if (settings.lastStatus !== "configured" && settings.lastStatus !== inactiveStatus) {
      await writeStatus(settings, generation, { lastStatus: inactiveStatus });
    }
    return;
  }

  const favicon = tab ? await resolveFaviconSource(tab) : undefined;
  if (generation !== observationGeneration) return;
  const current = await getActiveTrackableTab(generation);
  if (generation !== observationGeneration) return;
  if (tab?.id !== current.tab?.id || tab?.windowId !== current.tab?.windowId || tab?.url !== current.tab?.url) return;
  const payload: WebSyncObservation = {
    protocolVersion: PROTOCOL_VERSION,
    url: tab ? toTrackableUrl(tab.url) : "about:blank",
    incognito: false,
  };
  if (current.tab) {
    payload.title = current.tab.title;
    payload.favIconUrl = current.tab.favIconUrl === tab!.favIconUrl ? favicon : undefined;
  }
  Object.assign(payload, {
    browserClientId: settings.clientId, browserKind: browserKind(), extensionVersion: EXTENSION_VERSION,
  } satisfies WebSyncTechnical);

  const body = statusModel.observationBody(payload);
  if (body === null) {
    await writeStatus(settings, generation, statusModel.statusPatch("error", "payload-too-large"));
    return;
  }

  // Start the request while the saved pair still owns the pending-stop marker.
  // A new save can then abort the request without waiting for its response.
  let request: ReturnType<typeof postObservation> | undefined;
  await statusModel.withPairingLock(async () => {
    if (!await pairingIsCurrent(settings, generation)) return;
    confirmedPage = "";
    await chrome.storage.local.set(tab
      ? { lastStatus: "connecting", webActivityPublished: true }
      : { lastStatus: inactiveStatus });
    if (await pairingIsCurrent(settings, generation)) request = postObservation(settings, body);
  });
  if (!request) return;
  const { result, data } = await request;
  if (!tab) {
    if (result.acknowledged) await writeStatus(settings, generation, { webActivityPublished: false });
    return;
  }
  const patch = statusModel.statusPatch(result.lastStatus, result.lastErrorCode, result.lastErrorParams);
  const page = result.lastStatus === "synced" ? await statusModel.pageKey(tab, patch.lastSeenAt) : "";
  if (!await writeStatus(settings, generation, patch, page)) return;
  if (generation === observationGeneration && pendingReason === null && result.acknowledged && data?.changed === false && eventReason !== "native-retry") {
    nativeRetryTimer = setTimeout(() => {
      nativeRetryTimer = null;
      if (generation === observationGeneration) void sendActiveTab("native-retry");
    }, 1_000);
  }
}

async function postObservation(settings: WebSyncSettings, body: string) {
  const controller = new AbortController();
  activeRequest = controller;
  const timeout = setTimeout(() => controller.abort(), 5_000);
  let data: { changed?: unknown } | null = null;
  let result: BridgeResult;
  try {
    const response = await fetch(`http://127.0.0.1:${settings.port}/web-activity`, {
      method: "POST",
      headers: {
        "Authorization": `Bearer ${settings.token}`,
        "Content-Type": "application/json",
      },
      body,
      cache: "no-store",
      signal: controller.signal,
    });
    let jsonParsed = false;
    try {
      data = await response.json();
      jsonParsed = true;
    } catch (error) {
      if (controller.signal.aborted) throw error;
    }
    controller.signal.throwIfAborted();
    result = statusModel.classifyBridgeResponse(response, data, jsonParsed);
  } catch {
    result = { lastStatus: "error", lastErrorCode: "request-failed" };
  } finally {
    clearTimeout(timeout);
    activeRequest = null;
  }
  return { result, data };
}

function cancelNativeRetry() {
  if (nativeRetryTimer !== null) clearTimeout(nativeRetryTimer);
  nativeRetryTimer = null;
}

function invalidateObservation() {
  observationGeneration += 1;
  confirmedPage = "";
  pendingReason = null;
  activeRequest?.abort();
  cancelNativeRetry();
}

function sendActiveTab(eventReason: WebSyncTrigger = "refresh", interrupt = true) {
  if (pendingActiveTabTimer !== null) clearTimeout(pendingActiveTabTimer);
  pendingActiveTabTimer = null;
  if (interrupt) invalidateObservation();
  else cancelNativeRetry();
  pendingReason = eventReason;
  if (!syncPromise) {
    syncPromise = (async () => {
      while (pendingReason !== null) {
        const reason = pendingReason;
        pendingReason = null;
        const generation = observationGeneration;
        let settings;
        try {
          settings = await statusModel.withPairingLock(() => getSettings(generation));
          await sendObservation(reason, generation, settings);
        } catch {
          // A storage failure may leave no trustworthy pairing to report against.
          if (settings) await writeStatus(settings, generation, { lastStatus: "error" }).catch(() => {});
        }
      }
    })().finally(() => { syncPromise = null; });
  }
  return syncPromise;
}

function queueActiveTab(eventReason: WebSyncTrigger, invalidate = true) {
  if (invalidate) invalidateObservation();
  if (pendingActiveTabTimer !== null) return;
  pendingActiveTabTimer = setTimeout(() => {
    pendingActiveTabTimer = null;
    void sendActiveTab(eventReason, false);
  }, 200);
}

function mayBeFocused(windowId: number | undefined) {
  return focusedWindowId === undefined || windowId === undefined || windowId === focusedWindowId;
}

chrome.runtime.onInstalled.addListener(() => {
  queueActiveTab("installed");
  chrome.alarms.create("patina-active-tab-sync", { periodInMinutes: 0.5 });
});

chrome.runtime.onStartup.addListener(() => {
  queueActiveTab("startup");
  chrome.alarms.create("patina-active-tab-sync", { periodInMinutes: 0.5 });
});

chrome.tabs.onActivated.addListener((info) => {
  if (mayBeFocused(info.windowId)) queueActiveTab("tab-activated");
});
chrome.tabs.onRemoved.addListener((_tabId, info) => {
  if (mayBeFocused(info.windowId)) queueActiveTab("tab-removed");
});
chrome.windows.onRemoved.addListener((windowId) => {
  if (!mayBeFocused(windowId)) return;
  focusedWindowId = undefined;
  queueActiveTab("window-removed");
});
chrome.windows.onFocusChanged.addListener((windowId) => {
  focusedWindowId = windowId === chrome.windows.WINDOW_ID_NONE ? null : windowId;
  queueActiveTab("window-focus-changed");
});
chrome.tabs.onUpdated.addListener((_tabId, changeInfo, tab) => {
  if (!tab.active || !mayBeFocused(tab.windowId)) return;
  if ("url" in changeInfo || changeInfo.status === "loading") queueActiveTab("navigation");
  else if ("title" in changeInfo || changeInfo.status === "complete" || "favIconUrl" in changeInfo) {
    queueActiveTab("metadata", false);
  }
});

chrome.alarms.onAlarm.addListener((alarm) => {
  if (alarm.name === "patina-active-tab-sync") queueActiveTab("periodic", false);
});

chrome.storage.onChanged.addListener((changes, areaName) => {
  if (areaName !== "local") return;
  if (["port", "token"].some((key) => changes[key] && changes[key].oldValue !== changes[key].newValue)) {
    queueActiveTab("settings-changed");
  }
});

chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  if (message?.type === "patina-popup-changed") {
    queueActiveTab("window-focus-changed");
    sendResponse({ ok: true });
    return true;
  }
  if (message?.type === "patina-confirm-page") {
    sendResponse({ ok: confirmedPage !== "" && message.key === confirmedPage });
    return true;
  }
  if (message?.type === "patina-send-active-tab") {
    void sendActiveTab("manual").then(() => sendResponse({ ok: true }));
    return true;
  }
  return false;
});

queueActiveTab("startup");
