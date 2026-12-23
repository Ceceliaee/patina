// Target copies are generated from this shared source.
(() => {
  const STATUS_SCHEMA_VERSION = 1;
  const FAVICON_URL_MAX_CODE_UNITS = 8192;
  const ERROR_CODES = new Set<ErrorCode>([
    "none", "missing-token", "invalid-token", "web-recording-disabled", "http-error",
    "invalid-response", "service-rejected", "request-failed", "unknown-service-error", "payload-too-large",
  ]);
  const STATUS_CODES = new Set<StatusCode>([
    "disabled", "configured", "connecting", "connected", "disconnected", "private",
    "needs-config", "error", "synced", "foreground-mismatch",
  ]);
  const DEFAULT_STATUS_STATE = Object.freeze({
    lastStatus: "disabled",
    lastErrorCode: "none",
    lastErrorParams: Object.freeze({}),
    lastSeenAt: 0,
    statusSchemaVersion: STATUS_SCHEMA_VERSION,
  });

  // The worker, popup and settings pages share the same extension origin.
  // Serialize only storage transactions. Never hold the lock for a network response.
  function withPairingLock<T>(operation: () => Promise<T>): Promise<T> {
    return navigator.locks.request("patina-web-sync-pairing", operation);
  }

  function normalizePort(value: unknown) {
    if (typeof value !== "string" && typeof value !== "number") return "";
    const raw = String(value).trim();
    if (!/^\d{1,5}$/.test(raw)) return "";
    const port = Number(raw);
    return port >= 1024 && port <= 65535 ? String(port) : "";
  }

  function normalizeToken(value: unknown) {
    return typeof value === "string" ? value.trim() : "";
  }

  // Project only wire fields. A stop has no page and consent governs the entire technical group.
  function observationBody(page: WebSyncPage | null, technical: WebSyncTechnical | null) {
    const payload = {
      protocolVersion: 1,
      url: page?.url ?? "about:blank",
      incognito: false,
      title: page?.title,
      favIconUrl: page?.favIconUrl,
      browserClientId: technical?.browserClientId,
      browserKind: technical?.browserKind,
      extensionVersion: technical?.extensionVersion,
    };
    if (payload.title && payload.title.length > 512) {
      payload.title = Array.from(payload.title.slice(0, 1024)).slice(0, 512).join("");
    }
    if (payload.favIconUrl && payload.favIconUrl.length > FAVICON_URL_MAX_CODE_UNITS) delete payload.favIconUrl;
    const encoder = new TextEncoder();
    for (const field of ["favIconUrl", "title", null] as const) {
      const body = JSON.stringify(payload);
      if (body.length <= 65536 && encoder.encode(body).byteLength <= 65536) {
        return { body, includesIcon: Boolean(payload.favIconUrl) };
      }
      if (field) delete payload[field];
    }
    return null;
  }

  async function digestKey(parts: unknown[]) {
    const value = JSON.stringify(parts);
    const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(value));
    return btoa(String.fromCharCode(...new Uint8Array(digest)));
  }

  // A popup confirmation depends on the full URL. A favicon belongs to one host.
  async function pageKey(tab: WebSyncTab, lastSeenAt: number) {
    if (tab.incognito || tab.id === undefined || !tab.url) return "";
    return digestKey([tab.windowId, tab.id, tab.url, lastSeenAt]);
  }

  function iconKey(pageUrl: string, image: string) {
    return digestKey([new URL(pageUrl).hostname, image]);
  }

  function isRecord(value: unknown): value is Record<string, unknown> {
    return !!value && typeof value === "object" && !Array.isArray(value);
  }

  function safeParams(value: unknown): ErrorParams {
    if (!isRecord(value)) return {};
    const httpStatus = Number(value.httpStatus);
    return Number.isInteger(httpStatus) && httpStatus >= 100 && httpStatus <= 599
      ? { httpStatus }
      : {};
  }

  function legacyErrorCode(status: StatusCode, message: unknown): ErrorCode {
    const value = String(message || "").trim().toLowerCase();
    if (!value) return status === "error" ? "unknown-service-error" : "none";
    if (
      value.includes("invalid web activity token") || value.includes("invalid token")
      || value.includes("unauthorized") || (value.includes("token") && value.includes("无效"))
    ) return "invalid-token";
    if ((value.includes("missing") && value.includes("token")) || value.includes("请填写 token")) {
      return "missing-token";
    }
    if (value.includes("web recording is off") || value.includes("网页同步未开启")) {
      return "web-recording-disabled";
    }
    return "unknown-service-error";
  }

  function hasCode<T extends string>(codes: ReadonlySet<T>, value: unknown): value is T {
    return codes.has(value as T);
  }

  function normalizeStoredState(raw: Record<string, unknown>) {
    const status = hasCode(STATUS_CODES, raw?.lastStatus) ? raw.lastStatus : "disabled";
    const legacyMessage = String(raw?.lastMessage || "").trim();
    const requestedErrorCode = String(raw?.lastErrorCode || "");
    const errorCode = hasCode(ERROR_CODES, requestedErrorCode)
      ? requestedErrorCode
      : legacyErrorCode(status, legacyMessage);
    const state: StoredSettings = {
      ...raw,
      lastStatus: status,
      lastErrorCode: errorCode,
      lastErrorParams: safeParams(raw?.lastErrorParams),
      lastSeenAt: typeof raw?.lastSeenAt === "number" && Number.isFinite(raw.lastSeenAt) ? raw.lastSeenAt : 0,
      statusSchemaVersion: STATUS_SCHEMA_VERSION,
    };
    delete state.lastMessage;
    const patch: Partial<StatusState> = {};
    const keys: (keyof StatusState)[] = ["lastStatus", "lastErrorCode", "lastErrorParams", "lastSeenAt", "statusSchemaVersion"];
    keys.forEach(<K extends keyof StatusState>(key: K) => {
      if (JSON.stringify(raw?.[key]) !== JSON.stringify(state[key])) patch[key] = state[key];
    });
    return { state, patch, removeKeys: Object.hasOwn(raw || {}, "lastMessage") ? ["lastMessage"] : [] };
  }

  function statusPatch(lastStatus: StatusCode, lastErrorCode: ErrorCode = "none", lastErrorParams: ErrorParams = {}): StatusState {
    if (!STATUS_CODES.has(lastStatus)) throw new Error(`Unknown Patina status: ${lastStatus}`);
    if (!ERROR_CODES.has(lastErrorCode)) throw new Error(`Unknown Patina error code: ${lastErrorCode}`);
    return {
      lastStatus,
      lastErrorCode,
      lastErrorParams: safeParams(lastErrorParams),
      lastSeenAt: Date.now(),
      statusSchemaVersion: STATUS_SCHEMA_VERSION,
    };
  }

  function mapServiceErrorCode(code: unknown): ErrorCode {
    const value = String(code || "").trim().toLowerCase();
    if (["invalid-token", "invalid-web-activity-token", "unauthorized"].includes(value)) return "invalid-token";
    if (["missing-token", "web-activity-token-required"].includes(value)) return "missing-token";
    if (value === "web-recording-disabled") return "web-recording-disabled";
    return value ? "service-rejected" : "unknown-service-error";
  }

  function classifyBridgeResponse(response: Pick<Response, "status" | "ok">, data: unknown, jsonParsed: boolean): BridgeResult {
    const status = Number(response?.status) || 0;
    if (
      jsonParsed && isRecord(data)
      && data.enabled === false && data.code === "web-recording-disabled"
    ) {
      return { lastStatus: "disabled", lastErrorCode: "web-recording-disabled", lastErrorParams: {} };
    }
    if (!response?.ok) {
      return status === 401 || status === 403
        ? { lastStatus: "error", lastErrorCode: "invalid-token", lastErrorParams: {} }
        : { lastStatus: "error", lastErrorCode: "http-error", lastErrorParams: { httpStatus: status } };
    }
    if (!jsonParsed || !isRecord(data)) {
      return { lastStatus: "error", lastErrorCode: "invalid-response", lastErrorParams: {} };
    }
    if (data.enabled === false) {
      return { lastStatus: "disabled", lastErrorCode: "web-recording-disabled", lastErrorParams: {} };
    }
    if (typeof data.ok !== "boolean") {
      return { lastStatus: "error", lastErrorCode: "invalid-response", lastErrorParams: {} };
    }
    if (data.ok !== true) {
      return { lastStatus: "error", lastErrorCode: mapServiceErrorCode(data.code), lastErrorParams: {} };
    }
    let lastStatus: StatusCode = "connected";
    if (data.changed === true) lastStatus = "synced";
    else if (data.changed === false && data.reason === "foreground-browser-mismatch") lastStatus = "foreground-mismatch";
    return { acknowledged: true, lastStatus, lastErrorCode: "none", lastErrorParams: {} };
  }

  globalThis.PatinaStatus = Object.freeze({
    DEFAULT_STATUS_STATE, STATUS_SCHEMA_VERSION, FAVICON_URL_MAX_CODE_UNITS,
    classifyBridgeResponse, normalizePort, normalizeToken,
    normalizeStoredState, statusPatch, withPairingLock, observationBody, pageKey, iconKey,
  });
})();
