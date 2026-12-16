import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { runInContext } from "node:vm";
import { JSDOM } from "jsdom";
import { localeRegistry, SUPPORTED_LOCALES } from "../locales/registry.ts";
import { prepareTarget } from "./runtime.ts";

const REPO_ROOT = dirname(dirname(fileURLToPath(import.meta.url)));
const TARGETS = ["chromium", "firefox"] as const;
const roots = {
  chromium: await prepareTarget("chromium"),
  firefox: await prepareTarget("firefox"),
};

// DOM events and asynchronous storage writes can change a previously asserted value.
function assert(condition: unknown, message: string): void {
  if (!condition) throw new Error(`UI accessibility check failed. ${message}`);
}

// Only a visible, focused toolbar popup can confirm its own regular window.
for (const toolbar of [false, true]) {
  const dom = new JSDOM("", {
    runScripts: "outside-only", pretendToBeVisual: true, url: "chrome-extension://test/popup.html",
  });
  const owner = { id: 1, incognito: false };
  let focused = true;
  const messages: unknown[] = [];
  type Probe = (message: { type: string; windowId: number }, sender: unknown, reply: (r: { ok: boolean }) => void) => boolean;
  let probe: Probe | undefined;
  Object.defineProperty(dom.window.document, "hasFocus", { value: () => focused });
  Object.assign(dom.window, { chrome: {
    extension: { getViews: ({ type }: { type: string }) => toolbar && type === "popup" ? [dom.window] : [] },
    windows: { getCurrent: async () => owner },
    runtime: {
      onMessage: { addListener(listener: Probe) { probe = listener; } },
      sendMessage(message: unknown, reply: (r: unknown) => void) { messages.push(message); reply({ ok: true }); },
    },
  } });
  const context = dom.getInternalVMContext();
  runInContext(await readFile(join(roots.chromium, "platform.js"), "utf8"), context);
  runInContext("PatinaPlatform.observeToolbarFocus()", context);
  if (!toolbar) {
    assert(!probe && !messages.length, "An ordinary popup.html tab cannot claim focus.");
  } else {
    const check = (windowId: number) => new Promise<boolean>((resolve) => {
      assert(probe?.({ type: "patina-popup-focus", windowId }, {}, (r) => resolve(r.ok)), "Expected a focus probe.");
    });
    assert(await check(1) && !await check(2), "Toolbar must confirm only its own window.");
    owner.incognito = true;
    assert(!await check(1), "A private window cannot confirm focus.");
    owner.incognito = false;
    focused = false;
    dom.window.dispatchEvent(new dom.window.Event("blur"));
    assert(!await check(1), "A blurred toolbar must revoke focus.");
    focused = true;
    dom.window.dispatchEvent(new dom.window.Event("focus"));
    Object.defineProperty(dom.window.document, "visibilityState", { value: "hidden" });
    assert(!await check(1), "A hidden toolbar must revoke focus.");
    assert(JSON.stringify(messages) === JSON.stringify(Array(3).fill({ type: "patina-popup-changed" })),
      "Opening, losing and regaining focus must send only a change notification.");
  }
  dom.window.close();
}

function hasInputLabel(input: HTMLInputElement, expected?: string) {
  return Array.from(input.labels ?? []).some((label) => {
    const caption = label.querySelector("[data-i18n]") ?? label;
    const text = caption.textContent?.trim();
    if (!text || (expected !== undefined && text !== expected.trim())) return false;
    for (let part: Element | null = caption; part; part = part.parentElement) {
      const style = part.ownerDocument.defaultView!.getComputedStyle(part);
      if (part.hasAttribute("hidden") || part.getAttribute("aria-hidden") === "true" ||
          style.display === "none" || style.visibility === "hidden") return false;
    }
    return true;
  });
}

function staticContractErrors(optionsHtml: string, optionsScript: string, popupHtml: string) {
  const errors: string[] = [];
  const requireText = (source: string, expected: string, message: string) => {
    if (!source.includes(expected)) errors.push(message);
  };
  requireText(optionsHtml, 'aria-controls="language-menu"', "Language button must control the language menu.");
  requireText(optionsHtml, 'aria-haspopup="menu"', "Language button must expose menu semantics.");
  requireText(optionsHtml, 'role="menu"', "Language menu must use role=menu.");
  requireText(optionsHtml, 'role="menuitemradio"', "Language options must use menuitemradio semantics.");
  requireText(optionsHtml, 'role="status"', "Options status must expose role=status.");
  requireText(optionsHtml, 'aria-live="polite"', "Options status must be a polite live region.");
  requireText(optionsHtml, 'aria-atomic="true"', "Options status must be atomic.");
  requireText(popupHtml, 'role="status"', "Popup status must expose role=status.");
  requireText(popupHtml, 'aria-live="polite"', "Popup status must be a polite live region.");
  requireText(popupHtml, 'aria-atomic="true"', "Popup status must be atomic.");
  for (const key of ["ArrowDown", "ArrowUp", "Home", "End", "Escape", "Enter", "Tab"]) {
    requireText(optionsScript, `event.key === "${key}"`, `Language menu must handle ${key}.`);
  }
  requireText(optionsScript, 'event.key === " "', "Language menu must handle Space.");
  requireText(optionsHtml, "button:focus-visible", "Options buttons must have visible keyboard focus.");
  requireText(optionsHtml, "overflow-wrap: anywhere", "Long localized status text must wrap in narrow reflow layouts.");
  requireText(popupHtml, "button:focus-visible", "Popup buttons must have visible keyboard focus.");
  return errors;
}

type StorageValues = Record<string, unknown>;
type StorageListener = (changes: Record<string, { oldValue: unknown; newValue: unknown }>, area: string) => void;

function makeBrowserMock(target: typeof TARGETS[number], initial: StorageValues) {
  const state = { ...initial };
  const writes: StorageValues[] = [];
  const listeners: StorageListener[] = [];
  function change(values: StorageValues) {
    const changes: Parameters<StorageListener>[0] = {};
    for (const [key, newValue] of Object.entries(values)) {
      const oldValue = state[key];
      if (JSON.stringify(oldValue) === JSON.stringify(newValue)) continue;
      changes[key] = { oldValue, newValue };
      if (newValue === undefined) delete state[key];
      else state[key] = newValue;
    }
    if (Object.keys(changes).length) listeners.forEach((listener) => listener(changes, "local"));
  }
  const control = {
    fail: false, wait: null as Promise<void> | null,
    readError: "" as "" | "storage" | "tabs", privateTab: false, queryWait: null as Promise<void> | null,
  };
  const storage = {
    local: {
      async get(keys: string[] | null) {
        if (control.readError === "storage") throw new Error("Storage unavailable");
        return keys ? Object.fromEntries(keys.map((key) => [key, state[key]])) : { ...state };
      },
      async set(values: StorageValues) {
        if (control.fail) throw new Error("Storage unavailable");
        if (control.wait) await control.wait;
        writes.push({ ...values });
        change(values);
      },
      async remove(keys: string[]) { change(Object.fromEntries(keys.map((key) => [key, undefined]))); },
    },
    onChanged: { addListener(listener: StorageListener) { listeners.push(listener); } },
  };
  const tabs = {
    onActivated: { addListener() {} }, onUpdated: { addListener() {} },
    async query() {
      if (control.queryWait) await control.queryWait;
      if (control.readError === "tabs") throw new Error("Current tab unavailable");
      return [{ id: 1, windowId: 1, url: "https://example.com/path?q=1#part", title: "Example", incognito: control.privateTab }];
    },
  };
  const runtimeBase = { async openOptionsPage() {} };
  const mock = { writes, state, control, change, messages: [] as unknown[] };
  if (target === "firefox") {
    const runtime = { ...runtimeBase, async sendMessage(message: unknown) { mock.messages.push(message); return { ok: true }; } };
    return { browser: { storage, tabs, runtime }, ...mock };
  }
  const runtime = {
    ...runtimeBase,
    lastError: null,
    sendMessage(message: unknown, callback: (response: unknown) => void) { mock.messages.push(message); callback({ ok: true }); },
  };
  return { chrome: { storage, tabs, runtime }, ...mock };
}

async function flush() {
  await new Promise((resolve) => setTimeout(resolve, 0));
  await Promise.resolve();
}

async function loadPage(target: typeof TARGETS[number], page: "options" | "popup", initial: Record<string, unknown>, readError: "" | "storage" | "tabs" = "") {
  const root = roots[target];
  const html = await readFile(join(root, `${page}.html`), "utf8");
  const dom = new JSDOM(html, {
    pretendToBeVisual: true,
    runScripts: "outside-only",
    url: `https://patina-extension.invalid/${page}.html`,
  });
  const mock = makeBrowserMock(target, initial);
  mock.control.readError = readError;
  Object.assign(dom.window, { TextEncoder });
  Object.defineProperty(dom.window.crypto, "subtle", {
    value: { async digest(algorithm: string, input: Uint8Array) { return createHash(algorithm).update(input).digest().buffer; } },
  });
  Object.defineProperty(dom.window.navigator, "locks", {
    value: { request: (_name: string, operation: () => unknown) => Promise.resolve().then(operation) },
  });
  if ("browser" in mock) Object.defineProperty(dom.window, "browser", { value: mock.browser });
  else Object.defineProperty(dom.window, "chrome", { value: mock.chrome });
  const scripts = ["background-status.js", "generated/messages.js", "platform.js", "i18n.js", `${page}.js`];
  const declared = Array.from(dom.window.document.scripts);
  assert(
    declared.length === scripts.length && declared.every((script, index) =>
      script.getAttribute("src") === scripts[index] && !script.type && !script.hasAttribute("async")),
    `${target}/${page} must load the generated classic scripts in order.`,
  );
  const context = dom.getInternalVMContext();
  for (const script of scripts) {
    const filename = join(root, script);
    runInContext(await readFile(filename, "utf8"), context, { filename });
  }
  await flush();
  return { dom, mock };
}

function key(window: JSDOM["window"], element: Element, value: string) {
  element.dispatchEvent(new window.KeyboardEvent("keydown", { key: value, bubbles: true, cancelable: true }));
}

async function loadOptions(target: typeof TARGETS[number], initial: StorageValues) {
  const { dom, mock } = await loadPage(target, "options", initial);
  const { document } = dom.window;
  const input = (id: string) => document.querySelector<HTMLInputElement>(id)!;
  const form = document.querySelector<HTMLFormElement>("#options-form")!;
  const save = form.querySelector<HTMLButtonElement>('button[type="submit"]')!;
  const notice = () => document.querySelector("#save-status")!.textContent;
  const status = () => document.querySelector("#status")!.textContent;
  function edit(id: string, value: string) {
    const field = input(id);
    field.focus();
    field.value = value;
    field.dispatchEvent(new dom.window.Event("input", { bubbles: true }));
    return field;
  }
  assert(!document.querySelector("#test"), "Only the popup may send a page.");
  assert(document.querySelector("#save-status")?.getAttribute("role") === "status", "Save feedback must be announced.");
  return { dom, document, mock, form, save, notice, status, input, edit };
}

async function checkPairing(target: typeof TARGETS[number]) {
  const original = { port: "14567", token: "test-a", webActivityPublished: true, lastStatus: "synced" };
  const zh = localeRegistry["zh-CN"].ui;
  for (const id of ["#port", "#token"]) {
    for (const submit of ["button", "form"]) {
      const page = await loadOptions(target, original);
      page.edit(id, "");
      assert(page.mock.writes.length === 0 && page.notice() === zh["options.unsaved"], "Clearing a draft must wait for Save.");
      if (submit === "button") page.save.click();
      else page.form.requestSubmit();
      await flush();
      const { state, messages, writes } = page.mock;
      assert(writes.length === 1 && state.port === "" && state.token === "" && !state.webActivityPublished, "Disconnect must clear both credentials and pending stop atomically.");
      assert(messages.length === 0 && page.notice() === zh["options.unpaired"] && page.status() === zh["status.needsConfig"], "Disconnect must not send a test observation.");
      page.dom.window.close();
      const reopened = await loadOptions(target, state);
      assert(!reopened.input("#port").value && !reopened.input("#token").value, "A removed pair must stay empty.");
      reopened.dom.window.close();
    }
  }
  for (const port of [undefined, "bad", 70000]) {
    const stored = { ...original, port };
    const page = await loadOptions(target, stored);
    assert(!page.input("#port").value && !page.input("#token").value && page.status() === zh["status.needsConfig"], "A bad port must not resurrect a token.");
    assert(!page.mock.writes.length, "Reading a broken pair must not repair it implicitly.");
    page.dom.window.close();
    const popup = await loadPage(target, "popup", stored);
    assert(popup.dom.window.document.querySelector<HTMLButtonElement>("#send-tab")?.dataset.mode === "options", "Broken pairs must open setup.");
    popup.dom.window.close();
  }

  const page = await loadOptions(target, original);
  page.edit("#port", "65536");
  page.save.click();
  await flush();
  assert(page.notice() === zh["error.invalidPort"] && !page.mock.writes.length, "Invalid ports must preserve the active pair.");
  const revoke = await loadOptions(target, original);
  revoke.edit("#port", "65536");
  revoke.edit("#token", " ");
  revoke.save.click();
  await flush();
  assert(revoke.mock.state.token === "" && revoke.mock.state.port === "" && revoke.notice() === zh["options.unpaired"], "Clearing the Token must disconnect even if the port draft is invalid.");
  revoke.dom.window.close();
  page.edit("#port", "");
  page.mock.control.fail = true;
  page.save.click();
  await flush();
  assert(page.notice() === zh["error.saveFailed"] && page.mock.state.port === original.port && !page.input("#port").value, "Failed disconnect must preserve the draft and report failure.");
  page.mock.control.fail = false;

  const token = page.edit("#token", "test-b");
  token.setSelectionRange(1, 3);
  page.mock.change({ lastStatus: "disconnected" });
  assert(page.document.activeElement === token && token.selectionStart === 1 && token.selectionEnd === 3 && token.value === "test-b", "Status events must preserve selection and draft.");
  page.edit("#port", "15678");
  const gate = Promise.withResolvers<void>();
  page.mock.control.wait = gate.promise;
  page.save.click();
  page.save.click();
  await flush();
  page.edit("#token", "test-c");
  gate.resolve();
  await flush();
  assert(page.mock.writes.length === 1 && page.mock.state.port === "15678" && page.mock.state.token === "test-b", "Repeated Save must commit only the submitted pair.");
  assert(page.notice() === zh["options.unsaved"] && token.value === "test-c", "Saving must not overwrite later edits.");
  page.dom.window.close();
  const next = await loadOptions(target, page.mock.state);
  assert(next.input("#token").value === "test-b", "Reopening must discard unsaved edits.");
  next.edit("#port", "16789");
  next.mock.change({ port: "17890", token: "test-d" });
  next.form.requestSubmit();
  await flush();
  assert(next.notice() === zh["options.conflict"] && next.save.disabled && !next.mock.writes.length, "An external pairing change must block stale saves.");
  next.dom.window.close();
}

async function checkErrorRetention(target: typeof TARGETS[number]) {
  const page = await loadOptions(target, { port: "12345", token: "test-a", lastStatus: "error", lastMessage: "Invalid token" });
  assert(page.mock.state.lastErrorCode === "invalid-token" && !("lastMessage" in page.mock.state), "Migrate legacy errors before applying defaults.");
  page.mock.change({ lastStatus: "disconnected" });
  page.save.click();
  await flush();
  assert(page.mock.state.lastErrorCode === "invalid-token", "Saving an unchanged pair must not clear an error.");
  page.edit("#token", "test-b");
  for (const locale of SUPPORTED_LOCALES) {
    const ui = localeRegistry[locale].ui;
    page.document.querySelector<HTMLButtonElement>("#language-button")!.click();
    page.document.querySelector<HTMLButtonElement>(`[data-language-option="${locale}"]`)!.click();
    await flush();
    assert(page.notice() === ui["options.unsaved"] && page.status() === ui["error.invalidToken"], "Language changes must preserve both draft feedback and the last error.");
    assert(page.input("#token").value === "test-b" && page.mock.state.token === "test-a", "Changing language must not commit or discard a draft.");
    assert(page.document.querySelector('[data-i18n="options.manualSync"]')?.textContent?.includes(ui["popup.syncCurrentPage"]), "Options must explain how to sync from the popup.");
  }
  page.save.click();
  await flush();
  assert(page.status() === localeRegistry.es.ui["status.configured"] && page.mock.state.lastErrorCode === "none", "New credentials must reset the error without claiming success.");
  page.dom.window.close();
}

async function checkPopupRecovery(target: typeof TARGETS[number]) {
  const pair = { port: "12345", token: "test-token", language: "zh-CN", lastStatus: "connected",
    lastErrorCode: "none", lastErrorParams: {}, lastSeenAt: 1, statusSchemaVersion: 1 };
  for (const source of ["storage", "tabs"] as const) {
    const { dom, mock } = await loadPage(target, "popup", pair, source);
    const doc = dom.window.document;
    const action = doc.querySelector<HTMLButtonElement>("#send-tab")!;
    const badge = doc.querySelector<HTMLElement>("#status-badge")!;
    const verifyError = () => {
      assert(badge.dataset.tone === "danger" && !action.disabled && action.dataset.mode === "reload",
        `${target} must offer recovery after a ${source} error.`);
      assert(!doc.body.textContent?.includes("example.com") && !doc.querySelector("#tab-url")?.textContent,
        "A stale page must not remain visible on read failure.");
    };
    verifyError();
    mock.control.readError = "";
    action.click();
    await flush();
    assert(action.dataset.mode === "sync" && !action.disabled && badge.textContent === "已连接",
      `${target} must recover without reopening the popup.`);
    mock.control.readError = source;
    action.click();
    await flush();
    verifyError();
    mock.control.readError = "";
    mock.control.privateTab = true;
    action.click();
    await flush();
    assert(action.disabled && badge.textContent === "私密窗口" && !mock.messages.length,
      "Reload and failed manual reads must never send the current tab.");
    const late = Promise.withResolvers<void>();
    mock.control.queryWait = late.promise;
    mock.change({ lastSeenAt: 2 });
    await flush();
    mock.control.queryWait = null;
    mock.control.privateTab = false;
    mock.change({ lastSeenAt: 3 });
    await flush();
    late.reject(new Error("stale query"));
    await flush();
    assert(!action.disabled && badge.textContent === "已连接", "An old failure cannot replace a successful refresh.");
    dom.window.close();
  }
}

for (const target of TARGETS) {
  await checkPopupRecovery(target);
  await checkPairing(target);
  await checkErrorRetention(target);
  for (const language of SUPPORTED_LOCALES) {
    const large = await loadPage(target, "options", {
      port: "12345", token: "fixture", language, lastStatus: "error", lastErrorCode: "payload-too-large",
    });
    assert(large.dom.window.document.querySelector("#status")?.textContent === localeRegistry[language].ui["error.payloadTooLarge"],
      target + " must explain a local size rejection in " + language);
    const doc = large.dom.window.document;
    const ui = localeRegistry[language].ui;
    const fields = Array.from(doc.querySelectorAll<HTMLInputElement>("input:not([type=hidden])"));
    for (const field of fields) {
      const text = field.id === "port" ? ui["options.portLabel"] : field.id === "token" ? ui["options.tokenLabel"] : undefined;
      assert(hasInputLabel(field, text), target + " needs a visible label for " + field.id + " in " + language);
    }
    const port = doc.querySelector<HTMLInputElement>("#port")!;
    const caption = doc.querySelector<HTMLElement>('[data-i18n="options.portLabel"]')!;
    caption.hidden = true;
    assert(!hasInputLabel(port), "Hidden text cannot replace the port label.");
    caption.remove();
    assert(!hasInputLabel(port), "An empty label must be rejected.");
    large.dom.window.close();
  }
  const options = await loadPage(target, "options", {
    port: "12345", token: "test-token", language: "zh-CN", lastStatus: "synced",
    lastErrorCode: "none", lastErrorParams: {}, lastSeenAt: 1, statusSchemaVersion: 1,
  });
  const document = options.dom.window.document;
  const languageButton = document.querySelector<HTMLButtonElement>("#language-button")!;
  const languageMenu = document.querySelector<HTMLElement>("#language-menu")!;
  const languageOptions = [...document.querySelectorAll<HTMLButtonElement>("[data-language-option]")];
  assert(languageOptions.map((option) => option.dataset.languageOption).join(",") === "zh-CN,en-US,ru-RU,es", `${target} language order must match the product order.`);
  const status = document.querySelector<HTMLElement>("#status")!;
  assert(document.documentElement.lang === "zh-CN", `${target} Options must apply the stored locale.`);
  assert(status.getAttribute("role") === "status" && status.getAttribute("aria-live") === "polite" && status.getAttribute("aria-atomic") === "true", `${target} Options status live-region contract is incomplete.`);
  languageButton.click();
  assert(!languageMenu.hidden && languageButton.getAttribute("aria-expanded") === "true", `${target} language button must open the menu.`);
  assert(document.activeElement === languageOptions[0] && languageOptions[0].tabIndex === 0 && languageOptions[1].tabIndex === -1, `${target} menu must focus the current locale with roving tabindex.`);
  key(options.dom.window, languageOptions[0], "ArrowDown");
  assert(document.activeElement === languageOptions[1], `${target} ArrowDown must focus the next locale.`);
  key(options.dom.window, languageOptions[1], "Home");
  assert(document.activeElement === languageOptions[0], `${target} Home must focus the first locale.`);
  key(options.dom.window, languageOptions[0], "End");
  assert(document.activeElement === languageOptions.at(-1), `${target} End must focus the last locale.`);
  key(options.dom.window, languageOptions.at(-1)!, "Enter");
  await flush();
  assert(document.documentElement.lang === "es" && options.mock.state.language === "es", `${target} Spanish must render and persist.`);
  assert(options.mock.state.port === "12345" && options.mock.state.token === "test-token", `${target} Language must not change connection settings.`);
  assert(status.textContent?.includes("Sincronizada"), `${target} Spanish must localize the current status.`);
  languageButton.click();
  key(options.dom.window, languageOptions.at(-1)!, "ArrowUp");
  assert(document.activeElement === languageOptions[2], `${target} Russian must precede Spanish.`);
  key(options.dom.window, languageOptions[2], "Enter");
  await flush();
  assert(document.documentElement.lang === "ru-RU" && options.mock.state.language === "ru-RU", `${target} Russian must render and persist.`);
  assert(status.textContent?.includes("Передано"), `${target} Russian must localize the stored status.`);
  assert(options.mock.state.port === "12345" && options.mock.state.token === "test-token", `${target} Russian must preserve connection settings.`);
  const russianPopup = await loadPage(target, "popup", { ...options.mock.state });
  assert(russianPopup.dom.window.document.documentElement.lang === "ru-RU", `${target} Popup must restore saved Russian.`);
  assert(russianPopup.dom.window.document.querySelector("#status-badge")?.textContent === "Передано", `${target} Popup must render Russian status.`);
  russianPopup.dom.window.close();
  languageButton.click();
  key(options.dom.window, languageOptions[2], "ArrowUp");
  key(options.dom.window, languageOptions[1], "Enter");
  await flush();
  assert(document.documentElement.lang === "en-US" && options.mock.state.language === "en-US", `${target} Enter must persist and render canonical en-US.`);
  assert(languageMenu.hidden && document.activeElement === languageButton, `${target} selection must close the menu and restore focus.`);
  assert(languageOptions[1].getAttribute("aria-checked") === "true" && languageOptions[1].tabIndex === 0, `${target} selected locale semantics must match storage.`);
  languageButton.click();
  key(options.dom.window, languageOptions[1], "Escape");
  assert(languageMenu.hidden && document.activeElement === languageButton, `${target} Escape must close and restore focus.`);
  languageButton.click();
  key(options.dom.window, languageOptions[1], "ArrowUp");
  assert(document.activeElement === languageOptions[0], `${target} ArrowUp must wrap to the previous locale.`);
  key(options.dom.window, languageOptions[0], " ");
  await flush();
  assert(document.documentElement.lang === "zh-CN" && options.mock.state.language === "zh-CN", `${target} Space must select and persist zh-CN.`);
  languageButton.click();
  key(options.dom.window, languageOptions[0], "Tab");
  assert(languageMenu.hidden, `${target} Tab must close the menu without a focus trap.`);
  languageButton.click();
  document.body.dispatchEvent(new options.dom.window.MouseEvent("click", { bubbles: true }));
  assert(languageMenu.hidden, `${target} outside click must close the menu.`);
  const toggle = document.querySelector<HTMLButtonElement>("#toggle-token")!;
  toggle.click();
  assert(toggle.getAttribute("aria-pressed") === "true" && toggle.getAttribute("aria-label"), `${target} Token visibility must synchronize pressed state and label.`);
  options.dom.window.close();

  const popup = await loadPage(target, "popup", {
    port: "12345", token: "test-token", language: "en", lastStatus: "connected",
    lastErrorCode: "none", lastErrorParams: {}, lastSeenAt: 1, statusSchemaVersion: 1,
  });
  const popupDocument = popup.dom.window.document;
  const badge = popupDocument.querySelector<HTMLElement>("#status-badge")!;
  assert(popupDocument.documentElement.lang === "en-US" && popup.mock.state.language === "en-US", `${target} Popup must migrate legacy en to en-US.`);
  assert(badge.textContent === "Connected", `${target} Popup must not claim an older connected status was recorded.`);
  assert(badge.getAttribute("role") === "status" && badge.getAttribute("aria-live") === "polite" && badge.getAttribute("aria-atomic") === "true", `${target} Popup status live-region contract is incomplete.`);
  assert(popupDocument.querySelector<HTMLButtonElement>("#send-tab")?.disabled === false, `${target} Popup sync action must remain operable for a trackable page.`);
  popupDocument.querySelector<HTMLButtonElement>("#send-tab")!.click();
  await flush();
  assert(popup.mock.messages.length === 1 && (popup.mock.messages[0] as { type: string }).type === "patina-send-active-tab", "Only request the active tab through the popup.");
  popup.dom.window.close();
  const spanishPopup = await loadPage(target, "popup", {
    port: "12345", token: "test-token", language: "es", lastStatus: "synced",
    lastErrorCode: "none", lastErrorParams: {}, lastSeenAt: 1, statusSchemaVersion: 1,
  });
  assert(spanishPopup.dom.window.document.documentElement.lang === "es", `${target} Popup must restore Spanish.`);
  assert(spanishPopup.dom.window.document.querySelector("#status-badge")?.textContent === "Sincronizada", `${target} Spanish Popup must render stored status.`);
  spanishPopup.dom.window.close();
  for (const page of ["popup", "options"] as const) {
    const mismatch = await loadPage(target, page, {
      port: "12345", token: "test-token", language: "zh-CN", lastStatus: "foreground-mismatch",
    });
    const status = mismatch.dom.window.document.querySelector<HTMLElement>(page === "popup" ? "#status-badge" : "#status")!;
    assert(status.textContent === "未匹配到前台浏览器" && status.dataset.tone === "neutral", `${target} ${page} must explain the unmatched foreground.`);
    mismatch.dom.window.close();
  }
}

const sharedOptionsHtml = await readFile(join(REPO_ROOT, "src/shared/ui/options.html"), "utf8");
const sharedOptionsScript = await readFile(join(REPO_ROOT, "src/shared/ui/options.ts"), "utf8");
const sharedPopupHtml = await readFile(join(REPO_ROOT, "src/shared/ui/popup.html"), "utf8");
const staticErrors = staticContractErrors(sharedOptionsHtml, sharedOptionsScript, sharedPopupHtml);
assert(staticErrors.length === 0, staticErrors.join(" "));
assert(staticContractErrors(sharedOptionsHtml, sharedOptionsScript.replace('event.key === "ArrowDown"', 'event.key === "BROKEN"'), sharedPopupHtml).some((error) => error.includes("ArrowDown")), "Keyboard mutation self-test must fail.");
assert(staticContractErrors(sharedOptionsHtml, sharedOptionsScript, sharedPopupHtml.replace('aria-live="polite"', "")).some((error) => error.includes("Popup status")), "Live-region mutation self-test must fail.");

console.log("UI pairing, error retention, DOM and keyboard matrix passed for Chromium and Firefox.");
