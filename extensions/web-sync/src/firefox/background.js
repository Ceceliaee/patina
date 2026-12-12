const PROTOCOL_VERSION = 1;
const statusModel = globalThis.PatinaStatus;
const EXTENSION_VERSION = browser.runtime.getManifest().version;
const FAVICON_URL_MAX_CHARS = 8192;

// The 200 ms coalescing window and the one-shot native retry have independent deadlines.
let pendingActiveTabTimer = null;
let nativeRetryTimer = null;
let focusedWindowId;
let observationGeneration = 0;
let pendingReason = null;
let syncPromise = null;
let activeRequest = null;

function browserKind() {
  const ua = navigator.userAgent.toLowerCase();
  if (ua.includes("zen")) return "zen";
  if (ua.includes("floorp")) return "floorp";
  if (ua.includes("iceweasel")) return "iceweasel";
  return "firefox";
}

async function getSettings(generation) {
  const stored = await browser.storage.local.get(null);
  if (generation !== observationGeneration) return null;
  const migration = statusModel.normalizeStoredState(stored);
  const clientId = String(stored.clientId || "").trim() || crypto.randomUUID();
  if (clientId !== stored.clientId) migration.patch.clientId = clientId;
  if (Object.keys(migration.patch).length) await browser.storage.local.set(migration.patch);
  if (migration.removeKeys.length) await browser.storage.local.remove(migration.removeKeys);
  return {
    ...migration.state,
    clientId,
    port: statusModel.normalizePort(stored.port),
    token: statusModel.normalizeToken(stored.token),
  };
}

// Storage can already contain the newly saved pair before onChanged reaches us.
async function pairingIsCurrent(settings, generation) {
  if (generation !== observationGeneration) return false;
  const stored = await browser.storage.local.get({ port: "", token: "" });
  return generation === observationGeneration
    && statusModel.normalizePort(stored.port) === settings.port
    && statusModel.normalizeToken(stored.token) === settings.token;
}

function toTrackableUrl(rawUrl) {
  const value = String(rawUrl || "").trim();
  try {
    const url = new URL(value);
    if (url.protocol !== "http:" && url.protocol !== "https:") return "";
    return value;
  } catch {
    return "";
  }
}

function isTrackableTab(tab) {
  if (isPrivateTab(tab)) return false;
  return tab?.active === true && Boolean(toTrackableUrl(tab?.url));
}

function isPrivateTab(tab) {
  return tab?.incognito === true;
}

async function getActiveTrackableTab(generation) {
  // On closing the last window the API may reject instead of returning an unfocused window.
  const window = await browser.windows.getLastFocused().catch(() => null);
  if (generation === observationGeneration) focusedWindowId = window?.focused ? window.id : null;
  if (!window?.focused) return { tab: null, reason: "none" };
  if (window.incognito === true) return { tab: null, reason: "private" };
  const activeTabs = await browser.tabs.query({ active: true, windowId: window.id });
  const activeTab = activeTabs[0];
  if (isPrivateTab(activeTab)) return { tab: null, reason: "private" };
  return isTrackableTab(activeTab) ? { tab: activeTab, reason: "" } : { tab: null, reason: "none" };
}

function resolveFaviconSource(tab) {
  const raw = String(tab?.favIconUrl || "").trim();
  if (!raw) return undefined;
  if (raw.length > FAVICON_URL_MAX_CHARS) return undefined;
  return raw;
}

async function allowsTechnicalData() {
  // A stalled permission lookup must not hold the worker or grant consent.
  const controller = new AbortController();
  activeRequest = controller;
  const timeout = setTimeout(() => controller.abort(), 2_000);
  try {
    const permissions = await Promise.race([
      browser.permissions.getAll(),
      new Promise((resolve) => controller.signal.addEventListener("abort", () => resolve(null), { once: true })),
    ]);
    return permissions?.data_collection?.includes("technicalAndInteraction") === true;
  } catch {
    return false;
  } finally {
    clearTimeout(timeout);
    activeRequest = null;
  }
}

function writeStatus(settings, generation, patch) {
  return statusModel.withPairingLock(async () => {
    if (!await pairingIsCurrent(settings, generation)) return false;
    await browser.storage.local.set(patch);
    return true;
  });
}

async function sendObservation(eventReason, generation, settings) {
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

  const technical = await allowsTechnicalData();
  if (generation !== observationGeneration) return;
  const current = await getActiveTrackableTab(generation);
  if (generation !== observationGeneration) return;
  if (tab?.id !== current.tab?.id || tab?.windowId !== current.tab?.windowId || tab?.url !== current.tab?.url) return;
  const payload = {
    protocolVersion: PROTOCOL_VERSION,
    url: tab ? toTrackableUrl(tab.url) : "about:blank",
    incognito: false,
  };
  if (current.tab) {
    payload.title = current.tab.title;
    payload.favIconUrl = resolveFaviconSource(current.tab);
  }
  if (technical) Object.assign(payload, {
    browserClientId: settings.clientId, browserKind: browserKind(), extensionVersion: EXTENSION_VERSION,
  });

  // Start the request while the saved pair still owns the pending-stop marker.
  // A new save can then abort the request without waiting for its response.
  let request;
  await statusModel.withPairingLock(async () => {
    if (!await pairingIsCurrent(settings, generation)) return;
    await browser.storage.local.set(tab
      ? { lastStatus: "connecting", webActivityPublished: true }
      : { lastStatus: inactiveStatus });
    if (await pairingIsCurrent(settings, generation)) request = postObservation(settings, payload);
  });
  if (!request) return;
  const { result, data } = await request;
  if (!tab) {
    if (result.acknowledged) await writeStatus(settings, generation, { webActivityPublished: false });
    return;
  }
  const patch = statusModel.statusPatch(result.lastStatus, result.lastErrorCode, result.lastErrorParams);
  if (!await writeStatus(settings, generation, patch)) return;
  if (generation === observationGeneration && pendingReason === null && result.acknowledged && data?.changed === false && eventReason !== "native-retry") {
    nativeRetryTimer = setTimeout(() => {
      nativeRetryTimer = null;
      if (generation === observationGeneration) void sendActiveTab("native-retry");
    }, 1_000);
  }
}

async function postObservation(settings, payload) {
  const controller = new AbortController();
  activeRequest = controller;
  const timeout = setTimeout(() => controller.abort(), 5_000);
  let data = null;
  let result;
  try {
    const response = await fetch(`http://127.0.0.1:${settings.port}/web-activity`, {
      method: "POST",
      headers: {
        "Authorization": `Bearer ${settings.token}`,
        "Content-Type": "application/json",
      },
      body: JSON.stringify(payload),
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
  pendingReason = null;
  activeRequest?.abort();
  cancelNativeRetry();
}

function sendActiveTab(eventReason = "refresh", interrupt = true) {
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

function queueActiveTab(eventReason, invalidate = true) {
  if (invalidate) invalidateObservation();
  if (pendingActiveTabTimer !== null) return;
  pendingActiveTabTimer = setTimeout(() => {
    pendingActiveTabTimer = null;
    void sendActiveTab(eventReason, false);
  }, 200);
}

function mayBeFocused(windowId) {
  return focusedWindowId === undefined || windowId === undefined || windowId === focusedWindowId;
}

browser.runtime.onInstalled.addListener(() => {
  queueActiveTab("installed");
  browser.alarms.create("patina-active-tab-sync", { periodInMinutes: 0.5 });
});

browser.runtime.onStartup.addListener(() => {
  queueActiveTab("startup");
  browser.alarms.create("patina-active-tab-sync", { periodInMinutes: 0.5 });
});

browser.tabs.onActivated.addListener((info) => {
  if (mayBeFocused(info.windowId)) queueActiveTab("tab-activated");
});
browser.tabs.onRemoved.addListener((_tabId, info) => {
  if (mayBeFocused(info.windowId)) queueActiveTab("tab-removed");
});
browser.windows.onRemoved.addListener((windowId) => {
  if (!mayBeFocused(windowId)) return;
  focusedWindowId = undefined;
  queueActiveTab("window-removed");
});
browser.windows.onFocusChanged.addListener((windowId) => {
  focusedWindowId = windowId === browser.windows.WINDOW_ID_NONE ? null : windowId;
  queueActiveTab("window-focus-changed");
});
browser.tabs.onUpdated.addListener((_tabId, changeInfo, tab) => {
  if (!tab.active || !mayBeFocused(tab.windowId)) return;
  if ("url" in changeInfo) queueActiveTab("navigation");
  else if ("title" in changeInfo || changeInfo.status === "complete" || "favIconUrl" in changeInfo) {
    queueActiveTab("metadata", false);
  }
});

browser.alarms.onAlarm.addListener((alarm) => {
  if (alarm.name === "patina-active-tab-sync") queueActiveTab("periodic", false);
});

browser.storage.onChanged.addListener((changes, areaName) => {
  if (areaName !== "local") return;
  if (["port", "token"].some((key) => changes[key] && changes[key].oldValue !== changes[key].newValue)) {
    queueActiveTab("settings-changed");
  }
});

// A permission change invalidates even a consent result already read in flight.
browser.permissions.onRemoved?.addListener(() => queueActiveTab("permission-changed"));
browser.permissions.onAdded?.addListener(() => queueActiveTab("permission-changed"));

browser.runtime.onMessage.addListener((message) => {
  if (message?.type === "patina-send-active-tab") {
    return sendActiveTab("manual").then(() => ({ ok: true }));
  }
  return false;
});

queueActiveTab("startup");
