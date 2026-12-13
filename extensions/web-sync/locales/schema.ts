export const UI_MESSAGE_KEYS = [
  "options.headerDescription", "options.serviceTitle", "options.portLabel", "options.tokenLabel",
  "options.saveButton", "options.pairingHelp", "options.reload", "options.manualSync",
  "options.syncContentTitle", "options.syncContentText",
  "options.unsaved", "options.saved", "options.unpaired", "options.conflict",
  "error.invalidPort", "error.saveFailed", "error.loadFailed", "error.languageFailed",
  "options.languageMenuLabel", "options.showToken", "options.hideToken", "popup.currentPageLabel",
  "popup.loading", "popup.loadingTitle", "popup.noActivePage", "popup.httpOnly", "popup.settings",
  "popup.completeSetup", "popup.syncCurrentPage", "popup.privateBadge", "popup.privateHelp",
  "status.disabled", "status.disconnected", "status.connected", "status.connecting",
  "status.synced", "status.foregroundMismatch",
  "status.needsConfig", "status.configured", "status.private", "status.saving", "status.error",
  "error.invalidToken", "error.missingToken", "error.webRecordingDisabled", "error.httpError",
  "error.invalidResponse", "error.serviceRejected", "error.requestFailed", "error.unknownService",
  "error.payloadTooLarge",
] as const;

export const MANIFEST_MESSAGE_KEYS = ["extensionName", "extensionDescription", "storeShortDescription"] as const;
export type UiMessageKey = typeof UI_MESSAGE_KEYS[number];
export type ManifestMessageKey = typeof MANIFEST_MESSAGE_KEYS[number];
export type UiMessages = Record<UiMessageKey, string>;
export type ManifestMessages = Record<ManifestMessageKey, string>;
