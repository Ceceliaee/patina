// Only the WebExtension APIs used by the two classic scripts and shared pages.
// Each background script runs in its own browser. The UI detects the available API.
interface WebSyncTab {
  id?: number;
  windowId: number;
  active: boolean;
  incognito?: boolean;
  url?: string;
  title?: string;
  favIconUrl?: string;
}

interface WebSyncQuery {
  active: boolean;
  windowId?: number;
  lastFocusedWindow?: boolean;
}

type WebSyncStorageKeys = string | string[] | Record<string, unknown> | null;
type WebSyncStorageChanges = Record<string, { oldValue?: unknown; newValue?: unknown }>;
type WebSyncStorageUpdate = SettingsPatch & { port?: string; token?: string; webActivityPublished?: boolean };
type WebSyncMessage =
  | { type: "patina-send-active-tab" }
  | { type: "patina-popup-changed" }
  | { type: "patina-popup-focus"; windowId: number }
  | { type: "patina-confirm-page"; key: string };
type WebSyncReply = { ok: boolean };

interface WebSyncEvent<Args extends unknown[] = [], Result = void> {
  addListener(listener: (...args: Args) => Result): void;
}

interface WebSyncRuntime {
  getManifest(): { version: string };
  openOptionsPage(): Promise<void>;
  onInstalled: WebSyncEvent;
  onStartup: WebSyncEvent;
}

interface WebSyncApi {
  runtime: WebSyncRuntime;
  alarms: {
    create(name: string, options: { periodInMinutes: number }): void | Promise<void>;
    onAlarm: WebSyncEvent<[{ name: string }]>;
  };
  storage: {
    local: {
      get(keys: WebSyncStorageKeys): Promise<Record<string, unknown>>;
      set(values: WebSyncStorageUpdate): Promise<void>;
      remove(keys: string | string[]): Promise<void>;
    };
    onChanged: WebSyncEvent<[WebSyncStorageChanges, string]>;
  };
  tabs: {
    query(query: WebSyncQuery): Promise<WebSyncTab[]>;
    onActivated: WebSyncEvent<[{ windowId: number }]>;
    onRemoved: WebSyncEvent<[number, { windowId: number }]>;
    onUpdated: WebSyncEvent<[number, Partial<WebSyncTab> & { status?: string }, WebSyncTab]>;
  };
  windows: {
    WINDOW_ID_NONE: number;
    getLastFocused(): Promise<{ id: number; focused: boolean; incognito?: boolean }>;
    onRemoved: WebSyncEvent<[number]>;
    onFocusChanged: WebSyncEvent<[number]>;
  };
}

declare function importScripts(...urls: string[]): void;

declare var chrome: WebSyncApi & {
  extension: { getViews(filter: { type: "popup" }): Window[] };
  windows: WebSyncApi["windows"] & {
    getCurrent(): Promise<{ id: number; incognito: boolean }>;
  };
  runtime: WebSyncRuntime & {
    getURL(path: string): string;
    lastError?: { message?: string };
    sendMessage(message: WebSyncMessage): Promise<WebSyncReply | undefined>;
    sendMessage(message: WebSyncMessage, callback: (response: WebSyncReply) => void): void;
    onMessage: WebSyncEvent<[WebSyncMessage, unknown, (response: WebSyncReply) => void], boolean>;
  };
};

declare var browser: WebSyncApi & {
  runtime: WebSyncRuntime & {
    sendMessage(message: WebSyncMessage): Promise<WebSyncReply>;
    onMessage: WebSyncEvent<[WebSyncMessage], false | Promise<WebSyncReply>>;
  };
  permissions: {
    getAll(): Promise<{ data_collection?: string[] }>;
    onRemoved?: WebSyncEvent;
    onAdded?: WebSyncEvent;
  };
};

type WebSyncTrigger =
  | "refresh" | "startup" | "installed" | "periodic" | "native-retry" | "manual"
  | "tab-activated" | "tab-removed" | "window-removed" | "window-focus-changed"
  | "navigation" | "metadata" | "settings-changed" | "permission-changed";

type WebSyncSettings = StatusState & {
  port: string;
  token: string;
  clientId: string;
  webActivityPublished?: unknown;
};

type WebSyncStatusPatch = Partial<StatusState> & { webActivityPublished?: boolean };

// Firefox adds this group only after confirming optional technical consent.
interface WebSyncTechnical {
  browserClientId: string;
  browserKind: "chrome" | "edge" | "opera" | "vivaldi" | "brave" | "firefox" | "zen" | "floorp" | "iceweasel";
  extensionVersion: string;
}

interface WebSyncPage {
  url: string;
  title?: string;
  favIconUrl?: string;
}

type WebSyncPrepareFavicon = (
  tab: WebSyncTab | null,
  signal: AbortSignal,
  readCache?: (url: string, signal: AbortSignal) => Promise<Blob | undefined>,
) => Promise<(current: WebSyncTab) => string | undefined>;
declare const prepareFavicon: WebSyncPrepareFavicon;

interface WebSyncAdapter {
  api: WebSyncApi;
  toolbarHasFocus?(windowId: number): Promise<boolean>;
  prepare(tab: WebSyncTab | null, clientId: string, signal: AbortSignal): Promise<{
    technical: WebSyncTechnical | null;
    favicon(current: WebSyncTab): string | undefined;
  }>;
  listen(actions: {
    queueActiveTab(reason: WebSyncTrigger): void;
    sendActiveTab(reason: WebSyncTrigger): Promise<void>;
    confirmPage(key: string): boolean;
  }): void;
}
