import { createHash } from "node:crypto";
import { deepStrictEqual } from "node:assert";
import { readFile } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";
import { JSDOM } from "jsdom";
import { localeRegistry } from "../locales/registry.ts";
import { prepareTarget } from "./runtime.ts";

const REPO_ROOT = dirname(dirname(fileURLToPath(import.meta.url)));
const iconFile = (size: number) => readFile(join(REPO_ROOT, "src/chromium/icons", `icon-${size}.png`));
const [smallPng, mediumPng, largePng] = await Promise.all([16, 32, 128].map(iconFile));
const pngUrl = (bytes: Buffer) => "data:image/png;base64," + bytes.toString("base64");
const SMALL_ICON = pngUrl(smallPng);
const MEDIUM_ICON = pngUrl(mediumPng);
const LARGE_ICON = pngUrl(largePng);
const pngBlob = (bytes: Buffer) => new Blob([new Uint8Array(bytes)], { type: "image/png" });
const FORBIDDEN_PAYLOAD_FIELDS = ["tabId", "windowId", "capturedAtMs", "eventReason"] as const;
const packageJson = JSON.parse(await readFile(join(REPO_ROOT, "package.json"), "utf8")) as { version: string };
const roots = {
  chromium: await prepareTarget("chromium"),
  firefox: await prepareTarget("firefox"),
};
const manifests = {
  chromium: JSON.parse(await readFile(join(roots.chromium, "manifest.json"), "utf8")) as { version: string },
  firefox: JSON.parse(await readFile(join(roots.firefox, "manifest.json"), "utf8")) as { version: string },
};

type Target = keyof typeof manifests;
type TestTab = {
  active: boolean; favIconUrl?: string; id: number; incognito: boolean; lastAccessed: number;
  title: string; url: string; windowId: number;
};
type ResponseCase = {
  body?: unknown; jsonError?: boolean; networkError?: boolean; ok?: boolean; status?: number;
  hangBody?: boolean; hangFavicon?: boolean; faviconData?: boolean | Blob;
  decodeGate?: Promise<void>; encodeGate?: Promise<void>; oversizeAt?: number;
  route?: (request: RequestRecord) => ResponseCase;
};
type RequestRecord = {
  body?: string; headers?: Record<string, string>; method?: string; url: string;
  at: number; signal?: AbortSignal;
};

function assert(condition: unknown, message: string): asserts condition {
  if (!condition) throw new Error(`Runtime privacy check failed. ${message}`);
}

function listenerTarget<T extends (...args: never[]) => unknown>(listeners: T[] = []) {
  return { addListener(listener: T) { listeners.push(listener); } };
}

// Preserve the SHA-256 result without a thread-pool callback escaping the simulated clock.
const subtle = {
  async digest(algorithm: string, input: Uint8Array) {
    assert(algorithm === "SHA-256", "unexpected confirmation algorithm");
    return createHash("sha256").update(input).digest().buffer;
  },
};

// Web Locks serialize requests of the same name across an extension's contexts.
function extensionLocks() {
  const pending = new Map<string, Promise<void>>();
  return {
    request<T>(name: string, callback: () => T | Promise<T>) {
      const previous = pending.get(name) ?? Promise.resolve();
      const result = previous.then(() => callback());
      pending.set(name, result.then(() => {}, () => {}));
      return result;
    },
  };
}

function storageApi(initial: Record<string, unknown>) {
  const state = { ...initial };
  const writes: Record<string, unknown>[] = [];
  type Changes = Record<string, { oldValue: unknown; newValue: unknown }>;
  const listeners: ((changes: Changes, area: string) => void)[] = [];
  function change(values: Record<string, unknown>) {
    const changes: Changes = {};
    for (const [key, newValue] of Object.entries(values)) {
      const oldValue = state[key];
      if (JSON.stringify(oldValue) === JSON.stringify(newValue)) continue;
      changes[key] = { oldValue, newValue };
      if (newValue === undefined) delete state[key];
      else state[key] = newValue;
    }
    if (Object.keys(changes).length) for (const listener of listeners) listener(changes, "local");
  }
  return {
    state, writes, change, onChanged: listenerTarget(listeners),
    api: {
      async get(keys: Record<string, unknown> | string[] | null) {
        if (keys === null) return { ...state };
        const values: Record<string, unknown> = Array.isArray(keys) ? {} : { ...keys };
        for (const key of Array.isArray(keys) ? keys : Object.keys(keys)) {
          if (Object.hasOwn(state, key)) values[key] = state[key];
        }
        return values;
      },
      async remove(keys: string | string[]) {
        change(Object.fromEntries((Array.isArray(keys) ? keys : [keys]).map((key) => [key, undefined])));
      },
      async set(values: Record<string, unknown>) {
        writes.push({ ...values });
        change(values);
      },
    },
  };
}

function bridgeResponse(testCase: ResponseCase, signal?: AbortSignal) {
  return {
    ok: testCase.ok ?? true,
    status: testCase.status ?? ((testCase.ok ?? true) ? 200 : 500),
    async json() {
      if (testCase.hangBody) await new Promise((_, reject) => {
        signal!.addEventListener("abort", () => reject(signal!.reason), { once: true });
      });
      if (testCase.jsonError) throw new Error("invalid json");
      return Object.hasOwn(testCase, "body") ? testCase.body : { enabled: true, ok: true };
    },
  };
}

async function runTarget(
  target: Target,
  tab: TestTab,
  responseCase: ResponseCase = {},
  { allowTechnicalData = true, storage = {} as Record<string, unknown>, viaMessage = false, focused = true, skipInitialSend = false } = {},
) {
  const requests: RequestRecord[] = [];
  let iconReads = 0;
  const icons = { decoded: 0, closed: 0, resized: [] as number[], redirects: [] as unknown[] };
  // Node has neither browser bitmap decoding nor a canvas. Stand in for those
  // APIs with known PNGs while running the actual worker's sizing and cleanup.
  async function createImageBitmap(blob: Blob, { resizeWidth, resizeHeight }: { resizeWidth: number; resizeHeight: number }) {
    icons.decoded++;
    if (responseCase.decodeGate) await responseCase.decodeGate;
    const bytes = Buffer.from(await blob.arrayBuffer());
    if (![smallPng, mediumPng, largePng].some((png) => bytes.equals(png))) throw new Error("invalid image");
    if (resizeWidth > 32 || resizeHeight > 32) throw new Error("unbounded output bitmap");
    return { width: resizeWidth, height: resizeHeight, close() { icons.closed++; } };
  }
  class OffscreenCanvas {
    width: number;
    height: number;
    constructor(width: number, height: number) { this.width = width; this.height = height; }
    getContext() {
      return { drawImage: (_source: unknown, x: number, y: number, width: number, height: number) => {
        if (!x && !y && width === this.width && height === this.height) icons.resized.push(width);
      } };
    }
    async convertToBlob({ type }: { type: string }) {
      if (responseCase.encodeGate) await responseCase.encodeGate;
      if (type !== "image/png" || this.width !== this.height) throw new Error("unexpected canvas output");
      if (responseCase.oversizeAt && this.width >= responseCase.oversizeAt) return pngBlob(largePng);
      return pngBlob(this.width === 32 ? mediumPng : smallPng);
    }
  }
  const workerMaps: Map<unknown, unknown>[] = [];
  class ObservedMap extends Map<unknown, unknown> {
    constructor() { super(); workerMaps.push(this); }
  }
  const timers = new Map<number, { callback: () => unknown; delay: number; due: number }>();
  let now = 0;
  let nextTimer = 0;
  let requestHold: { entered: () => void; release: Promise<void> } | null = null;
  let faviconHold: { entered: () => void; release: Promise<void> } | null = null;
  type MessageListener = {
    (message: { type: string }): Promise<{ ok: boolean }> | false;
    (message: { type: string }, sender: object, respond: (response: unknown) => void): boolean;
  };
  const messageListeners: MessageListener[] = [];
  const activated: ((info: { tabId: number; windowId: number }) => void)[] = [];
  type TabChange = Partial<TestTab> & { status?: string };
  const updated: ((id: number, change: TabChange, tab: TestTab) => void)[] = [];
  const removed: ((id: number, info: { windowId: number }) => void)[] = [];
  const focusChanged: ((id: number) => void)[] = [], windowRemoved: ((id: number) => void)[] = [];
  const alarms: ((alarm: { name: string }) => void)[] = [];
  const revoked: ((permissions: { data_collection: string[] }) => void)[] = [];
  let permissionQuery = async () => ({ data_collection: allowTechnicalData ? ["technicalAndInteraction"] : [] });
  let popupQuery: (windowId: number) => Promise<{ ok: boolean } | undefined> = async () => undefined;
  const localStorage = storageApi({ clientId: "test-client-id", port: "12345", token: "test-token", ...storage });
  const fetchImpl = async (rawUrl: unknown, options: unknown = {}) => {
    const url = String(rawUrl);
    if (url.startsWith(target + "-extension://test/_favicon/")) {
      iconReads++;
      icons.redirects.push((options as { redirect?: unknown }).redirect);
      if (responseCase.hangFavicon) await new Promise((_, reject) => {
        const signal = (options as RequestRecord).signal!;
        signal.addEventListener("abort", () => reject(signal.reason), { once: true });
      });
      if (faviconHold) { const held = faviconHold; faviconHold = null; held.entered(); await held.release; }
      const data = responseCase.faviconData;
      if (data) return { ok: true, blob: async () => data === true ? pngBlob(smallPng) : data };
      return { ok: false, status: 404 };
    }
    const request = { url, at: now, ...(options as Omit<RequestRecord, "url" | "at">) };
    requests.push(request);
    if (requestHold) { const held = requestHold; requestHold = null; held.entered(); await held.release; }
    const result = responseCase.route?.(request) ?? responseCase;
    if (result.networkError) throw new Error("network unavailable");
    return bridgeResponse(result, request.signal);
  };
  const common = {
    Map: ObservedMap, btoa, atob, Blob, createImageBitmap, OffscreenCanvas, TextEncoder,
    URL, Uint8Array, AbortController, AbortSignal, clearTimeout(id: number) { timers.delete(id); }, console,
    crypto: { subtle, randomUUID: () => globalThis.crypto.randomUUID() }, fetch: fetchImpl,
    importScripts() {}, navigator: { locks: extensionLocks(), userAgent: target === "firefox" ? "Mozilla/5.0 Firefox" : "Mozilla/5.0 Chrome" },
    setTimeout(callback: () => unknown, delay: number) { const id = ++nextTimer; timers.set(id, { callback, delay, due: now + delay }); return id; },
  };
  const api = {
    alarms: { create() {}, onAlarm: listenerTarget(alarms) },
    runtime: {
      getManifest: () => ({ version: manifests[target].version }),
      getURL: (path: string) => `${target}-extension://test${path}`,
      async sendMessage(message: { type: string; windowId: number }) {
        assert(target === "chromium" && message.type === "patina-popup-focus", "unexpected worker message");
        assert(Object.keys(message).sort().join() === "type,windowId", "popup focus checks must omit page data");
        return popupQuery(message.windowId);
      },
      onInstalled: listenerTarget(), onMessage: listenerTarget(messageListeners), onStartup: listenerTarget(),
    },
    storage: { local: localStorage.api, onChanged: localStorage.onChanged },
    tabs: {
      onActivated: listenerTarget(activated), onRemoved: listenerTarget(removed), onUpdated: listenerTarget(updated),
      async query({ windowId, lastFocusedWindow }: { windowId?: number; lastFocusedWindow?: boolean }) {
        return windowId === tab.windowId || lastFocusedWindow ? [{ ...tab }] : [];
      },
    },
    windows: { async getLastFocused() { return { id: tab.windowId, focused, incognito: tab.incognito }; }, onRemoved: listenerTarget(windowRemoved), onFocusChanged: listenerTarget(focusChanged), WINDOW_ID_NONE: -1 },
  };
  if (target === "firefox") {
    Object.assign(api, {
      permissions: {
        onRemoved: listenerTarget(revoked),
        getAll() { return permissionQuery(); },
      },
    });
  }
  const context = vm.createContext({ ...common, [target === "firefox" ? "browser" : "chrome"]: api });
  for (const script of ["background-status.js", "background.js"]) {
    const filename = join(roots[target], script);
    vm.runInContext(await readFile(filename, "utf8"), context, { filename });
  }
  if (!skipInitialSend && viaMessage) {
    const listener = messageListeners[0];
    assert(listener, `${target} must register a runtime message listener.`);
    if (target === "firefox") {
      const response = await listener({ type: "patina-send-active-tab" });
      assert(response && response.ok === true, `${target} manual message must resolve with ok:true.`);
    } else {
      const response = await new Promise<unknown>((resolve) => {
        const keepAlive = listener({ type: "patina-send-active-tab" }, {}, resolve);
        assert(keepAlive === true, `${target} callback listener must keep the message channel alive.`);
      });
      assert((response as { ok?: boolean })?.ok === true, `${target} manual message must respond with ok:true.`);
    }
  } else if (!skipInitialSend) {
    await vm.runInContext('sendActiveTab("manual")', context);
  }
  const messages: string[] = [];
  const uiApi = {
    storage: api.storage,
    tabs: api.tabs,
    runtime: {
      async openOptionsPage() { messages.push("open-options"); },
      sendMessage(message: { type: string }, callback?: (response: unknown) => void) {
        messages.push(message.type);
        if (target === "firefox") return messageListeners[0](message);
        assert(callback && messageListeners[0](message, {}, callback) === true, "Chrome must use a live reply channel");
      },
    },
  };
  return {
    requests, state: localStorage.state, writes: localStorage.writes, context, uiApi, messages,
    icons, iconReads: () => iconReads,
    retainedPageKeys: () => workerMaps.flatMap((map) => [...map.keys()]).filter((key) => String(key).includes("track.example")).length,
    setTimeout: common.setTimeout, clearTimeout: common.clearTimeout, locks: common.navigator.locks,
    setFocused(value: boolean) { focused = value; },
    setPopupQuery(query: typeof popupQuery) { popupQuery = query; },
    setPermissions(query: typeof permissionQuery) { permissionQuery = query; },
    revoke() { allowTechnicalData = false; revoked[0]({ data_collection: ["technicalAndInteraction"] }); },
    activate() { for (const listener of activated) listener({ tabId: tab.id, windowId: tab.windowId }); },
    update(change: TabChange, source = tab) { for (const listener of updated) listener(source.id, change, { ...source }); },
    closeTab(id: number) { removed[0](id, { windowId: tab.windowId }); },
    closeWindow() { focused = false; windowRemoved[0](tab.windowId); },
    focus(value: boolean) { focused = value; focusChanged[0](value ? tab.windowId : -1); },
    alarm() { alarms[0]({ name: "patina-active-tab-sync" }); },
    save: localStorage.change,
    async advance(ms: number) {
      const until = now + ms;
      for (;;) {
        const entry = [...timers.entries()].filter(([, t]) => t.due <= until).sort((a, b) => a[1].due - b[1].due)[0];
        if (!entry) break;
        now = entry[1].due;
        timers.delete(entry[0]);
        entry[1].callback();
        // Drain the API promises, without blocking on a deliberately suspended operation.
        await new Promise<void>((resolve) => setImmediate(resolve));
      }
      now = until;
    },
    holdRequest(entered: () => void, release: Promise<void>) { requestHold = { entered, release }; },
    holdFavicon(entered: () => void, release: Promise<void>) { faviconHold = { entered, release }; },
    async fireTimer(delay: number) {
      const entry = [...timers].find(([, timer]) => timer.delay === delay);
      if (!entry) return false;
      timers.delete(entry[0]);
      entry[1].callback();
      await vm.runInContext("syncPromise", context);
      return true;
    },
  };
}

function parsePayload(requests: RequestRecord[]) {
  assert(requests.length === 1, `Expected one local Web Sync request; found ${requests.length}.`);
  const request = requests[0];
  assert(request.url === "http://127.0.0.1:12345/web-activity", `Unexpected destination: ${request.url}`);
  assert(request.method === "POST", "Web Sync must use POST.");
  assert(request.headers?.Authorization === "Bearer test-token", "Local request must use the configured bearer token.");
  assert(typeof request.body === "string", "Local request must contain a JSON body.");
  return JSON.parse(request.body) as Record<string, unknown>;
}

function assertMinimalPayload(payload: Record<string, unknown>) {
  assert(payload.url === "https://example.com:8443/search?q=export-me#full-url", "Complete URL must remain exportable.");
  assert(payload.title === "Full URL export test", "Page title must remain available.");
  assert(payload.incognito === false, "Normal payload must preserve incognito:false.");
  for (const field of FORBIDDEN_PAYLOAD_FIELDS) assert(!(field in payload), `Payload must not contain ${field}.`);
}

const regularTab: TestTab = {
  active: true, favIconUrl: "https://example.com/favicon.ico", id: 42, incognito: false,
  lastAccessed: Date.now(), title: "Full URL export test",
  url: "https://example.com:8443/search?q=export-me#full-url", windowId: 7,
};

assert(packageJson.version === manifests.chromium.version, "Chromium manifest version must match package.json.");
assert(packageJson.version === manifests.firefox.version, "Firefox manifest version must match package.json.");

const chromiumPayload = parsePayload((await runTarget("chromium", regularTab)).requests);
assertMinimalPayload(chromiumPayload);
assert(chromiumPayload.browserClientId === "test-client-id", "Chromium must keep its browser client id.");
assert(chromiumPayload.browserKind === "chrome", "Chromium must identify its browser kind.");
assert(chromiumPayload.extensionVersion === manifests.chromium.version, "Chromium version must come from its manifest.");

const firefoxWithoutTechnical = parsePayload((await runTarget("firefox", regularTab, {}, { allowTechnicalData: false })).requests);
assertMinimalPayload(firefoxWithoutTechnical);
for (const field of ["browserClientId", "browserKind", "extensionVersion"]) {
  assert(!(field in firefoxWithoutTechnical), `Firefox must omit ${field} without optional consent.`);
}
const firefoxWithTechnical = parsePayload((await runTarget("firefox", regularTab)).requests);
assertMinimalPayload(firefoxWithTechnical);
assert(firefoxWithTechnical.browserKind === "firefox", "Firefox may identify itself after optional consent.");
assert(firefoxWithTechnical.extensionVersion === manifests.firefox.version, "Firefox version must come from its manifest.");

for (const target of ["chromium", "firefox"] as const) {
  const manual = await runTarget(target, regularTab, {}, { viaMessage: true });
  assertMinimalPayload(parsePayload(manual.requests));
}

for (const target of ["chromium", "firefox"] as const) {
  const cases = [
    ["success", {}, "connected", "none"],
    ["recorded", { body: { ok: true, changed: true } }, "synced", "none"],
    ["legacy no change", { body: { ok: true, changed: false } }, "connected", "none"],
    ["foreground mismatch", { body: { ok: true, changed: false, reason: "foreground-browser-mismatch" } }, "foreground-mismatch", "none"],
    ["unknown reason", { body: { ok: true, changed: false, reason: "future-code" } }, "connected", "none"],
    ["disabled 409", { ok: false, status: 409, body: { enabled: false, ok: false, code: "web-recording-disabled" } }, "disabled", "web-recording-disabled"],
    ["known rejection", { body: { ok: false, code: "invalid-web-activity-token" } }, "error", "invalid-token"],
    ["unknown rejection", { body: { ok: false, code: "future-code", message: "DO NOT DISPLAY" } }, "error", "service-rejected"],
    ["empty object", { body: {} }, "error", "invalid-response"],
    ["null json", { body: null }, "error", "invalid-response"],
    ["non-json 2xx", { jsonError: true }, "error", "invalid-response"],
    ["unauthorized 401", { ok: false, status: 401, body: { ok: false } }, "error", "invalid-token"],
    ["unauthorized 403", { ok: false, status: 403, body: { ok: false } }, "error", "invalid-token"],
    ["http error", { ok: false, status: 500, body: { ok: false } }, "error", "http-error"],
    ["network error", { networkError: true }, "error", "request-failed"],
  ] as const;
  for (const [name, responseCase, expectedStatus, expectedError] of cases) {
    const result = await runTarget(target, regularTab, responseCase, {
      storage: { lastStatus: "error", lastErrorCode: "unknown-service-error", lastErrorParams: { httpStatus: 500 } },
    });
    assertMinimalPayload(parsePayload(result.requests));
    assert(result.state.lastStatus === expectedStatus, `${target}/${name} status must be ${expectedStatus}.`);
    assert(result.state.lastErrorCode === expectedError, `${target}/${name} error must be ${expectedError}.`);
    if (name === "success") assert(JSON.stringify(result.state.lastErrorParams) === "{}", `${target}/success must clear stale error params.`);
    if (name === "http error") {
      const params = result.state.lastErrorParams;
      assert(params && typeof params === "object" && "httpStatus" in params && params.httpStatus === 500
        && Object.keys(params).length === 1, `${target}/http error must retain only the status parameter.`);
    }
    assert(!("lastMessage" in result.state), `${target}/${name} must not persist localized lastMessage.`);
    assert(!JSON.stringify(result.state).includes("DO NOT DISPLAY"), `${target}/${name} must not persist arbitrary service messages.`);
  }

  const missingToken = await runTarget(target, regularTab, {}, { storage: { token: "" } });
  assert(missingToken.requests.length === 0, `${target} must not request without a token.`);
  assert(missingToken.state.lastStatus === "needs-config", `${target} missing token status must need config.`);
  assert(missingToken.state.lastErrorCode === "missing-token", `${target} missing token must use a stable error code.`);

  const privateResult = await runTarget(target, { ...regularTab, incognito: true });
  assert(privateResult.requests.length === 0, `${target} private tabs must not send a request.`);
  assert(privateResult.state.lastStatus === "private", `${target} private tabs must use private status.`);

  const internalResult = await runTarget(target, { ...regularTab, url: target === "firefox" ? "about:addons" : "chrome://extensions" });
  assert(internalResult.requests.length === 0, `${target} internal pages must not send a request.`);
  assert(internalResult.state.lastStatus === "disconnected", `${target} internal pages must be disconnected.`);

}

const localeContext = vm.createContext({ console });
vm.runInContext(await readFile(join(roots.chromium, "generated/messages.js"), "utf8"), localeContext);
vm.runInContext(await readFile(join(roots.chromium, "i18n.js"), "utf8"), localeContext);
assert(vm.runInContext('PatinaI18n.message("zh-CN", "status.synced")', localeContext) === "已同步", "Chinese status must resolve.");
assert(vm.runInContext('PatinaI18n.message("en-US", "status.synced")', localeContext) === "Synced", "English status must resolve.");
assert(vm.runInContext('PatinaI18n.normalizeLocale("en")', localeContext) === "en-US", "Legacy en locale must migrate.");
assert(vm.runInContext('PatinaI18n.normalizeLocale("future")', localeContext) === "zh-CN", "Unknown locales must fail closed to zh-CN.");
for (const locale of ["zh-CN", "en-US", "ru-RU", "es"]) {
  for (const key of [
    "status.disabled", "status.disconnected", "status.connected", "status.connecting", "status.needsConfig",
    "status.synced", "status.foregroundMismatch",
    "status.configured", "status.private", "status.saving", "status.error", "error.invalidToken",
    "error.missingToken", "error.webRecordingDisabled", "error.invalidResponse", "error.serviceRejected",
    "error.requestFailed", "error.unknownService",
  ]) {
    const rendered = vm.runInContext(`PatinaI18n.message(${JSON.stringify(locale)}, ${JSON.stringify(key)})`, localeContext);
    assert(typeof rendered === "string" && rendered.length > 0 && !rendered.includes("undefined"), `${locale}/${key} must render completely.`);
  }
  const http = vm.runInContext(`PatinaI18n.message(${JSON.stringify(locale)}, "error.httpError", { httpStatus: 503 })`, localeContext);
  assert(http.includes("503") && !http.includes("{httpStatus}"), `${locale}/error.httpError must replace named parameters.`);
}
let missingParameterFailed = false;
try { vm.runInContext('PatinaI18n.message("en-US", "error.httpError")', localeContext); } catch { missingParameterFailed = true; }
assert(missingParameterFailed, "Missing localization parameters must fail closed.");

for (const target of ["chromium", "firefox"] as const) {
  const statusContext = vm.createContext({ console, Date, TextEncoder });
  vm.runInContext(await readFile(join(roots[target], "background-status.js"), "utf8"), statusContext);
  const encode = vm.runInContext("PatinaStatus.observationBody", statusContext);
  const body = (page: unknown, technical: unknown) => encode(page, technical)?.body;
  const page = { url: "https://page.example/?q=x#p", title: "Title", favIconUrl: "https://page.example/icon" };
  const technical = { browserKind: "firefox", extensionVersion: "0.2.2", browserClientId: "fixture" };
  const base = { protocolVersion: 1, incognito: false };
  const extra = Object.freeze({ ...page, ...technical, tabId: 24, token: "private", eventReason: "manual" });
  deepStrictEqual(JSON.parse(body(extra, null)), { ...base, ...page });
  deepStrictEqual(JSON.parse(body(extra, extra)), { ...base, ...page, ...technical });
  deepStrictEqual(JSON.parse(body(null, extra)), { ...base, url: "about:blank", ...technical });
  deepStrictEqual(JSON.parse(body(null, null)), { ...base, url: "about:blank" });
  const icons = ["a".repeat(8192), "😀".repeat(4096)];
  for (const icon of icons) {
    const withIcon = { ...page, favIconUrl: icon };
    deepStrictEqual(JSON.parse(body(withIcon, null)), { ...base, ...withIcon });
    const above = JSON.parse(body({ ...page, favIconUrl: icon + "a" }, null));
    assert(!("favIconUrl" in above), target + " icon limit is in UTF-16 code units");
  }
  // The serialized size includes escaping, multibyte characters and technical fields.
  const edge = { ...page, title: "界\n\"😀".repeat(120) };
  const free = 65536 - Buffer.byteLength(JSON.stringify({ ...base, ...edge, ...technical }));
  edge.url += "a".repeat(free);
  deepStrictEqual(JSON.parse(body(edge, technical)), { ...base, ...edge, ...technical });
  const over = { ...edge, url: edge.url + "b" };
  assert(encode(edge, technical).includesIcon && !encode(over, technical).includesIcon,
    "an icon removed to fit the request must not be remembered as sent");
  deepStrictEqual(JSON.parse(body(over, technical)), { ...base, ...technical, url: over.url, title: over.title });
  const normalize = (value: Record<string, unknown>) => JSON.parse(JSON.stringify(
    vm.runInContext(`PatinaStatus.normalizeStoredState(${JSON.stringify(value)})`, statusContext),
  )) as { state: Record<string, unknown>; patch: Record<string, unknown>; removeKeys: string[] };
  for (const [name, input, errorCode] of [
    ["empty", {}, "none"],
    ["legacy invalid token", { lastStatus: "error", lastMessage: "Invalid token" }, "invalid-token"],
    ["legacy missing token", { lastStatus: "needs-config", lastMessage: "请填写 Token" }, "missing-token"],
    ["legacy disabled", { lastStatus: "disabled", lastMessage: "网页同步未开启" }, "web-recording-disabled"],
    ["corrupt", { lastStatus: 42, lastErrorCode: [], lastErrorParams: { httpStatus: 900 }, lastSeenAt: "bad" }, "none"],
  ] as const) {
    const migrated = normalize(input as Record<string, unknown>);
    assert(migrated.state.lastErrorCode === errorCode, `${target}/${name} migration must map to ${errorCode}.`);
    assert(migrated.state.statusSchemaVersion === 1, `${target}/${name} migration must set schema version 1.`);
    assert(!("lastMessage" in migrated.state), `${target}/${name} migration must remove lastMessage.`);
    const applied = { ...input, ...migrated.patch };
    for (const key of migrated.removeKeys) delete (applied as Record<string, unknown>)[key];
    const repeated = normalize(applied as Record<string, unknown>);
    assert(Object.keys(repeated.patch).length === 0 && repeated.removeKeys.length === 0, `${target}/${name} migration must be idempotent.`);
  }
}

console.log("Runtime privacy, failure, migration, and locale matrix passed.");

// Exercise the shipped workers across changes, rather than only isolated payloads.
for (const target of ["chromium", "firefox"] as const) {
  const background = await runTarget(target, { ...regularTab }, {}, { focused: false });
  assert(background.requests.length === 0, target + " background window must not renew a page");
  const inactive = await runTarget(target, { ...regularTab, active: false });
  assert(inactive.requests.length === 0, target + " manual sync must not use an inactive fallback");
  for (const stop of ["blur", "internal", "private"]) {
    const tab = { ...regularTab };
    const runtime = await runTarget(target, tab, {}, { allowTechnicalData: false });
    if (stop === "blur") runtime.setFocused(false);
    else if (stop === "private") { tab.incognito = true; tab.url = "https://private.test/secret"; tab.title = "private title"; }
    else tab.url = "about:config";
    await vm.runInContext('sendActiveTab("periodic")', runtime.context);
    assert(runtime.requests.length === 2, target + "/" + stop + " must revoke a previously sent observation");
    const revoked = JSON.parse(runtime.requests[1].body!) as Record<string,unknown>;
    assert(revoked.url === "about:blank", "revocation uses a fixed non-page sentinel");
    assert(!("title" in revoked) && !("favIconUrl" in revoked), "revocation cannot expose private or internal page metadata");
    for (const key of FORBIDDEN_PAYLOAD_FIELDS) assert(!(key in revoked), "revocation must omit " + key);
    if (target === "firefox") for (const key of ["browserClientId","browserKind","extensionVersion"]) assert(!(key in revoked), "revocation must honor optional consent");
    await vm.runInContext('sendActiveTab("periodic")', runtime.context);
    assert(runtime.requests.length === 2, "a revoked background state cannot repeatedly send stops");
    Object.assign(tab, regularTab); runtime.setFocused(true);
    await vm.runInContext('sendActiveTab("manual")', runtime.context);
    assert(Number(runtime.requests.length) === 3, "returning requires a fresh page observation");
  }
  const tab = { ...regularTab };
  const runtime = await runTarget(target, tab, {}, { skipInitialSend: true });
  let entered!: () => void, release!: () => void;
  const started = new Promise<void>((resolve) => { entered = resolve; });
  const held = new Promise<void>((resolve) => { release = resolve; });
  runtime.holdRequest(entered, held);
  const first = vm.runInContext('sendActiveTab("manual")', runtime.context);
  await started;
  tab.url = "https://second.test/";
  const second = vm.runInContext('sendActiveTab("manual")', runtime.context);
  tab.url = "https://latest.test/";
  const latest = vm.runInContext('sendActiveTab("manual")', runtime.context);
  assert(runtime.requests.length === 1, "requests must be serialized while the first is in flight");
  release(); await Promise.all([first, second, latest]);
  assert(Number(runtime.requests.length) === 2 && JSON.parse(runtime.requests[1].body!).url === tab.url, "pending work must coalesce to the latest observation");
}
{
  const tab = { ...regularTab };
  const runtime = await runTarget("chromium", tab, {}, { skipInitialSend: true });
  let entered!: () => void, release!: () => void;
  const started = new Promise<void>((resolve) => { entered = resolve; });
  const held = new Promise<void>((resolve) => { release = resolve; });
  runtime.holdFavicon(entered, held);
  const work = vm.runInContext('sendActiveTab("manual")', runtime.context);
  await started;
  tab.incognito = true; tab.url = "https://private.test/";
  vm.runInContext('queueActiveTab("tab-updated")', runtime.context);
  release(); await work;
  assert(runtime.requests.length === 0, "a slow favicon cannot publish a page after its observation was invalidated");
}
console.log("Foreground, revocation, ordering, and bounded-worker timing matrix passed.");

// Chrome can report WINDOW_ID_NONE while a toolbar popup owns focus. The
// extensions menu may already have caused a stop before the popup opens.
{
  const run = await runTarget("chromium", regularTab, { body: { ok: true, enabled: true, changed: true } });
  const urls = () => run.requests.map((r) => JSON.parse(r.body!).url);
  run.focus(false);
  await run.advance(200);
  assert(urls().join() === [regularTab.url, "about:blank"].join(), "a missing popup cannot keep a page active");
  let owner = regularTab.windowId;
  run.setPopupQuery(async (windowId) => ({ ok: windowId === owner }));
  await run.uiApi.runtime.sendMessage({ type: "patina-popup-changed" }, () => {});
  await run.advance(200);
  assertMinimalPayload(parsePayload(run.requests.slice(2)));
  await new Promise<void>((resolve) => {
    run.uiApi.runtime.sendMessage({ type: "patina-send-active-tab" }, () => resolve());
  });
  assertMinimalPayload(parsePayload(run.requests.slice(3)));
  assert(run.state.lastStatus === "synced", "same-window toolbar sync must retain page confirmation");
  owner++;
  run.focus(false);
  await run.advance(200);
  assert(parsePayload(run.requests.slice(4)).url === "about:blank" && run.iconReads() === 3,
    "a popup in another window cannot renew the old page or read its icon");
}
{
  const run = await runTarget("chromium", regularTab, {}, { focused: false, skipInitialSend: true });
  const gate = Promise.withResolvers<void>();
  let visible = true;
  run.setPopupQuery(async () => ({ ok: visible }));
  run.holdFavicon(() => {}, gate.promise);
  await run.advance(200);
  assert(run.iconReads() === 1, "a focused popup must reach the icon read");
  visible = false;
  gate.resolve();
  await vm.runInContext("syncPromise", run.context);
  assert(!run.requests.length, "popup focus must be reconfirmed after the icon read");
}
for (const scenario of ["private", "rejected", "timeout"]) {
  const tab = { ...regularTab, incognito: scenario === "private" };
  const run = await runTarget("chromium", tab, {}, { focused: false, skipInitialSend: true });
  const late = Promise.withResolvers<{ ok: boolean }>();
  run.setPopupQuery(async () => {
    if (scenario === "rejected") throw new Error("popup closed");
    return scenario === "timeout" ? late.promise : { ok: true };
  });
  await run.advance(200);
  if (scenario === "timeout") {
    await run.advance(299);
    assert(vm.runInContext("syncPromise !== null", run.context), "the popup probe must still be pending");
    await run.advance(1);
    assert(vm.runInContext("syncPromise === null", run.context), "a stalled popup must release the worker at 300 ms");
    late.resolve({ ok: true });
    await run.advance(1);
  }
  assert(!run.requests.length && !run.iconReads(), scenario + " cannot authorize popup sync or icon access");
}

// Desktop anonymity is a storage policy: both clients retain the v1 observation
// shape and never persist the submitted identity or an inferred privacy mode.
for (const target of ["chromium", "firefox"] as const) {
  const tab = { ...regularTab, url: "https://anonymous-rule.test/private-path?q=private-query", title: "Anonymous rule title" };
  const runtime = await runTarget(target, tab, { body: { enabled: true, ok: true, changed: true } }, { allowTechnicalData: false });
  const submitted = JSON.parse(runtime.requests[0].body!);
  assert(submitted.url === tab.url && submitted.title === tab.title, "desktop must receive the current observation to apply its own anonymous rules");
  assert(!("anonymous" in submitted), "clients must not invent or cache desktop anonymous rules");
  const persisted = JSON.stringify([runtime.state, runtime.writes]);
  assert(!persisted.includes(tab.url) && !persisted.includes(tab.title), "successful anonymous ingestion cannot leave page identity in extension storage");
  tab.url = "https://normal-rule.test/"; tab.title = "Normal page";
  await vm.runInContext('sendActiveTab("manual")', runtime.context);
  assert(JSON.parse(runtime.requests[1].body!).url === tab.url, "restored tracking must send the new page rather than replay anonymous identity");
}

for (const target of ["chromium", "firefox"] as const) {
  const response: ResponseCase = { body: { enabled: true, ok: true, changed: false, reason: "foreground-browser-mismatch" } };
  const retry = await runTarget(target, { ...regularTab }, response);
  assert(retry.state.lastStatus === "foreground-mismatch", "a foreground mismatch must be visible");
  assert(await retry.fireTimer(1_000), "native-sample race must schedule a prompt retry");
  assert(retry.requests.length === 2, "native-sample retry sends a new observation");
  assert(!(await retry.fireTimer(1_000)), "continued rejection must not create a retry loop");
  const recovering = await runTarget(target, { ...regularTab }, response);
  response.body = { enabled: true, ok: true, changed: true };
  assert(await recovering.fireTimer(1_000), "a foreground mismatch must schedule a fresh observation");
  assert(recovering.state.lastStatus === "synced", "a recorded retry must clear the mismatch");
  response.body = { enabled: true, ok: true, changed: false };
  const tab = { ...regularTab };
  const invalidated = await runTarget(target, tab, response);
  tab.incognito = true; tab.url = "https://private.test/";
  vm.runInContext('queueActiveTab("tab-updated")', invalidated.context);
  assert(!(await invalidated.fireTimer(1_000)), "a new observation must cancel the pending retry");
  await invalidated.fireTimer(200);
  assert(invalidated.requests.length === 2 && JSON.parse(invalidated.requests[1].body!).url === "about:blank", "private transition revokes instead of retrying prior metadata");
  await invalidated.advance(1_000);
  invalidated.alarm();
  await invalidated.advance(200);
  assert(invalidated.requests.length === 2 && invalidated.state.webActivityPublished === false, "A stop acknowledged with changed:false must not trigger native or periodic retries.");
}

{
  const response = { body: { ok: true, changed: false } };
  const [chromium, firefox] = await Promise.all([
    runTarget("chromium", { ...regularTab }, response),
    runTarget("firefox", { ...regularTab }, response, { allowTechnicalData: false }),
  ]);
  chromium.focus(false);
  await chromium.advance(200);
  assert(!(await chromium.fireTimer(1_000)), "Chromium focus loss must cancel its retry");
  assert(await firefox.fireTimer(1_000), "Firefox must retain its independent retry");
  const stop = JSON.parse(chromium.requests[1].body!);
  const retry = JSON.parse(firefox.requests[1].body!);
  assert(stop.url === "about:blank" && stop.browserKind === "chrome", "Chromium must send a technical stop");
  assert(retry.url === regularTab.url && !("browserKind" in retry), "Firefox must still omit technical data");
}

for (const target of ["chromium","firefox"] as const) {
  const runtime = await runTarget(target, { ...regularTab, incognito: true, url: "https://private.test/" }, {}, { storage: { webActivityPublished: true }, allowTechnicalData: false });
  assert(runtime.requests.length === 1 && JSON.parse(runtime.requests[0].body!).url === "about:blank", "worker restart must revoke an earlier observation without private metadata");
  assert(runtime.state.webActivityPublished === false, "successful revocation clears persisted publication state");
}

// A selected tab in another window is not the foreground tab. Drive real
// listeners and compare timelines with and without background title churn.
for (const target of ["chromium", "firefox"] as const) {
  for (const next of ["page", "internal", "private"] as const) {
    for (const noisy of [false, true]) {
      const tab = { ...regularTab };
      const run = await runTarget(target, tab, {}, { skipInitialSend: true });
      await run.advance(200);
      const start = run.requests[0].at;
      tab.id++;
      tab.url = next === "internal" ? "about:blank" : "https://next.test/";
      tab.incognito = next === "private";
      run.activate();
      const other = { ...regularTab, windowId: tab.windowId + 1 };
      for (let ms = 100; ms <= 50_000; ms += 100) {
        await run.advance(100);
        if (noisy) run.update({ title: String(ms) }, other);
        if (ms === 30_000) run.alarm();
      }
      const label = target + "/" + next + (noisy ? " noisy" : " quiet");
      assert(run.requests.length === (next === "page" ? 3 : 2), label + " must handle the switch and alarm without extra sends");
      assert(run.requests[1].at - start <= 200, label + " must not defer foreground work more than 200 ms");
      if (next === "page") assert(run.requests[2].at - start >= 30_000 && run.requests[2].at - start <= 30_200, label + " must renew on alarm");
      for (const request of run.requests.slice(1)) {
        const payload = JSON.parse(request.body!);
        assert(payload.url === (next === "page" ? tab.url : "about:blank"), label + " must never replay the old page");
        if (next !== "page") assert(!("title" in payload) && !("favIconUrl" in payload), label + " must not expose a private page");
      }
    }
  }

  const tab = { ...regularTab };
  const run = await runTarget(target, tab, {}, { skipInitialSend: true });
  await run.advance(200);
  for (let i = 1; i <= 60; i++) {
    tab.title = String(i);
    run.update({ title: tab.title });
    await run.advance(20);
  }
  assert(run.requests.length > 1 && run.requests.length <= 7, target + " must coalesce foreground metadata without starving it");
  assert(JSON.parse(run.requests.at(-1)!.body!).title === tab.title, target + " must use the latest title");
  tab.id++; tab.url = "https://switch-b.test/"; run.activate();
  await run.advance(100);
  tab.id++; tab.url = "https://switch-c.test/"; run.activate();
  await run.advance(100);
  assert(JSON.parse(run.requests.at(-1)!.body!).url === tab.url, target + " must not extend the scheduling deadline on rapid switches");
  const removed = tab.id;
  tab.id++; tab.url = "https://after-close.test/"; run.closeTab(removed);
  await run.advance(200);
  assert(JSON.parse(run.requests.at(-1)!.body!).url === tab.url, target + " must recheck the remaining page");
  run.closeWindow();
  await run.advance(200);
  assert(JSON.parse(run.requests.at(-1)!.body!).url === "about:blank", target + " window removal must stop");
}
console.log("Foreground deadlines, noisy windows, metadata and closure passed.");

for (const target of ["chromium", "firefox"] as const) {
  for (const storage of [
    { port: undefined }, { port: "" }, { port: 1023 }, { port: "65536" }, { port: ["12345"] },
    { port: "bad" }, { token: true }, { token: [] }, { token: "  " },
  ]) {
    const run = await runTarget(target, { ...regularTab }, {}, { storage: { ...storage, webActivityPublished: true }, viaMessage: true });
    run.alarm();
    await run.advance(200);
    assert(!run.requests.length && run.state.lastStatus === "needs-config", target + " must reject incomplete or corrupt pairs");
    assert(run.state.webActivityPublished === false, target + " must forget revocation for an invalid pair");
  }
  const disconnected = { port: "", token: "", webActivityPublished: false, lastStatus: "needs-config", lastErrorCode: "none" };
  const replacement = { port: "23456", token: "replacement", webActivityPublished: false, lastStatus: "configured", lastErrorCode: "none" };
  const tab = { ...regularTab };
  const response: ResponseCase = { body: { ok: true, changed: false } };
  const run = await runTarget(target, tab, response);
  run.save(disconnected);
  run.alarm();
  await run.advance(2_000);
  assert(run.requests.length === 1, target + " disconnect must cancel pending retry and prevent periodic activity");
  tab.url = "about:blank";
  run.save(replacement);
  await run.advance(200);
  assert(run.requests.length === 1 && run.state.lastStatus === "configured", target + " new pair must not inherit a stop");
  tab.url = "https://new-pair.test/";
  run.update({ url: tab.url });
  await run.advance(200);
  const latest = run.requests.at(-1)!;
  assert(latest.url === "http://127.0.0.1:23456/web-activity" && latest.headers?.Authorization === "Bearer replacement"
    && JSON.parse(latest.body!).url === tab.url, target + " replacement must use only the new pair and current page");

  // The stored pair may change before its event, or while reading a response.
  for (const notify of [false, true]) {
    const held = await runTarget(target, { ...regularTab }, { body: { ok: true, changed: true } }, { skipInitialSend: true });
    const gate = Promise.withResolvers<void>();
    held.holdRequest(() => {}, gate.promise);
    await held.advance(200);
    assert(held.requests.length === 1, "must have a request in flight before replacing settings");
    if (notify) held.save(disconnected);
    else Object.assign(held.state, replacement);
    if (notify) assert(held.requests[0].signal?.aborted, target + " must abort an in-flight request on disconnect");
    gate.resolve();
    await vm.runInContext("syncPromise", held.context);
    assert(held.state.lastStatus === (notify ? "needs-config" : "configured") && held.state.webActivityPublished === false,
      target + " late response must not replace status or pending state");
  }

  const offline: ResponseCase = {};
  const revoked = await runTarget(target, { ...regularTab }, offline, { allowTechnicalData: false });
  offline.networkError = true;
  revoked.focus(false);
  await revoked.advance(200);
  assert(revoked.requests.length === 2 && JSON.parse(revoked.requests[1].body!).url === "about:blank"
    && revoked.state.webActivityPublished === true, target + " failed stop must stay pending");
  const resumed = await runTarget(target, { ...regularTab }, {}, {
    storage: revoked.state, allowTechnicalData: false, focused: false, skipInitialSend: true,
  });
  resumed.alarm();
  await resumed.advance(200);
  resumed.alarm();
  await resumed.advance(200);
  const stop = parsePayload(resumed.requests);
  assert(stop.url === "about:blank" && resumed.state.webActivityPublished === false, target + " must retry a failed stop exactly once after restart");
  if (target === "firefox") assert(Object.keys(stop).length === 3, "Firefox stop after restart must still respect consent");

  const hang: ResponseCase = { hangBody: true };
  const waiting = await runTarget(target, { ...regularTab }, hang, { skipInitialSend: true });
  await waiting.advance(200 + 4_999);
  assert(waiting.state.lastStatus === "connecting", target + " must not prematurely timeout the body");
  await waiting.advance(1);
  assert(waiting.requests[0].signal?.aborted && waiting.state.lastErrorCode === "request-failed", target + " must abort a hanging body at 5 s");
  waiting.alarm();
  await waiting.advance(200);
  hang.hangBody = false;
  waiting.activate();
  assert(waiting.requests[1].signal?.aborted, target + " navigation must immediately cancel body reads");
  await waiting.advance(200);
  assert(String(waiting.state.lastErrorCode) === "none" && waiting.requests.length === 3, target + " fresh observation must recover after abort");

  const delayed = await runTarget(target, { ...regularTab }, { hangFavicon: true }, { skipInitialSend: true });
  if (target === "firefox") delayed.setPermissions(() => new Promise(() => {}));
  await delayed.advance(200 + 1_999);
  assert(!delayed.requests.length, target + " must allow time for a normal lookup");
  await delayed.advance(1);
  const fallback = parsePayload(delayed.requests);
  if (target === "firefox") assert(!("browserClientId" in fallback), "a timed out permission query must not grant consent");

  for (const stopFails of [false, true]) {
    const errors: ResponseCase = { ok: false, status: 401 };
    const page = { ...regularTab };
    const failed = await runTarget(target, page, errors);
    assert(failed.state.lastErrorCode === "invalid-token", "expected initial authentication failure");
    page.url = "about:blank";
    errors.ok = !stopFails;
    errors.status = stopFails ? 401 : 200;
    failed.update({ url: page.url });
    await failed.advance(200);
    failed.save({ language: "es" });
    await failed.advance(1_000);
    assert(failed.requests.length === 2 && failed.state.lastErrorCode === "invalid-token" && failed.state.lastStatus === "disconnected",
      target + " stop or locale change must not erase the last page error");
    errors.ok = true; errors.status = 200;
    page.url = regularTab.url;
    failed.update({ url: page.url });
    await failed.advance(200);
    assert(String(failed.state.lastErrorCode) === "none", target + " successful page must clear the previous error");
  }
  const legacy = await runTarget(target, { ...regularTab, url: "about:blank" }, {}, {
    storage: { lastStatus: "error", lastMessage: "Invalid token" },
  });
  assert(legacy.state.lastErrorCode === "invalid-token" && !("lastMessage" in legacy.state), target + " real worker must migrate legacy errors before applying defaults");
}

{
  const tab = { ...regularTab };
  const run = await runTarget("firefox", tab);
  run.revoke();
  tab.url = "about:blank";
  run.activate();
  await run.advance(200);
  assert(Object.keys(JSON.parse(run.requests[1].body!)).length === 3, "revocation must remove technical fields even for a stop");
  run.setPermissions(async () => { throw new Error("permission unavailable"); });
  tab.url = regularTab.url;
  run.activate();
  await run.advance(200);
  assert(!("browserKind" in JSON.parse(run.requests[2].body!)), "failed permission read must not grant consent");
  const delayed = Promise.withResolvers<{ data_collection: string[] }>();
  run.setPermissions(() => delayed.promise);
  run.activate();
  await run.advance(200);
  tab.id++; tab.url = "https://newer.test/";
  run.setPermissions(async () => ({ data_collection: [] }));
  run.activate();
  await run.advance(200);
  delayed.resolve({ data_collection: ["technicalAndInteraction"] });
  await run.advance(2_000);
  assert(run.requests.length === 4 && JSON.parse(run.requests[3].body!).url === tab.url
    && !("browserKind" in JSON.parse(run.requests[3].body!)), "stale permissions cannot authorize or delay the new page");
}
console.log("Pairing, stale responses, timeout, restart, consent and connection-error regressions passed.");

const flush = () => new Promise<void>((resolve) => setImmediate(resolve));

for (const target of ["chromium", "firefox"] as const) {
  const embedded = await runTarget(target, { ...regularTab, favIconUrl: SMALL_ICON }, { faviconData: pngBlob(mediumPng) });
  assert(parsePayload(embedded.requests).favIconUrl === SMALL_ICON && !embedded.iconReads(),
    target + " must prefer a valid embedded PNG and avoid any cache lookup");
  assert(embedded.icons.closed === 1 && !embedded.icons.resized.length, "release the validated small image without resizing");
  for (const [oversizeAt, expected, sizes] of [
    [0, MEDIUM_ICON, [32]], [32, SMALL_ICON, [32, 16]], [16, undefined, [32, 16]],
  ] as const) {
    const large = await runTarget(target, { ...regularTab, favIconUrl: LARGE_ICON }, { oversizeAt });
    const payload = parsePayload(large.requests);
    assert(payload.favIconUrl === expected && large.icons.closed === 1, target + " must send only an in-budget PNG");
    deepStrictEqual(large.icons.resized, sizes);
  }
  const svg = 'data:image/svg+xml;base64,' + btoa('<svg xmlns="http://www.w3.org/2000/svg"><path d="M0 0h16v16H0z"/></svg>');
  const vector = await runTarget(target, { ...regularTab, favIconUrl: svg });
  assert(parsePayload(vector.requests).favIconUrl === svg && !vector.icons.decoded && !vector.iconReads(),
    "preserve small inline SVGs for desktop rendering without browser resource loading");
  const hugeGrid = Buffer.from(smallPng);
  hugeGrid.writeUInt32BE(65_536, 16);
  for (const favIconUrl of [
    undefined, "", "chrome://favicon/", "https://", regularTab.favIconUrl, "data:image/png;base64,!", "data:image/png;base64,YmFk",
    "data:image/svg+xml;base64,PHN2Zy8+", "data:image/png;base64," + "A".repeat(350_000),
    pngUrl(hugeGrid),
  ]) {
    const omitted = await runTarget(target, { ...regularTab, favIconUrl });
    assert(!("favIconUrl" in parsePayload(omitted.requests)), target + " may not send a remote URL, damaged or oversized icon");
    assert(omitted.iconReads() === (target === "chromium" && favIconUrl === regularTab.favIconUrl ? 1 : 0),
      "only Chromium with a browser-reported icon address may query its local cache");
    if (favIconUrl === pngUrl(hugeGrid) || (favIconUrl && favIconUrl.length > 350_000)) {
      assert(!omitted.icons.decoded, "bound both compressed input and PNG dimensions before decoding");
    }
  }
  const privateTab = await runTarget(target, { ...regularTab, incognito: true, favIconUrl: LARGE_ICON });
  assert(!privateTab.icons.decoded && !privateTab.iconReads() && !privateTab.requests.length, "skip even embedded icons on private tabs");
  const encoding = Promise.withResolvers<void>();
  const stalled = await runTarget(target, { ...regularTab, favIconUrl: LARGE_ICON }, { encodeGate: encoding.promise }, { skipInitialSend: true });
  await stalled.advance(2_200);
  assert(stalled.icons.closed === 1 && !("favIconUrl" in parsePayload(stalled.requests)), "release the bitmap at the deadline even while encoding");
  encoding.resolve();
  await flush();
  assert(stalled.icons.closed === 1 && stalled.requests.length === 1, "late canvas output must have no side effects");
  for (const timeout of [false, true]) {
    const tab = { ...regularTab, favIconUrl: SMALL_ICON };
    const gate = Promise.withResolvers<void>();
    const pending = await runTarget(target, tab, { decodeGate: gate.promise }, { skipInitialSend: true });
    await pending.advance(200);
    assert(pending.icons.decoded === 1 && !pending.requests.length, "decode must be in flight");
    if (timeout) {
      await pending.advance(2_000);
      assert(!("favIconUrl" in parsePayload(pending.requests)), "the page must proceed if decoding stalls");
    } else {
      tab.favIconUrl = MEDIUM_ICON;
    }
    gate.resolve();
    await flush();
    assert(!("favIconUrl" in parsePayload(pending.requests)) && pending.icons.closed === 1,
      target + " must discard a stale or late bitmap and release it exactly once");
  }
}
{
  const cached = await runTarget("chromium", regularTab, { faviconData: pngBlob(largePng) });
  assert(parsePayload(cached.requests).favIconUrl === MEDIUM_ICON, "scale the local Chromium cache image too");
  deepStrictEqual(cached.icons.redirects, ["error"]);
  const broken = await runTarget("chromium", regularTab, { faviconData: pngBlob(Buffer.from("bad")) });
  assert(!("favIconUrl" in parsePayload(broken.requests)), "a corrupt cache response must not reveal the icon address");
  const oversize = await runTarget("chromium", regularTab, { faviconData: pngBlob(Buffer.alloc(256 * 1024 + 1)) });
  assert(!oversize.icons.decoded && !("favIconUrl" in parsePayload(oversize.requests)), "bound cached images before decoding");
  const tab = { ...regularTab, favIconUrl: "" };
  const loading = await runTarget("chromium", tab, { faviconData: true });
  assert(!("favIconUrl" in parsePayload(loading.requests)) && !loading.iconReads(), "skip the browser default before an icon is known");
  tab.favIconUrl = "https://icons.example/favicon.ico";
  loading.update({ favIconUrl: tab.favIconUrl });
  await loading.advance(200);
  assert(parsePayload(loading.requests.slice(1)).favIconUrl === SMALL_ICON && loading.iconReads() === 1,
    "an icon-only update must retry the cache once a real icon becomes available");
}
console.log("Embedded and cached PNG selection, resizing, expiry, privacy and cleanup regressions passed.");

{
  const origin = "https://reader.example";
  const url = origin + "/article/private?view=full#details";
  const fallback = origin + "/favicon.ico";
  const icon = origin + "/images/a_1-small.v2.PNG";
  const limit = origin + "/" + "i".repeat(251) + ".jpg";
  const longestHost = ["a".repeat(63), "b".repeat(63), "c".repeat(63), "d".repeat(49), "example.com"].join(".");
  const longestHint = "https://" + longestHost + "/" + "i".repeat(251) + ".png";
  const accepted = { body: { ok: true, changed: true } };
  const longest = await runTarget("firefox", {
    ...regularTab, url: "https://" + longestHost + ":443/article", favIconUrl: longestHint + "?cache=1",
  }, accepted, { allowTechnicalData: false });
  assert(longestHost.length === 253 && Buffer.byteLength(longestHint) === 517
    && parsePayload(longest.requests).favIconUrl === longestHint, "desktop hints must fit the maximum DNS name and icon path");
  for (const [favIconUrl, expected] of [
    [icon + "?version=1#art", icon], [limit, limit], [limit.replace(".jpg", ".jpeg"), fallback],
    ["https://READER.example:443/a.jpeg", origin + "/a.jpeg"], [origin + "/a.gif", origin + "/a.gif"],
    ["https://cdn.example/icons/user.png?t=secret", fallback], ["http://reader.example/a.png", fallback],
    ["https://user:pass@reader.example/a.ico", fallback], [origin + ":8443/a.png", fallback],
    [origin + "//a.png", fallback], [origin + "/a%20b.png", fallback], [origin + "/a;id=1.png", fallback],
    [origin + "/a.webp", fallback], [origin + "/download", fallback],
    ["", undefined], [undefined, undefined], ["https://", undefined], ["file:///a.ico", undefined],
    ["data:image/png;base64,YmFk", undefined], [SMALL_ICON, SMALL_ICON],
  ] as const) {
    const run = await runTarget("firefox", { ...regularTab, url, favIconUrl }, accepted, { allowTechnicalData: false });
    const page = parsePayload(run.requests);
    assert(page.url === url && page.favIconUrl === expected, "Firefox must project only the permitted same-origin icon hint");
    assert(!run.iconReads() && !("browserKind" in page) && !("browserClientId" in page) && !("extensionVersion" in page),
      "Firefox must not fetch icons or add technical data without consent");
    assert(!JSON.stringify(run.writes).includes("reader.example"), "icon hints must not enter browser storage");
  }
  for (const address of [
    "http://reader.example/", "https://reader.example:8443/", "https://test:pass@reader.example/",
    "https://localhost/", "https://app.localhost/", "https://intranet/", "https://127.0.0.1/",
    "https://[::1]/", "https://127.1/", "https://server.local/", "https://home.arpa/", "https://site.onion/",
    "https://" + "x".repeat(64) + ".example.com/", "https://" + longestHost.replace("example.com", "examples.com") + "/",
    fallback,
  ]) {
    const run = await runTarget("firefox", { ...regularTab, url: address, favIconUrl: fallback });
    assert(!("favIconUrl" in parsePayload(run.requests)), "ineligible page or page path reused as icon");
  }
  const file = await runTarget("firefox", { ...regularTab, url: icon + "?photo=1", favIconUrl: icon });
  assert(parsePayload(file.requests).favIconUrl === fallback, "a viewed image must never become its own icon hint");
  const chrome = await runTarget("chromium", { ...regularTab, url, favIconUrl: icon });
  assert(!("favIconUrl" in parsePayload(chrome.requests)) && chrome.iconReads() === 1, "Chromium keeps its local-only cache policy");
  const tab = { ...regularTab, url, favIconUrl: icon };
  const run = await runTarget("firefox", tab, accepted);
  assert(parsePayload(run.requests).favIconUrl === icon, "send the initial Firefox hint");
  tab.favIconUrl += "?v=2";
  run.update({ favIconUrl: tab.favIconUrl });
  await run.advance(200);
  assert(!("favIconUrl" in parsePayload(run.requests.slice(1))), "query-only changes must not resend a confirmed hint");
  tab.favIconUrl = "https://cdn.example/changed.png";
  run.update({ favIconUrl: tab.favIconUrl });
  await run.advance(200);
  assert(parsePayload(run.requests.slice(2)).favIconUrl === fallback, "a changed candidate must reach the desktop");
  tab.incognito = true;
  run.activate();
  await run.advance(200);
  const stop = parsePayload(run.requests.slice(3));
  assert(stop.url === "about:blank" && !("favIconUrl" in stop) && !run.iconReads(), "a private tab must send only a stop");

  for (const timeout of [false, true]) {
    const current = { ...regularTab, url, favIconUrl: icon };
    const pending = await runTarget("firefox", current, accepted, { skipInitialSend: true });
    const gate = Promise.withResolvers<{ data_collection: string[] }>();
    pending.setPermissions(() => gate.promise);
    await pending.advance(200);
    if (timeout) await pending.advance(2_000);
    else current.favIconUrl = fallback;
    gate.resolve({ data_collection: [] });
    await flush();
    assert(!("favIconUrl" in parsePayload(pending.requests)), "a stale hint or expired lookup must not accompany the page");
  }

  const longPage = { ...regularTab, url, title: "", favIconUrl: icon };
  longPage.url += "x".repeat(65536 - Buffer.byteLength(JSON.stringify({ protocolVersion: 1, url, incognito: false, title: "" })));
  const limited = await runTarget("firefox", longPage, accepted, { allowTechnicalData: false });
  assert(!("favIconUrl" in parsePayload(limited.requests)), "a hint cannot displace the page address");
  longPage.url = url;
  limited.update({ url });
  await limited.advance(200);
  assert(parsePayload(limited.requests.slice(1)).favIconUrl === icon, "an omitted hint must not count as sent");
}
console.log("Firefox same-origin icon hints, consent, revalidation, duplicate and budget checks passed.");

async function checkIconPrivacy() {
  const tab = { ...regularTab };
  const run = await runTarget("chromium", tab, { faviconData: true, body: { ok: true, changed: true } }, { skipInitialSend: true });
  for (let i = 0; i < 130; i++) {
    tab.url = "https://track.example/?q=" + i + "#fragment";
    run.update({ url: tab.url });
    await run.advance(200);
    const page = parsePayload([run.requests[i]]);
    assert(page.url === tab.url && page.favIconUrl === (i === 0 ? SMALL_ICON : undefined),
      "send a confirmed local icon once across same-host navigation, without losing page URLs");
  }
  run.focus(false);
  await run.advance(200);
  assert(!run.retainedPageKeys(), "losing focus must not leave visited URLs in the worker");
  run.save({ token: "", port: "" });
  await run.advance(200);
  assert(run.iconReads() === 130 && run.requests.length === 131, "only normal pages may read icons; losing focus should send exactly one stop");
  assert(!JSON.stringify(run.writes).includes("track.example"), "no icon URL keys may be persisted");
  assert(!run.retainedPageKeys(), "worker retains complete page addresses as icon keys: " + run.retainedPageKeys());
  for (const update of [{ token: "" }, { port: "" }, { port: "34567", token: "next" }]) {
    const delayed = await runTarget("chromium", tab, { faviconData: true }, { skipInitialSend: true });
    const entered = Promise.withResolvers<void>(), gate = Promise.withResolvers<void>();
    delayed.holdFavicon(entered.resolve, gate.promise);
    await delayed.advance(200);
    await entered.promise;
    delayed.save(update);
    gate.resolve();
    await flush();
    assert(!delayed.retainedPageKeys() && !delayed.requests.length, "a late icon must not repopulate stale state or use a replaced pair");
  }
  const privateRun = await runTarget("chromium", { ...tab, incognito: true }, { faviconData: true });
  assert(!privateRun.iconReads() && !privateRun.requests.length, "private pages must never reach the local icon API");
}

async function checkBodyBudget(target: Target) {
  const tab = { ...regularTab, title: "界".repeat(22000), favIconUrl: "https://icon.example/" + "x".repeat(66030) };
  const run = await runTarget(target, tab, {}, { allowTechnicalData: false });
  const actual = parsePayload(run.requests);
  assert(Buffer.byteLength(run.requests[0].body!) <= 65536, target + " must bound optional fields before POST, got bytes " + Buffer.byteLength(run.requests[0].body!));
  assert(actual.url === tab.url && actual.title === "界".repeat(512) && !("favIconUrl" in actual), "long title or icon must not displace the page");
  assert((target === "chromium") === ("browserKind" in actual), "budgeting must respect Firefox consent");
  const escaped = await runTarget(target, { ...regularTab, title: "😀".repeat(511) + "\n\"end" });
  assert(parsePayload(escaped.requests).title === "😀".repeat(511) + "\n", "title limit counts complete Unicode characters");
  const base = { ...regularTab, url: "https://size.example/", title: "", favIconUrl: "" };
  const { title, favIconUrl, ...required } = parsePayload((await runTarget(target, base)).requests);
  const requiredBytes = Buffer.byteLength(JSON.stringify(required));
  for (const size of [65535, 65536, 65537]) {
    const url = base.url + "a".repeat(size - requiredBytes);
    const page = { ...regularTab, url, title: "\n\"界".repeat(150) };
    const measured = await runTarget(target, page, { body: { ok: true, changed: true } });
    await measured.advance(1200);
    if (size <= 65536) {
      const payload = parsePayload(measured.requests);
      assert(payload.url === url && Buffer.byteLength(measured.requests[0].body!) === size, target + " changed a valid boundary URL or byte size");
      assert(measured.state.lastStatus === "synced", "accepted boundary body must reach the receiver");
    } else {
      assert(!measured.requests.length && measured.state.lastStatus === "error" && measured.state.lastErrorCode === "payload-too-large"
        && !measured.state.webActivityPublished, target + " must fail locally before marking an oversized URL as published");
    }
  }
}

async function checkPageConfirmation(target: Target) {
  const tab = { ...regularTab };
  const response: ResponseCase = { body: { ok: true, changed: true } };
  const run = await runTarget(target, tab, response);
  const ui = localeRegistry["zh-CN"].ui;
  const badge = (popup: JSDOM["window"]) => popup.document.querySelector("#status-badge")!.textContent;
  const popup = await loadSharedPage(target, run, "popup");
  assert(badge(popup) === ui["status.synced"], "confirmed A must show success");
  const key = await vm.runInContext("confirmedPage", run.context);
  assert(key && !JSON.stringify([run.writes, run.requests]).includes(key), "page proof must stay in memory and out of HTTP");
  tab.url = "https://next.example/";
  const navigating = await loadSharedPage(target, run, "popup");
  assert(badge(navigating) !== ui["status.synced"], "same tab with a new URL before the event cannot inherit A's success");
  run.update({ url: tab.url });
  response.hangFavicon = true;
  if (target === "firefox") run.setPermissions(() => new Promise(() => {}));
  Object.assign(response, { ok: false, status: 401 });
  await run.advance(199);
  const early = await loadSharedPage(target, run, "popup");
  assert(early.document.querySelector("#tab-title")!.textContent === "next.example" && badge(early) !== ui["status.synced"],
    target + " popup must not apply A's success to B during coalescing");
  assert(badge(popup) !== ui["status.synced"], "open popup must revoke A's confirmation on navigation");
  await run.advance(2000);
  const waiting = await loadSharedPage(target, run, "popup");
  assert(run.requests.length === 1 && badge(waiting) !== ui["status.synced"], target + " last success must not survive a pending icon or consent lookup");
  await run.advance(1);
  assert(badge(waiting) === ui["status.error"], target + " B authentication failure must be shown");
  response.ok = true; response.status = 200; response.hangFavicon = false;
  run.setPermissions(async () => ({ data_collection: [] }));
  response.body = { ok: true, changed: false, reason: "foreground-browser-mismatch" };
  run.activate();
  await run.advance(200);
  assert(badge(early) === ui["status.foregroundMismatch"], "B mismatch must stay distinct from success");
  response.body = { ok: true, changed: true };
  await run.advance(1000);
  assert(badge(early) === ui["status.synced"], "B must show its own success");
  run.update({ status: "loading" });
  await flush();
  assert(badge(early) !== ui["status.synced"], "reloading the same URL must cancel the previous confirmation");
  await run.advance(200);
  assert(badge(early) === ui["status.synced"], "the reloaded page must obtain a fresh acknowledgement");
  const restart = await runTarget(target, tab, {}, { storage: run.state, skipInitialSend: true });
  const cold = await loadSharedPage(target, restart, "popup");
  assert(badge(cold) !== ui["status.synced"], "a restarted worker cannot prove the persisted confirmation");
  tab.id++;
  const beforeEvent = await loadSharedPage(target, run, "popup");
  assert(badge(beforeEvent) !== ui["status.synced"], "different active tab cannot inherit success before activation event");
  tab.incognito = true;
  run.activate();
  await flush();
  assert(badge(early) === ui["popup.privateBadge"], "private state takes precedence over all earlier acknowledgements");
  for (const win of [popup, navigating, early, waiting, cold, beforeEvent]) win.close();

  const oldTab = { ...regularTab };
  const stale = await runTarget(target, oldTab, { body: { ok: true, changed: true } }, { skipInitialSend: true });
  const gate = Promise.withResolvers<void>();
  stale.holdRequest(() => {}, gate.promise);
  await stale.advance(200);
  oldTab.url = "https://late.example/";
  stale.update({ url: oldTab.url });
  gate.resolve();
  await flush();
  const delayed = await loadSharedPage(target, stale, "popup");
  assert(stale.requests[0].signal?.aborted && badge(delayed) !== ui["status.synced"], "late A response must not confirm B");
  await stale.advance(200);
  assert(badge(delayed) === ui["status.synced"], "B's own response must remain usable after a late A response");
  delayed.close();
}

async function loadSharedPage(target: Target, run: Awaited<ReturnType<typeof runTarget>>, page: "options" | "popup") {
  const root = roots[target];
  const dom = new JSDOM(await readFile(join(root, page + ".html"), "utf8"), {
    runScripts: "outside-only", pretendToBeVisual: true, url: "https://extension.invalid/" + page + ".html",
  });
  Object.defineProperty(dom.window, target === "firefox" ? "browser" : "chrome", { value: run.uiApi });
  Object.defineProperty(dom.window.navigator, "locks", { value: run.locks });
  Object.defineProperty(dom.window.crypto, "subtle", { value: subtle });
  Object.assign(dom.window, { TextEncoder });
  Object.assign(dom.window, { setTimeout: run.setTimeout, clearTimeout: run.clearTimeout });
  const context = dom.getInternalVMContext();
  for (const script of ["background-status.js", "generated/messages.js", "platform.js", "i18n.js", page + ".js"]) {
    const filename = join(root, script);
    vm.runInContext(await readFile(filename, "utf8"), context, { filename });
  }
  await flush();
  return dom.window;
}

function editField(options: JSDOM["window"], id: string, value: string) {
  const input = options.document.querySelector<HTMLInputElement>(id)!;
  input.focus();
  input.value = value;
  input.dispatchEvent(new options.Event("input", { bubbles: true }));
}

async function checkPairingRoundTrip(target: Target, cleared: "#port" | "#token") {
  const first = { port: "14567", token: "fixture-a" };
  const second = { port: "25678", token: "fixture-b" };
  const calls: { at: number; receiver: string; paired: boolean; kind: string }[] = [];
  const tab = { ...regularTab };
  const run = await runTarget(target, tab, {
    route(request) {
      const receiver = request.url === `http://127.0.0.1:${first.port}/web-activity` ? "A"
        : request.url === `http://127.0.0.1:${second.port}/web-activity` ? "B" : "unexpected";
      const expected = receiver === "A" ? first : second;
      const paired = request.headers?.Authorization === `Bearer ${expected.token}`;
      const kind = JSON.parse(request.body!).url === "about:blank" ? "stop" : "page";
      calls.push({ at: request.at, receiver, paired, kind });
      // A rejects its formerly saved credential. B records only its own pair.
      return receiver === "B" && paired ? { body: { ok: true, changed: true } } : { ok: false, status: 401 };
    },
  }, { storage: first, skipInitialSend: true });

  await run.advance(200);
  const options = await loadSharedPage(target, run, "options");
  const popup = await loadSharedPage(target, run, "popup");
  try {
    const field = (id: string) => options.document.querySelector<HTMLInputElement>(id)!;
    const edit = (id: string, value: string) => editField(options, id, value);
    const status = () => options.document.querySelector("#status")!.textContent;
    const badge = () => popup.document.querySelector("#status-badge")!.textContent;
    const pendingStop = () => run.state.webActivityPublished === true;
    const send = popup.document.querySelector<HTMLButtonElement>("#send-tab")!;
    const form = options.document.querySelector<HTMLFormElement>("#options-form")!;
    const zh = localeRegistry["zh-CN"].ui;
    const es = localeRegistry.es.ui;
    const checkCalls = (expected: string) => {
      assert(calls.every((call) => call.paired) && calls.map((call) => call.receiver + ":" + call.kind).join(" ") === expected,
        target + " unexpected pairing sequence " + JSON.stringify(calls));
    };

    checkCalls("A:page");
    assert(status() === zh["error.invalidToken"] && badge() === zh["status.error"], target + " must surface the 401");
    tab.url = target === "firefox" ? "moz-extension://fixture/options.html" : "chrome-extension://fixture/options.html";
    run.activate();
    await run.advance(200);
    checkCalls("A:page A:stop");
    assert(status() === zh["error.invalidToken"] && pendingStop(), target + " failed stop must retain error and pending state");

    edit("#port", second.port);
    const optionsUrl = tab.url;
    tab.url = regularTab.url;
    run.activate();
    run.alarm();
    await run.advance(350);
    assert(options.document.activeElement === field("#port") && field("#port").value === second.port,
      target + " a background status change must not overwrite the focused draft");
    edit("#token", second.token);
    tab.url = optionsUrl;
    run.activate();
    await run.advance(200);
    const beforeSave = "A:page A:stop A:page A:stop";
    checkCalls(beforeSave);
    options.document.querySelector<HTMLButtonElement>("#language-button")!.click();
    options.document.querySelector<HTMLButtonElement>('[data-language-option="es"]')!.click();
    await flush();
    await run.advance(350);
    checkCalls(beforeSave);
    assert(status() === es["error.invalidToken"] && popup.document.documentElement.lang === "es", target + " language must refresh both pages without a POST");
    assert(field("#port").value === second.port && field("#token").value === second.token
      && run.state.port === first.port && run.state.token === first.token, target + " status and language must not mix draft with saved settings");

    form.requestSubmit();
    await flush();
    run.alarm();
    await run.advance(1_000);
    checkCalls(beforeSave);
    assert(status() === es["status.configured"] && !pendingStop(), target + " B must not receive a stop owned by A");
    tab.url = "https://saved.test/";
    run.activate();
    await run.advance(200);
    checkCalls(beforeSave + " B:page");
    assert(status() === es["status.synced"] && badge() === es["status.synced"] && !send.disabled, target + " B must recover both views");
    send.click();
    await flush();
    const delivered = beforeSave + " B:page B:page";
    checkCalls(delivered);
    assert(run.messages.filter((m) => m !== "patina-confirm-page").join() === "patina-send-active-tab", target + " popup must call the actual worker");

    edit(cleared, "");
    if (cleared === "#port") form.querySelector<HTMLButtonElement>('button[type="submit"]')!.click();
    else form.requestSubmit();
    await flush();
    run.activate();
    run.alarm();
    await run.advance(30_000);
    send.click();
    await flush();
    assert(run.messages.at(-1) === "open-options" && status() === es["status.needsConfig"], target + " disconnected popup must offer setup");
    // Even a message from a still-open old popup cannot use the removed credentials.
    await run.uiApi.runtime.sendMessage({ type: "patina-send-active-tab" }, () => {});
    await vm.runInContext("syncPromise", run.context);
    checkCalls(delivered);
    assert(run.state.port === "" && run.state.token === "" && !pendingStop(), target + " must persist a complete disconnect");
    const restarted = await runTarget(target, { ...regularTab }, {}, { storage: run.state, skipInitialSend: true });
    await restarted.advance(200);
    restarted.activate();
    restarted.alarm();
    await restarted.advance(30_000);
    await restarted.uiApi.runtime.sendMessage({ type: "patina-send-active-tab" }, () => {});
    await vm.runInContext("syncPromise", restarted.context);
    assert(restarted.requests.length === 0, target + " must stay disconnected across restart after clearing " + cleared);
  } finally {
    popup.close();
    options.close();
  }
}

async function checkPairingWriteRace(target: Target, phase: "connecting" | "synced") {
  const label = target + "/" + phase;
  const tab = { ...regularTab };
  const run = await runTarget(target, tab, { body: { ok: true, changed: true } }, { skipInitialSend: true });
  const options = await loadSharedPage(target, run, "options");
  const local = run.uiApi.storage.local;
  const set = local.set;
  const gate = Promise.withResolvers<void>();
  let blocked = false;
  // Suspend a write that has already passed the worker's pairing check.
  local.set = async (values) => {
    if (!blocked && values.lastStatus === phase) {
      blocked = true;
      await gate.promise;
    }
    await set(values);
  };
  try {
    await run.advance(200);
    assert(blocked, label + " must reach the worker write");
    tab.url = target === "firefox" ? "moz-extension://fixture/options.html" : "chrome-extension://fixture/options.html";
    run.activate();
    editField(options, "#token", "fixture-b");
    editField(options, "#port", "25678");
    options.document.querySelector<HTMLFormElement>("#options-form")!.requestSubmit();
    await flush();
    const savedWhileBlocked = run.state.port === "25678";
    gate.resolve();
    await flush();
    await run.advance(200);
    run.alarm();
    await run.advance(200);
    const expectedRequests = phase === "connecting" ? 0 : 1;
    assert(run.requests.length === expectedRequests && run.requests.every((request) =>
      request.url === "http://127.0.0.1:12345/web-activity" && JSON.parse(request.body!).url === regularTab.url),
      label + " must not transfer a pending stop to the new pair");
    assert(run.state.lastStatus === "configured" && run.state.webActivityPublished === false
      && options.document.querySelector("#status")!.textContent === localeRegistry["zh-CN"].ui["status.configured"],
      label + " must not let a delayed worker write replace the new status");
    assert(!savedWhileBlocked && run.state.port === "25678" && run.state.token === "fixture-b",
      label + " must serialize the new pair behind the earlier status write");
  } finally {
    gate.resolve();
    options.close();
  }
}

for (const target of ["chromium", "firefox"] as const) {
  await checkPairingRoundTrip(target, "#port");
  await checkPairingRoundTrip(target, "#token");
  await checkPairingWriteRace(target, "connecting");
  await checkPairingWriteRace(target, "synced");
}
console.log("Generated options, popup and background shared-storage round trips and write races passed.");
await checkIconPrivacy();
for (const target of ["chromium", "firefox"] as const) {
  await checkPageConfirmation(target);
  await checkBodyBudget(target);
}
console.log("Local icon privacy, page-specific confirmation, and UTF-8 request boundaries passed.");

for (const target of ["chromium", "firefox"] as const) {
  const tab = { ...regularTab, favIconUrl: SMALL_ICON };
  const synced = { body: { ok: true, changed: true } };
  const run = await runTarget(target, tab, synced);
  const latest = () => JSON.parse(run.requests.at(-1)!.body!);
  assert(latest().favIconUrl === SMALL_ICON, target + " must send the first embedded image");
  const repeat = async () => {
    run.alarm();
    assert(await run.fireTimer(200), "periodic sync must run after coalescing");
    return latest();
  };
  assert(!("favIconUrl" in await repeat()), target + " repeated a confirmed image");
  tab.favIconUrl = MEDIUM_ICON;
  assert((await repeat()).favIconUrl === MEDIUM_ICON, "changed artwork must refresh the same host");
  tab.favIconUrl = SMALL_ICON;
  assert((await repeat()).favIconUrl === SMALL_ICON, "returning to an earlier image is a change");
  tab.url = "https://other.example/path";
  assert((await repeat()).favIconUrl === SMALL_ICON, "the same image on a different host must be sent");
  assert(!("favIconUrl" in await repeat()), "a confirmed image on the new host should not repeat");
  await vm.runInContext('sendActiveTab("manual")', run.context);
  assert(latest().favIconUrl === SMALL_ICON, "manual sync must refresh the desktop cache");
  vm.runInContext("sentIcon.at -= ICON_RESEND_MS", run.context);
  assert((await repeat()).favIconUrl === SMALL_ICON, "a repeated observation must not extend the deadline");
  tab.incognito = true;
  assert((await repeat()).url === "about:blank" && !("favIconUrl" in latest()), "private pages only send a stop");
  tab.incognito = false;
  assert((await repeat()).favIconUrl === SMALL_ICON, "a private page must clear the previous confirmation");
  run.save({ token: "new-pair" });
  assert(await run.fireTimer(200), "replacing the pair must schedule an observation");
  assert(latest().favIconUrl === SMALL_ICON, "a different pair needs the image too");
  assert(!JSON.stringify(run.writes).includes(SMALL_ICON), "never persist image bytes in extension storage");

  const large = { ...tab, url: "https://limit.example/" + "x".repeat(65350) };
  const limited = await runTarget(target, large, synced);
  assert(!("favIconUrl" in parsePayload(limited.requests)), "long URLs must take priority over images");
  large.url = "https://limit.example/short";
  limited.update({ url: large.url });
  assert(await limited.fireTimer(200), "the new page must be observed even if its icon is unchanged");
  assert(JSON.parse(limited.requests[1].body!).favIconUrl === SMALL_ICON,
    "an icon omitted to fit a long URL must be sent on the next eligible page");

  for (const first of [{ networkError: true }, { body: { ok: true, changed: false } }]) {
    let calls = 0;
    const retry = await runTarget(target, tab, { route: () => ++calls === 1 ? first : synced });
    if ("networkError" in first) retry.alarm();
    assert(await retry.fireTimer("networkError" in first ? 200 : 1_000), "expected a retry after a missed update");
    assert(retry.requests.length === 2 && JSON.parse(retry.requests[1].body!).favIconUrl === SMALL_ICON,
      "a failed or unconfirmed send must not suppress the retry image");
  }
}
console.log("Both workers resend icons after missed updates, pairing changes and cache expiry.");
