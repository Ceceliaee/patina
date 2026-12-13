// Target copies are generated from this shared source.
const DEFAULT_PORT = "12345";
const platform = globalThis.PatinaPlatform;
const i18n = globalThis.PatinaI18n;
const statusModel = globalThis.PatinaStatus;

const form = document.querySelector<HTMLFormElement>("#options-form")!;
const portInput = document.querySelector<HTMLInputElement>("#port")!;
const tokenInput = document.querySelector<HTMLInputElement>("#token")!;
const statusText = document.querySelector<HTMLElement>("#status")!;
const saveButton = form.querySelector<HTMLButtonElement>('button[type="submit"]')!;
const saveStatus = document.querySelector<HTMLElement>("#save-status")!;
const reloadButton = document.querySelector<HTMLButtonElement>("#reload")!;
const toggleTokenButton = document.querySelector<HTMLButtonElement>("#toggle-token")!;
const languageButton = document.querySelector<HTMLButtonElement>("#language-button")!;
const languageMenu = document.querySelector<HTMLElement>("#language-menu")!;
const languageOptions = Array.from(document.querySelectorAll<HTMLButtonElement>("[data-language-option]"));

let currentLanguage: WebSyncLocale = "zh-CN";
let currentSettings: StoredSettings | null = null;
let pendingPair: { port: string; token: string } | null = null;
let edits = 0;
let notice: MessageKey | "" = "";

function samePair(left: WebSyncPair, right: WebSyncPair) {
  return statusModel.normalizePort(left.port) === statusModel.normalizePort(right.port)
    && statusModel.normalizeToken(left.token) === statusModel.normalizeToken(right.token);
}

function setStatus(label: string, tone = "neutral", state = "") {
  if (statusText.textContent !== label) statusText.textContent = label;
  statusText.dataset.tone = tone;
  statusText.dataset.state = state;
}

const errorMessageKeys: Record<Exclude<ErrorCode, "none">, MessageKey> = {
  "invalid-token": "error.invalidToken",
  "missing-token": "error.missingToken",
  "web-recording-disabled": "error.webRecordingDisabled",
  "http-error": "error.httpError",
  "invalid-response": "error.invalidResponse",
  "service-rejected": "error.serviceRejected",
  "request-failed": "error.requestFailed",
  "payload-too-large": "error.payloadTooLarge",
  "unknown-service-error": "error.unknownService",
};

function statusView(settings: StoredSettings) {
  if (!statusModel.normalizePort(settings.port) || !statusModel.normalizeToken(settings.token)) {
    return { label: i18n.message(currentLanguage, "status.needsConfig"), tone: "neutral", code: "needs-config" };
  }
  const errorKey = settings.lastErrorCode === "none" ? undefined : errorMessageKeys[settings.lastErrorCode];
  if (errorKey) {
    const params = settings.lastErrorCode === "http-error"
      ? { httpStatus: settings.lastErrorParams?.httpStatus || "?" }
      : {};
    return {
      label: i18n.message(currentLanguage, errorKey, params),
      tone: settings.lastErrorCode === "web-recording-disabled" ? "neutral" : "danger",
      code: settings.lastStatus,
    };
  }
  const views: Record<StatusCode, [MessageKey, string]> = {
    synced: ["status.synced", "success"],
    connected: ["status.connected", "neutral"],
    "foreground-mismatch": ["status.foregroundMismatch", "neutral"],
    connecting: ["status.connecting", "neutral"],
    configured: ["status.configured", "neutral"],
    "needs-config": ["status.needsConfig", "danger"],
    disconnected: ["status.disconnected", "neutral"],
    private: ["status.private", "neutral"],
    disabled: ["status.disabled", "neutral"],
    error: ["status.error", "danger"],
  };
  const [key, tone] = views[settings.lastStatus] || views.disabled;
  return { label: i18n.message(currentLanguage, key), tone, code: settings.lastStatus };
}

function renderStatus() {
  if (!currentSettings) return;
  const view = statusView(currentSettings);
  setStatus(view.label, view.tone, view.code);
}

function showNotice(key: MessageKey | "") {
  notice = key;
  const blocked = key === "options.conflict" || key === "error.loadFailed";
  reloadButton.hidden = !blocked;
  saveButton.disabled = blocked || !currentSettings || Boolean(pendingPair);
  saveStatus.dataset.tone = blocked || key.startsWith("error.") ? "danger" : "neutral";
  const label = key ? i18n.message(currentLanguage, key) : "";
  if (saveStatus.textContent !== label) saveStatus.textContent = label;
}

// A storage event can report another page's edit while an awaited write is pending.
function hasPairingConflict() {
  return notice === "options.conflict";
}

function setTokenVisibility(visible: boolean) {
  tokenInput.type = visible ? "text" : "password";
  toggleTokenButton.dataset.visible = String(visible);
  toggleTokenButton.setAttribute("aria-label", i18n.message(currentLanguage, visible ? "options.hideToken" : "options.showToken"));
  toggleTokenButton.setAttribute("aria-pressed", String(visible));
}

function applyLanguage() {
  currentLanguage = i18n.applyDocument(currentLanguage);
  languageButton.setAttribute("aria-label", i18n.message(currentLanguage, "options.languageMenuLabel"));
  languageOptions.forEach((option) => {
    const selected = i18n.normalizeLocale(option.dataset.languageOption) === currentLanguage;
    option.setAttribute("aria-checked", String(selected));
    option.tabIndex = selected ? 0 : -1;
  });
  setTokenVisibility(tokenInput.type === "text");
  renderStatus();
  showNotice(notice);
}

function fillForm() {
  if (!currentSettings) return;
  const { port, token } = currentSettings;
  const firstRun = port === undefined && token === undefined;
  portInput.value = firstRun ? DEFAULT_PORT : statusModel.normalizePort(port);
  tokenInput.value = portInput.value ? statusModel.normalizeToken(token) : "";
  portInput.disabled = tokenInput.disabled = false;
  setTokenVisibility(false);
  edits = 0;
}

async function loadSettings() {
  try {
    const stored = await platform.storageGet(null);
    const migration = statusModel.normalizeStoredState(stored);
    currentSettings = migration.state;
    currentLanguage = i18n.normalizeLocale(stored.language);
    fillForm();
    applyLanguage();
    const patch: SettingsPatch = migration.removeKeys.length ? migration.patch : {};
    if (stored.language !== undefined && currentLanguage !== stored.language) patch.language = currentLanguage;
    if (Object.keys(patch).length) await platform.storageSet(patch);
    if (migration.removeKeys.length) await platform.storageRemove(migration.removeKeys);
  } catch {
    showNotice("error.loadFailed");
  }
}

async function save() {
  if (saveButton.disabled) return;
  const port = statusModel.normalizePort(portInput.value);
  const token = statusModel.normalizeToken(tokenInput.value);
  if (token && portInput.value.trim() && !port) {
    showNotice("error.invalidPort");
    portInput.focus();
    return;
  }
  const disconnect = !port || !token;
  const pair = disconnect ? { port: "", token: "" } : { port, token };
  const submittedEdits = edits;
  pendingPair = pair;
  showNotice("status.saving");
  try {
    const committed = await statusModel.withPairingLock(async () => {
      const stored = await platform.storageGet(["port", "token"]);
      if (!currentSettings || !samePair(stored, currentSettings) || hasPairingConflict()) {
        showNotice("options.conflict");
        return;
      }
      if (disconnect || !samePair(pair, stored)) {
        const patch = {
          ...pair, webActivityPublished: false,
          ...statusModel.statusPatch(disconnect ? "needs-config" : "configured"),
        };
        await platform.storageSet(patch);
        if (hasPairingConflict()) return;
        // onChanged may already have delivered the new pair and a newer status.
        if (disconnect || !samePair(currentSettings, pair)) Object.assign(currentSettings, patch);
      }
      return true;
    });
    if (!committed) return;
    if (edits === submittedEdits) {
      fillForm();
      showNotice(disconnect ? "options.unpaired" : "options.saved");
    }
    renderStatus();
  } catch {
    if (!hasPairingConflict()) showNotice("error.saveFailed");
  } finally {
    pendingPair = null;
    showNotice(notice);
  }
}

function focusedLanguageOption() {
  return languageOptions.find((option) => option.tabIndex === 0) || languageOptions[0];
}

function focusLanguageOption(index: number) {
  const normalizedIndex = (index + languageOptions.length) % languageOptions.length;
  languageOptions.forEach((option, optionIndex) => { option.tabIndex = optionIndex === normalizedIndex ? 0 : -1; });
  languageOptions[normalizedIndex].focus();
}

function setLanguageMenuOpen(open: boolean, { restoreFocus = false } = {}) {
  languageMenu.hidden = !open;
  languageButton.setAttribute("aria-expanded", String(open));
  if (open) {
    const selectedIndex = Math.max(0, languageOptions.findIndex((option) => option.getAttribute("aria-checked") === "true"));
    focusLanguageOption(selectedIndex);
  } else if (restoreFocus) {
    languageButton.focus();
  }
}

async function selectLanguage(option: HTMLButtonElement) {
  const language = i18n.normalizeLocale(option.dataset.languageOption);
  setLanguageMenuOpen(false, { restoreFocus: true });
  try {
    await platform.storageSet({ language });
    currentLanguage = language;
    applyLanguage();
  } catch {
    if (reloadButton.hidden) showNotice("error.languageFailed");
  }
}

form.addEventListener("submit", (event) => { event.preventDefault(); void save(); });
form.addEventListener("input", () => {
  edits += 1;
  if (reloadButton.hidden) showNotice("options.unsaved");
});
reloadButton.addEventListener("click", () => window.location.reload());
toggleTokenButton.addEventListener("click", () => setTokenVisibility(tokenInput.type === "password"));
languageButton.addEventListener("click", () => setLanguageMenuOpen(Boolean(languageMenu.hidden)));
languageMenu.addEventListener("click", (event) => {
  const option = event.target instanceof Element && event.target.closest<HTMLButtonElement>("[data-language-option]");
  if (option) void selectLanguage(option);
});
languageMenu.addEventListener("keydown", (event) => {
  const index = Math.max(0, languageOptions.findIndex((option) => option === document.activeElement));
  if (event.key === "ArrowDown") { event.preventDefault(); focusLanguageOption(index + 1); }
  else if (event.key === "ArrowUp") { event.preventDefault(); focusLanguageOption(index - 1); }
  else if (event.key === "Home") { event.preventDefault(); focusLanguageOption(0); }
  else if (event.key === "End") { event.preventDefault(); focusLanguageOption(languageOptions.length - 1); }
  else if (event.key === "Escape") { event.preventDefault(); setLanguageMenuOpen(false, { restoreFocus: true }); }
  else if (event.key === "Enter" || event.key === " ") {
    event.preventDefault();
    void selectLanguage(focusedLanguageOption());
  } else if (event.key === "Tab") setLanguageMenuOpen(false);
});
document.addEventListener("click", (event) => {
  if (!languageMenu.hidden && event.target instanceof Element && !event.target.closest(".language-control")) setLanguageMenuOpen(false);
});

platform.onStorageChanged((changes, areaName) => {
  if (areaName !== "local" || !currentSettings) return;
  const previous = currentSettings;
  const updated = { ...previous };
  for (const [key, change] of Object.entries(changes)) updated[key] = change.newValue;
  currentSettings = statusModel.normalizeStoredState(updated).state;
  if (!samePair(previous, currentSettings) && !(pendingPair && samePair(pendingPair, currentSettings))) {
    if (edits || pendingPair) showNotice("options.conflict");
    else {
      fillForm();
      showNotice("");
    }
  }
  if (changes.language) {
    currentLanguage = i18n.normalizeLocale(currentSettings.language);
    applyLanguage();
  } else {
    renderStatus();
  }
});

void statusModel.withPairingLock(loadSettings).catch(() => showNotice("error.loadFailed"));
