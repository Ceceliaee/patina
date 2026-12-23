import type { SupportedLocale } from "../../locales/registry.ts";
import type { UiMessageKey, UiMessages } from "../../locales/schema.ts";

// Classic scripts share these bindings through globalThis. The catalog and
// browser storage contain data, never executable modules.
declare global {
  type StatusCode =
    | "disabled" | "configured" | "connecting" | "connected" | "disconnected"
    | "private" | "needs-config" | "error" | "synced" | "foreground-mismatch";
  type ErrorCode =
    | "none" | "missing-token" | "invalid-token" | "web-recording-disabled" | "http-error"
    | "invalid-response" | "service-rejected" | "request-failed" | "unknown-service-error" | "payload-too-large";
  type ErrorParams = { httpStatus?: number };
  type BridgeResult = {
    lastStatus: StatusCode;
    lastErrorCode: ErrorCode;
    lastErrorParams?: ErrorParams;
    acknowledged?: true;
  };
  type StatusState = {
    lastStatus: StatusCode;
    lastErrorCode: ErrorCode;
    lastErrorParams: ErrorParams;
    lastSeenAt: number;
    statusSchemaVersion: number;
  };
  type WebSyncPair = { port?: unknown; token?: unknown };
  type StoredSettings = StatusState & WebSyncPair & {
    language?: unknown;
    webActivityPublished?: unknown;
    [key: string]: unknown;
  };
  type WebSyncLocale = SupportedLocale;
  type MessageKey = UiMessageKey;
  type SettingsPatch = Partial<StatusState> & {
    clientId?: string;
    language?: WebSyncLocale;
  };

  var PatinaStatus: Readonly<{
    DEFAULT_STATUS_STATE: Readonly<StatusState>;
    STATUS_SCHEMA_VERSION: number;
    FAVICON_URL_MAX_CODE_UNITS: number;
    observationBody(page: WebSyncPage | null, technical: WebSyncTechnical | null): { body: string; includesIcon: boolean } | null;
    iconKey(pageUrl: string, image: string): Promise<string>;
    pageKey(tab: WebSyncTab, lastSeenAt: number): Promise<string>;
    classifyBridgeResponse(response: Pick<Response, "ok" | "status">, data: unknown, jsonParsed: boolean): BridgeResult;
    normalizePort(value: unknown): string;
    normalizeToken(value: unknown): string;
    normalizeStoredState(raw: Record<string, unknown>): {
      state: StoredSettings;
      patch: SettingsPatch;
      removeKeys: string[];
    };
    statusPatch(lastStatus: StatusCode, lastErrorCode?: ErrorCode, lastErrorParams?: ErrorParams): StatusState;
    withPairingLock<T>(operation: () => Promise<T>): Promise<T>;
  }>;

  var PatinaPlatform: Readonly<{
    observeToolbarFocus(): void;
    onPageChanged(listener: () => void): void;
    onStorageChanged(listener: (changes: WebSyncStorageChanges, areaName: string) => void): void;
    openOptionsPage(): Promise<void>;
    queryTabs(query: WebSyncQuery): Promise<WebSyncTab[]>;
    sendMessage(message: WebSyncMessage): Promise<WebSyncReply>;
    storageGet(keys: WebSyncStorageKeys): Promise<Record<string, unknown>>;
    storageRemove(keys: string | string[]): Promise<void>;
    storageSet(values: WebSyncStorageUpdate): Promise<void>;
  }>;

  var PatinaLocaleCatalog: Readonly<{
    defaultLocale: SupportedLocale;
    messages: Record<SupportedLocale, UiMessages>;
    displayNames: Record<SupportedLocale, string>;
  }>;
  var PatinaI18n: Readonly<{
    applyDocument(locale: SupportedLocale, root?: Document): SupportedLocale;
    displayNames: typeof PatinaLocaleCatalog.displayNames;
    message(locale: SupportedLocale, key: UiMessageKey, params?: Record<string, string | number | undefined>): string;
    normalizeLocale(locale: unknown): SupportedLocale;
  }>;
}
