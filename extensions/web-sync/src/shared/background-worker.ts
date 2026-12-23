// Each generated background script starts with exactly one target adapter.
declare const adapter: WebSyncAdapter;
const api = adapter.api;
const statusModel = globalThis.PatinaStatus;

// The 200 ms coalescing window and the one-shot native retry have independent deadlines.
let pendingActiveTabTimer: number | null = null;
let nativeRetryTimer: number | null = null;
let focusedWindowId: number | null | undefined;
let observationGeneration = 0;
let confirmedPage = "";
// Keep only the most recent digest in memory. Periodically resend so a desktop
// cache reset or recording policy change never needs a browser restart.
let sentIcon: { key: string; at: number } | undefined;
const ICON_RESEND_MS = 5 * 60_000;
let pendingReason: WebSyncTrigger | null = null;
let syncPromise: Promise<void> | null = null;
let activeRequest: AbortController | null = null;

async function getSettings(generation: number): Promise<WebSyncSettings | null> {
  const stored = await api.storage.local.get(null);
  if (generation !== observationGeneration) return null;
  const migration = statusModel.normalizeStoredState(stored);
  const clientId = String(stored.clientId || "").trim() || crypto.randomUUID();
  if (clientId !== stored.clientId) migration.patch.clientId = clientId;
  if (Object.keys(migration.patch).length) await api.storage.local.set(migration.patch);
  if (migration.removeKeys.length) await api.storage.local.remove(migration.removeKeys);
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
  const stored = await api.storage.local.get({ port: "", token: "" });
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

async function getActiveTrackableTab(generation: number) {
  // On closing the last window the API may reject instead of returning an unfocused window.
  const window = await api.windows.getLastFocused().catch(() => null);
  const focused = window && (window.focused || (!window.incognito && await adapter.toolbarHasFocus?.(window.id)));
  if (generation !== observationGeneration) return { tab: null, reason: "none" };
  focusedWindowId = focused ? window.id : null;
  if (!focused) return { tab: null, reason: "none" };
  if (window.incognito === true) return { tab: null, reason: "private" };
  const activeTabs = await api.tabs.query({ active: true, windowId: window.id });
  const activeTab = activeTabs[0];
  if (isPrivateTab(activeTab)) return { tab: null, reason: "private" };
  return isTrackableTab(activeTab) ? { tab: activeTab, reason: "" } : { tab: null, reason: "none" };
}

function writeStatus(settings: WebSyncSettings, generation: number, patch: WebSyncStatusPatch, page = "") {
  return statusModel.withPairingLock(async () => {
    if (!await pairingIsCurrent(settings, generation)) return false;
    confirmedPage = page;
    await api.storage.local.set(patch);
    return true;
  });
}

async function sendObservation(eventReason: WebSyncTrigger, generation: number, settings: WebSyncSettings | null) {
  if (!settings || generation !== observationGeneration) return;
  if (!settings.port || !settings.token) {
    sentIcon = undefined;
    const error = settings.port && !settings.token ? "missing-token" : "none";
    if (settings.lastStatus === "needs-config" && settings.lastErrorCode === error && !settings.webActivityPublished) return;
    await writeStatus(settings, generation, { ...statusModel.statusPatch("needs-config", error), webActivityPublished: false });
    return;
  }

  const { tab, reason } = await getActiveTrackableTab(generation);
  if (generation !== observationGeneration) return;
  const inactiveStatus = reason === "private" ? "private" : "disconnected";
  if (!tab) sentIcon = undefined;
  if (!tab && settings.webActivityPublished !== true) {
    if (settings.lastStatus !== "configured" && settings.lastStatus !== inactiveStatus) {
      await writeStatus(settings, generation, { lastStatus: inactiveStatus });
    }
    return;
  }

  const controller = new AbortController();
  activeRequest = controller;
  const timeout = setTimeout(() => controller.abort(), 2_000);
  let prepared;
  try {
    prepared = await adapter.prepare(tab, settings.clientId, controller.signal);
  } finally {
    clearTimeout(timeout);
    activeRequest = null;
  }
  if (generation !== observationGeneration) return;
  const image = tab ? prepared.favicon(tab) : undefined;
  const key = image && tab?.url ? await statusModel.iconKey(tab.url, image).catch(() => "") : "";
  if (generation !== observationGeneration) return;
  const current = await getActiveTrackableTab(generation);
  if (generation !== observationGeneration) return;
  if (tab?.id !== current.tab?.id || tab?.windowId !== current.tab?.windowId || tab?.url !== current.tab?.url) return;
  const age = sentIcon ? Date.now() - sentIcon.at : -1;
  const repeated = sentIcon?.key === key && age >= 0 && age < ICON_RESEND_MS;
  const observation = statusModel.observationBody(current.tab ? {
    url: toTrackableUrl(current.tab.url),
    title: current.tab.title,
    favIconUrl: repeated ? undefined : prepared.favicon(current.tab),
  } : null, prepared.technical);
  if (observation === null) {
    await writeStatus(settings, generation, statusModel.statusPatch("error", "payload-too-large"));
    return;
  }

  // Start the request while the saved pair still owns the pending-stop marker.
  // A new save can then abort the request without waiting for its response.
  let request: ReturnType<typeof postObservation> | undefined;
  await statusModel.withPairingLock(async () => {
    if (!await pairingIsCurrent(settings, generation)) return;
    confirmedPage = "";
    await api.storage.local.set(tab
      ? { lastStatus: "connecting", webActivityPublished: true }
      : { lastStatus: inactiveStatus });
    if (await pairingIsCurrent(settings, generation)) request = postObservation(settings, observation.body);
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
  if (generation !== observationGeneration) return;
  if (result.lastStatus === "synced" && observation.includesIcon && key) {
    sentIcon = { key, at: patch.lastSeenAt };
  } else if (!repeated || !result.acknowledged || result.lastStatus === "foreground-mismatch") {
    sentIcon = undefined;
  }
  if (pendingReason === null && result.acknowledged && data?.changed === false && eventReason !== "native-retry") {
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

function invalidateObservation(reason: WebSyncTrigger) {
  observationGeneration += 1;
  confirmedPage = "";
  if (reason !== "navigation" && reason !== "native-retry") sentIcon = undefined;
  pendingReason = null;
  activeRequest?.abort();
  cancelNativeRetry();
}

function sendActiveTab(eventReason: WebSyncTrigger = "refresh", interrupt = true) {
  if (pendingActiveTabTimer !== null) clearTimeout(pendingActiveTabTimer);
  pendingActiveTabTimer = null;
  if (interrupt) invalidateObservation(eventReason);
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
  if (invalidate) invalidateObservation(eventReason);
  if (pendingActiveTabTimer !== null) return;
  pendingActiveTabTimer = setTimeout(() => {
    pendingActiveTabTimer = null;
    void sendActiveTab(eventReason, false);
  }, 200);
}

function mayBeFocused(windowId: number | undefined) {
  return focusedWindowId === undefined || windowId === undefined || windowId === focusedWindowId;
}

api.runtime.onInstalled.addListener(() => {
  queueActiveTab("installed");
  api.alarms.create("patina-active-tab-sync", { periodInMinutes: 0.5 });
});

api.runtime.onStartup.addListener(() => {
  queueActiveTab("startup");
  api.alarms.create("patina-active-tab-sync", { periodInMinutes: 0.5 });
});

api.tabs.onActivated.addListener((info) => {
  if (mayBeFocused(info.windowId)) queueActiveTab("tab-activated");
});
api.tabs.onRemoved.addListener((_tabId, info) => {
  if (mayBeFocused(info.windowId)) queueActiveTab("tab-removed");
});
api.windows.onRemoved.addListener((windowId) => {
  if (!mayBeFocused(windowId)) return;
  focusedWindowId = undefined;
  queueActiveTab("window-removed");
});
api.windows.onFocusChanged.addListener((windowId) => {
  focusedWindowId = windowId === api.windows.WINDOW_ID_NONE ? null : windowId;
  queueActiveTab("window-focus-changed");
});
api.tabs.onUpdated.addListener((_tabId, changeInfo, tab) => {
  if (!tab.active || !mayBeFocused(tab.windowId)) return;
  if ("url" in changeInfo || changeInfo.status === "loading") queueActiveTab("navigation");
  else if ("title" in changeInfo || changeInfo.status === "complete" || "favIconUrl" in changeInfo) {
    queueActiveTab("metadata", false);
  }
});

api.alarms.onAlarm.addListener((alarm) => {
  if (alarm.name === "patina-active-tab-sync") queueActiveTab("periodic", false);
});

api.storage.onChanged.addListener((changes, areaName) => {
  if (areaName !== "local") return;
  if (["port", "token"].some((key) => changes[key] && changes[key].oldValue !== changes[key].newValue)) {
    queueActiveTab("settings-changed");
  }
});

adapter.listen({
  sendActiveTab,
  queueActiveTab,
  confirmPage: (key) => confirmedPage !== "" && key === confirmedPage,
});
queueActiveTab("startup");
