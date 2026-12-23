<div align="center">

# Patina Web Sync

Automatically sync the current page with Patina on your computer to track time spent on each website

English · [简体中文](README.zh-CN.md) · [Back to Patina](../../README.md)

![Browsers](https://img.shields.io/badge/browsers-Chromium%20%7C%20Firefox-4f6f8f)
![Manifest](https://img.shields.io/badge/manifest-v3-4f7f8f)
![Local first](https://img.shields.io/badge/data-local--first-5f7f68)
[![License](https://img.shields.io/badge/license-MIT-6f647a)](LICENSE)

</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme/hero-dark.png">
    <source media="(prefers-color-scheme: light)" srcset=".github/assets/readme/hero-light.png">
    <img src=".github/assets/readme/hero-light.png" alt="Patina Web Sync options page">
  </picture>
</p>

## Installation

Install and run the [Patina desktop app](../../README.md), then select your browser to install the extension.

<p align="center">
  <a href="https://chromewebstore.google.com/detail/patina-web-sync/gimdckblhckibmeklhemgccabmbnoemd"><img src=".github/assets/store-badges/chrome-web-store.png" alt="Available in the Chrome Web Store" height="36"></a>&emsp;<a href="https://addons.mozilla.org/firefox/addon/patina-web-sync/"><img src=".github/assets/store-badges/firefox-add-ons.svg" alt="Get the add-on for Firefox" height="36"></a>&emsp;<a href="https://microsoftedge.microsoft.com/addons/detail/gogmlpjhbfjghilmpcciedplifdiibai"><img src=".github/assets/store-badges/edge-add-ons.png" alt="Get it from Microsoft Edge Add-ons" height="36"></a>
</p>

### Manual installation

Before installing, you can verify the downloaded Chromium ZIP or Firefox XPI against [SHA256SUMS](https://github.com/Ceceliaee/patina/releases/download/web-sync-v0.2.2/SHA256SUMS).

**Chromium-based browsers**

1. Download and extract the [Chromium ZIP](https://github.com/Ceceliaee/patina/releases/download/web-sync-v0.2.2/patina-chromium-extension-v0.2.2.zip). Locate the folder containing `manifest.json`.
2. Open the extensions page (`chrome://extensions` in Chrome or `edge://extensions` in Edge). Turn on “Developer mode”, select “Load unpacked” and choose that folder.
3. Keep the extracted folder in place after installation.

**Firefox-based browsers**

1. Download the [signed Firefox XPI](https://github.com/Ceceliaee/patina/releases/download/web-sync-v0.2.2/patina-firefox-extension-v0.2.2.xpi) for Firefox 142 or later.
2. Open `about:addons`, click the gear icon and choose “Install Add-on From File”. Select the downloaded XPI file, review the permissions and confirm installation.

## Connect to Patina

1. In the Patina desktop app, open “Settings → Services”, turn on “Web sync” and select “Save”.
2. Open the extension settings, enter the port and Token shown in the desktop app and select “Save”.
3. Open a regular webpage to sync it automatically. You can also select “Sync current page” in the extension popup.

### Stop syncing

- **Disconnect the extension.** Clear either the port or the Token in the extension settings, select “Save” and check for “Disconnected”. The extension then stops sending new requests. If saving fails, the previous pairing stays active.
- **Disable or uninstall the extension** in your browser if saving fails, the confirmation is missing or your version cannot clear a saved pairing. Version 0.2.1 can keep the old pairing even after you clear the fields.
- **Stop the desktop app from accepting new records.** In Patina, open “Settings → Services”, turn off “Web sync” and select “Save”. A paired extension may still try to connect to the local port.

Requests already sent may still reach your computer. All of these actions leave existing desktop records intact. See [User Controls](PRIVACY.md#user-controls).

### Troubleshooting

| Message | What to do |
|---|---|
| Pending | Open a regular webpage and wait for automatic sync or select “Sync current page”. |
| Could not reach local Patina | Make sure the desktop app is running, web sync is on, and the port numbers match in the desktop app and the extension. |
| Patina Web Sync is off | Open “Settings → Services” in the desktop app, turn on “Web sync” and select “Save”. |
| The Token is invalid | Copy the Token from the desktop app again, paste it into the extension settings and select “Save”. |
| No matching foreground browser | Keep the browser in the foreground, wait a moment, then select “Sync current page”. If the message persists, check whether the desktop app supports your browser. |

“Connected” means the desktop app received the webpage information. “Synced” means it updated the activity record.

## Privacy

- **Local sync.** The extension sends webpage data only to Patina on your computer. It never uploads it to the cloud or third-party servers.
- **Synced data.** The extension syncs the active page’s full URL and, when available, its title and site icon information. The URL may contain search terms.
- **Site icons.** The extension sends a small image when available. Chrome and Edge can also use their local icon cache. The extension never contacts a website to get its icon.
- **Firefox-based browsers.** If an HTTPS page supplies only an icon address, the extension can suggest an icon on the same site. After accepting a live, named record, a compatible desktop app may request a missing icon from that host over HTTPS. It sends no cookies or referrer. Anonymous tracking and viewing past records never trigger this request.
- **Proxy settings.** Patina can use a supported proxy set in Windows or the environment. It connects directly only when these settings show no proxy. If the site is excluded, the settings are unclear or the proxy fails, Patina skips the download and keeps local icons. Patina cannot detect a proxy set only in the browser.
- **Network visibility.** Even with a proxy, Patina uses system DNS to check the site’s public IP addresses. DNS servers may see the domain, the proxy may see the destination IP and domain, and the site may see the connection’s exit IP and icon path.
- **Private browsing.** The extension skips incognito, private and InPrivate windows, as well as internal browser pages.
- **Data access.** The extension does not read page contents, form entries, passwords, cookies or browsing history.
- **Anonymous tracking.** The desktop app records when the activity occurred and marks it as web activity. It does not retain the page URL, title or icon.

For details, see the [privacy policy](PRIVACY.md).

## Run from Source

Development requires [Node.js](https://nodejs.org/) 24.24.0 and pnpm 12.30.1. See the [toolchain setup guide](docs/development.md#准备工具链).

```bash
git clone https://github.com/Ceceliaee/patina.git
cd patina/extensions/web-sync
pnpm install --frozen-lockfile
pnpm run extension:chromium:build
pnpm run extension:firefox:build
```

- **Chromium-based browsers.** Enable “Developer mode” and load `dist/extensions/chromium/unpacked/`.
- **Firefox-based browsers.** Open `about:debugging`, select “This Firefox → Load Temporary Add-on” and load `dist/extensions/firefox/unpacked/manifest.json`.

After editing the source, rebuild and reload the extension.

For details, see [Development and validation](docs/development.md).

## Feedback

Report problems or suggest improvements through [GitHub Issues](https://github.com/Ceceliaee/patina/issues/new/choose) or the [Patina QQ channel](../../README.md#feedback).
