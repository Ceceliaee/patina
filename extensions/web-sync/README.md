<div align="center">

# Patina Web Sync

Local webpage activity sync extension for Patina.

English · [简体中文](README.zh-CN.md)

![Targets](https://img.shields.io/badge/targets-Chromium%20%7C%20Firefox-4f6f8f)
![Manifest](https://img.shields.io/badge/manifest-v3-4f7f8f)
![Local first](https://img.shields.io/badge/data-local--first-5f7f68)
[![License](https://img.shields.io/badge/license-MIT-6f647a)](LICENSE)

</div>

<p align="center">
Send the current non-private website to local Patina to complete desktop time records.
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme/hero-dark.png">
    <source media="(prefers-color-scheme: light)" srcset=".github/assets/readme/hero-light.png">
    <img src=".github/assets/readme/hero-light.png" alt="Patina Web Sync options page">
  </picture>
</p>

## Installation

Install and open [Patina for Windows](../../README.md), then select your browser's store.

<p align="center">
  <a href="https://chromewebstore.google.com/detail/patina-web-sync/gimdckblhckibmeklhemgccabmbnoemd"><img src=".github/assets/store-badges/chrome-web-store.png" alt="Available in the Chrome Web Store" height="36"></a>
  <a href="https://addons.mozilla.org/firefox/addon/patina-web-sync/"><img src=".github/assets/store-badges/firefox-add-ons.svg" alt="Get the add-on for Firefox" height="36"></a>
  <a href="https://microsoftedge.microsoft.com/addons/detail/gogmlpjhbfjghilmpcciedplifdiibai"><img src=".github/assets/store-badges/edge-add-ons.png" alt="Get it from Microsoft Edge Add-ons" height="36"></a>
</p>

### Manual installation

Download [Patina Web Sync 0.2.2](https://github.com/Ceceliaee/patina/releases/tag/web-sync-v0.2.2) for your browser and verify the file against [SHA256SUMS](https://github.com/Ceceliaee/patina/releases/download/web-sync-v0.2.2/SHA256SUMS). The [original repository](https://github.com/Ceceliaee/patina-web-sync/releases) retains earlier versions.

- **Chrome** — Extract the [Chromium zip](https://github.com/Ceceliaee/patina/releases/download/web-sync-v0.2.2/patina-chromium-extension-v0.2.2.zip). The zip root contains `manifest.json`. Open `chrome://extensions`, enable **Developer mode** and choose **Load unpacked**. Select the directory containing `manifest.json` and keep it in place.
- **Edge** — Extract the same [Chromium zip](https://github.com/Ceceliaee/patina/releases/download/web-sync-v0.2.2/patina-chromium-extension-v0.2.2.zip). Open `edge://extensions`, enable **Developer mode**, choose **Load unpacked** and select the folder containing `manifest.json`. Keep the folder in place.
- **Firefox 142+** — Download the [signed Firefox XPI](https://github.com/Ceceliaee/patina/releases/download/web-sync-v0.2.2/patina-firefox-extension-v0.2.2.xpi). Open `about:addons`, select the gear menu, choose **Install Add-on From File** and open the XPI. Review the data permissions. The release mirrors the same-version public listed AMO `.xpi`. The formal GitHub Release XPI is not signed locally.

## Connect To Patina

**If you installed 0.2.1**, enable Web Sync in Patina Settings and enter the local port and token in extension options. To stop requests, disable or uninstall the extension. Clearing the fields in that version can leave the old pairing active.

If you declined optional technical data in Firefox, switching back to an open page from another browser can send an update before Patina detects the foreground window. Version 0.2.1 waits for another page event or periodic update, so it can miss a short visit. Keep Firefox in front, wait a moment, then open the popup and select **Sync current page**. Timing starts when Patina receives a matching update. It cannot recover the earlier time.

**For version 0.2.2**, follow these steps.

1. Enable Web Sync in Patina Settings. Copy the port and token to extension options. Keep the token private.
2. Select **Save** or press Enter. **Settings saved** confirms local storage. Your previous settings remain active until saving succeeds.
3. Focus a regular `http` or `https` page. Sync runs automatically. To send the page manually, choose **Sync current page** in the popup.
4. To stop new requests, clear either field, save and check for **Disconnected**. Previously sent requests may still arrive. Turning off Web Sync in Patina stops it from accepting new records.

### Troubleshooting

- **Connected** means Patina received the page without reporting a change. **Synced** means it reported a change. If you see **No matching foreground browser**, keep the browser in front and try again.
- If a connection fails, check that Patina is open and Web Sync is on. Compare the saved port with Patina Settings. For a token error, copy the current token again, save and return to a regular page. The last unresolved error stays in options.
- The extension offers Simplified Chinese, English, Russian and Spanish. Changing the language saves that preference immediately and keeps connection edits separate. Browser extension descriptions follow the browser language.

## Privacy

- Patina Web Sync sends the focused window's regular active page to local Patina only (`127.0.0.1` or `localhost`). The full URL can include search terms and appear in named record exports. Anonymous records omit page details. Tab/window id, timestamps, and event reason stay out of the payload.
- The report includes the available title and site icon information. Chrome and Edge use the local favicon cache. Firefox uses tab metadata. Firefox sends the browser client identifier, browser kind and extension version only with optional technical-data consent. Chromium includes these fields by default.
- The extension skips private, InPrivate and internal pages. When leaving a regular page, it may send a fixed `about:blank` stop with no actual page details. If Patina cannot verify the source, for example when Firefox omits the identifier, the prior page can count until the next eligible observation, the foreground session ends or [45 seconds after the last observation](../../docs/web-sync-protocol.md#活动资格与有效截止), whichever comes first.

See the [privacy policy](PRIVACY.md) for data handling, local storage and controls.

## Run From Source

Use [Node.js](https://nodejs.org/) 24.23.0 and pnpm 12.15.0 for extension work. Check both versions with `node --version` and `pnpm --version`. If needed, follow the [PowerShell setup](docs/development.md#准备工具链) to select pnpm for this terminal only. Install dependencies inside the extension directory using its lockfile.

```bash
git clone https://github.com/Ceceliaee/patina.git
cd patina/extensions/web-sync
pnpm install --frozen-lockfile
pnpm run check
pnpm run extension:chromium:build
pnpm run extension:firefox:build
```

The browser scripts are written in TypeScript. `pnpm run check` includes strict type checking. Each build generates the JavaScript that the browser runs. Rebuild after editing the source, then reload the extension.

For Chrome or Edge, load `dist/extensions/chromium/unpacked/` as above. For Firefox, open `about:debugging`, select **This Firefox** → **Load Temporary Add-on** and choose `dist/extensions/firefox/unpacked/manifest.json`. Restarting Firefox removes a temporary installation. The unsigned development zip is for testing only.

See [development and validation](docs/development.md) for build paths, Firefox permissions and checks, or [packaging and releases](docs/release.md) for distribution.

## Feedback

Report the browser and extension version in [Patina Issues](https://github.com/Ceceliaee/patina/issues). Remove tokens and private URLs from examples and screenshots.

## License

[MIT](LICENSE)
