// Target copies are generated from this shared source.
const platform = globalThis.PatinaPlatform;
const i18n = globalThis.PatinaI18n;
const statusModel = globalThis.PatinaStatus;
const statusBadge = document.querySelector<HTMLElement>("#status-badge")!;
const tabLabel = document.querySelector<HTMLElement>("#tab-label")!;
const tabTitle = document.querySelector<HTMLElement>("#tab-title")!;
const tabUrl = document.querySelector<HTMLElement>("#tab-url")!;
const optionsButton = document.querySelector<HTMLButtonElement>("#options")!;
const sendTabButton = document.querySelector<HTMLButtonElement>("#send-tab")!;
let renderVersion = 0;
platform.observeToolbarFocus();

async function readSettings() {
  const stored = await platform.storageGet(null);
  const migration = statusModel.normalizeStoredState(stored);
  const language = i18n.normalizeLocale(stored.language);
  const patch: SettingsPatch = migration.removeKeys.length ? migration.patch : {};
  if (stored.language !== undefined && language !== stored.language) patch.language = language;
  if (Object.keys(patch).length > 0) await platform.storageSet(patch);
  if (migration.removeKeys.length > 0) await platform.storageRemove(migration.removeKeys);
  return { ...migration.state, language };
}

function hasConfig(settings: WebSyncPair) {
  return Boolean(statusModel.normalizePort(settings.port) && statusModel.normalizeToken(settings.token));
}

function isTrackableUrl(url: string | undefined): url is string {
  return String(url || "").startsWith("http://") || String(url || "").startsWith("https://");
}

function formatDomain(url: string) {
  try { return new URL(url).hostname; } catch { return ""; }
}

function statusView(settings: StoredSettings, locale: WebSyncLocale) {
  if (!hasConfig(settings) || settings.lastStatus === "needs-config") {
    return { badge: i18n.message(locale, "status.needsConfig"), tone: "danger", canSync: false };
  }
  const views: Record<Exclude<StatusCode, "needs-config">, [MessageKey, string]> = {
    synced: ["status.synced", "success"], connected: ["status.connected", "neutral"],
    "foreground-mismatch": ["status.foregroundMismatch", "neutral"], connecting: ["status.connecting", "neutral"],
    configured: ["status.configured", "neutral"], disabled: ["status.disabled", "neutral"],
    disconnected: ["status.disconnected", "neutral"], private: ["popup.privateBadge", "neutral"],
    error: ["status.error", "danger"],
  };
  const [key, tone] = views[settings.lastStatus] || views.configured;
  return { badge: i18n.message(locale, key), tone, canSync: true };
}

function showReadError(locale: WebSyncLocale, message: MessageKey) {
  i18n.applyDocument(locale);
  statusBadge.textContent = i18n.message(locale, "status.error");
  statusBadge.dataset.tone = "danger";
  tabLabel.textContent = i18n.message(locale, "popup.currentPageLabel");
  tabTitle.textContent = i18n.message(locale, message);
  tabUrl.textContent = "";
  sendTabButton.textContent = i18n.message(locale, "options.reload");
  sendTabButton.dataset.mode = "reload";
  sendTabButton.disabled = false;
  optionsButton.textContent = i18n.message(locale, "popup.settings");
}

async function render(send = false) {
  const version = ++renderVersion;
  let settings;
  try {
    settings = await statusModel.withPairingLock(readSettings);
  } catch {
    if (version === renderVersion) showReadError(i18n.normalizeLocale(document.documentElement.lang), "error.loadFailed");
    return;
  }
  if (version !== renderVersion) return;
  let activeTab;
  try {
    [activeTab] = await platform.queryTabs({ active: true, lastFocusedWindow: true });
  } catch {
    if (version === renderVersion) showReadError(settings.language, "error.unknownService");
    return;
  }
  if (version !== renderVersion) return;
  const privateTab = activeTab?.incognito === true;
  const activeUrl = privateTab ? undefined : activeTab?.url;
  const trackable = isTrackableUrl(activeUrl);
  const configured = hasConfig(settings);
  const blockedByPage = Boolean(configured && !trackable);
  if (send && configured && trackable && settings.lastStatus !== "needs-config") {
    statusBadge.textContent = i18n.message(settings.language, "status.connecting");
    statusBadge.dataset.tone = "neutral";
    try {
      await platform.sendMessage({ type: "patina-send-active-tab" });
      if (version === renderVersion) await render();
    } catch {
      if (version === renderVersion) showReadError(settings.language, "error.unknownService");
    }
    return;
  }
  if (configured && trackable && settings.lastStatus === "synced") {
    // Storage describes the last response. Only the live worker can confirm
    // that it still applies to this page, including after a background restart.
    try {
      const key = await statusModel.pageKey(activeTab, settings.lastSeenAt);
      if (!key || !(await platform.sendMessage({ type: "patina-confirm-page", key }))?.ok) {
        settings.lastStatus = "configured";
      }
    } catch {
      settings.lastStatus = "configured";
    }
  }
  if (version !== renderVersion) return;
  const locale = i18n.applyDocument(settings.language);
  const view = statusView(settings, locale);

  statusBadge.textContent = privateTab && configured
    ? i18n.message(locale, "popup.privateBadge")
    : blockedByPage ? i18n.message(locale, "status.error") : view.badge;
  statusBadge.dataset.tone = blockedByPage ? "neutral" : view.tone;
  tabTitle.textContent = privateTab
    ? i18n.message(locale, "popup.privateHelp")
    : trackable ? formatDomain(activeUrl) : (activeTab?.title || i18n.message(locale, "popup.noActivePage"));
  tabUrl.textContent = privateTab ? "" : trackable ? (activeTab?.title || "") : i18n.message(locale, "popup.httpOnly");
  sendTabButton.textContent = i18n.message(locale, view.canSync ? "popup.syncCurrentPage" : "popup.completeSetup");
  sendTabButton.disabled = Boolean(configured && !trackable);
  sendTabButton.dataset.mode = view.canSync ? "sync" : "options";
  tabLabel.textContent = i18n.message(locale, "popup.currentPageLabel");
  optionsButton.textContent = i18n.message(locale, "popup.settings");
}

optionsButton.addEventListener("click", () => { void platform.openOptionsPage(); });
sendTabButton.addEventListener("click", async () => {
  if (sendTabButton.disabled) return;
  if (sendTabButton.dataset.mode === "options") { void platform.openOptionsPage(); return; }
  sendTabButton.disabled = true;
  await render(sendTabButton.dataset.mode === "sync");
});
platform.onPageChanged(() => {
  if (statusBadge.dataset.tone === "success") {
    statusBadge.textContent = i18n.message(i18n.normalizeLocale(document.documentElement.lang), "status.configured");
    statusBadge.dataset.tone = "neutral";
  }
  void render();
});
platform.onStorageChanged((changes, areaName) => {
  if (areaName !== "local") return;
  if (["port", "token", "language", "lastStatus", "lastSeenAt", "lastErrorCode", "lastErrorParams", "statusSchemaVersion"]
    .some((key) => changes[key])) void render();
});

void render();
