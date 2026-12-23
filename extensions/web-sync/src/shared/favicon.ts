// Bound local source data before decoding. Only the smaller wire budget can leave the worker.
const ICON_INPUT_BYTES = 256 * 1024;
const PNG_PREFIX = "data:image/png;base64,";
const SVG_PREFIX = "data:image/svg+xml;base64,";

function embeddedIcon(raw: string, signal: AbortSignal) {
  if (raw.length > 4 * Math.ceil(ICON_INPUT_BYTES / 3) + 64) return;
  // Keep the existing small SVG format for Patina's desktop renderer. The
  // extension never loads the markup into a document or follows its references.
  if (raw.startsWith(SVG_PREFIX) && raw.length <= globalThis.PatinaStatus.FAVICON_URL_MAX_CODE_UNITS) {
    const bytes = atob(raw.slice(SVG_PREFIX.length));
    if (/<svg[\s>]/.test(bytes) && bytes.includes("</svg>")) {
      const data = SVG_PREFIX + btoa(bytes);
      if (data.length <= globalThis.PatinaStatus.FAVICON_URL_MAX_CODE_UNITS) return data;
    }
    return;
  }
  const match = /^data:(image\/(?:png|jpeg|webp|gif|bmp|x-icon|vnd\.microsoft\.icon));base64,/i.exec(raw);
  if (!match) return;
  const decoded = atob(raw.slice(match[0].length));
  if (decoded.length > ICON_INPUT_BYTES) return;
  const bytes = new Uint8Array(decoded.length);
  for (let i = 0; i < bytes.length; i++) bytes[i] = decoded.charCodeAt(i);
  return localPng(new Blob([bytes], { type: match[1] }), signal);
}

async function pngData(blob: Blob) {
  if (!blob.size || blob.type !== "image/png"
    || PNG_PREFIX.length + 4 * Math.ceil(blob.size / 3) > globalThis.PatinaStatus.FAVICON_URL_MAX_CODE_UNITS) return;
  const bytes = new Uint8Array(await blob.arrayBuffer());
  const binary = String.fromCharCode(...bytes);
  if (binary.startsWith("\x89PNG\r\n\x1a\n")) return PNG_PREFIX + btoa(binary);
}

async function localPng(blob: Blob | undefined, signal: AbortSignal) {
  if (!blob?.size || blob.size > ICON_INPUT_BYTES || signal.aborted) return;
  // A tiny compressed PNG can claim a very large pixel grid. Check IHDR before
  // decoding and request a bounded bitmap from the browser for every format.
  const header = new DataView(await blob.slice(0, 24).arrayBuffer());
  const png = header.byteLength === 24 && header.getUint32(0) === 0x89504e47 && header.getUint32(4) === 0x0d0a1a0a;
  const width = png ? header.getUint32(16) : 32;
  const height = png ? header.getUint32(20) : 32;
  const longest = Math.max(width, height);
  if (!width || !height || longest > 1024 || signal.aborted) return;
  const scale = Math.min(1, 32 / longest);
  const bitmap = await createImageBitmap(blob, {
    resizeWidth: Math.max(1, Math.round(width * scale)),
    resizeHeight: Math.max(1, Math.round(height * scale)),
    resizeQuality: "high",
  });
  if (signal.aborted) {
    bitmap.close();
    return;
  }
  const close = () => bitmap.close();
  signal.addEventListener("abort", close, { once: true });
  try {
    if (png && longest <= 32) {
      const direct = await pngData(blob);
      if (direct) return direct;
    }
    for (const size of [32, 16]) {
      if (signal.aborted) return;
      const scale = Math.min(1, size / Math.max(bitmap.width, bitmap.height));
      const width = Math.max(1, Math.round(bitmap.width * scale));
      const height = Math.max(1, Math.round(bitmap.height * scale));
      const canvas = new OffscreenCanvas(width, height);
      const context = canvas.getContext("2d");
      if (!context) return;
      context.drawImage(bitmap, 0, 0, width, height);
      const data = await pngData(await canvas.convertToBlob({ type: "image/png" }));
      if (data) return data;
    }
  } finally {
    signal.removeEventListener("abort", close);
    if (!signal.aborted) close();
  }
}

const prepareFavicon: WebSyncPrepareFavicon = async (tab, signal, readCache) => {
  const url = tab?.url;
  const source = tab?.favIconUrl;
  if (!url || !source || tab.incognito || !/^https?:\/\//i.test(url) || signal.aborted) return () => undefined;
  // Wait for the browser to report an icon before querying its local cache.
  // During navigation an empty hint can otherwise yield a generic placeholder.
  const resolve = async () => {
    if (/^data:/i.test(source)) return embeddedIcon(source, signal);
    if (readCache && /^https?:\/\//i.test(source) && new URL(source).hostname) {
      return localPng(await readCache(url, signal), signal);
    }
  };

  // Bitmap decoding and canvas encoding cannot be cancelled. Let the page proceed
  // at the worker's deadline, and dispose of any late bitmap in localPng.
  let cancel!: () => void;
  const aborted = new Promise<undefined>((done) => { cancel = () => done(undefined); });
  signal.addEventListener("abort", cancel, { once: true });
  try {
    const icon = await Promise.race([resolve().catch(() => undefined), aborted]);
    return (current) => !signal.aborted && current.favIconUrl === source ? icon : undefined;
  } finally {
    signal.removeEventListener("abort", cancel);
  }
};
