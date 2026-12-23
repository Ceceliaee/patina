# Patina Web Sync Store Listing Source

This file is the single source for reusable Chrome Web Store, Firefox AMO, and Microsoft Edge Add-ons listing fields. Copy the text inside the plain-text blocks into store dashboards. Keep this file aligned with [privacy policy](PRIVACY.md), [reviewer guide](docs/reviewer-guide.md), the manifests, and the submitted packages. Version dates, hashes, submission identifiers, and review results belong in `docs/store-releases/<version>.md`.

Before submission, verify that the public links resolve and that each field matches the candidate package and the [selected images](store-assets/README.md). Follow the [release procedure](docs/release.md). See the [0.2.0](docs/store-releases/0.2.0.md) and [0.2.1](docs/store-releases/0.2.1.md) store records for historical evidence.

## Platform Copy Isolation

- A public store description must describe only the submitted build and must not name or compare another browser or extension store.
- Keep shared product facts platform-neutral. Put platform-specific permission behavior in the relevant store fields, privacy form, or reviewer-only note.
- Before pasting any public description, search it for `Chrome`, `Edge`, `Firefox`, `Safari`, and store names. A match is allowed only when it refers to the current target and the platform requires that name.

## Shared Product Facts

| Field | Value |
| --- | --- |
| Product name | Patina Web Sync |
| Single purpose | Automatically add the current non-private active website context to local Patina time records. |
| Desktop dependency | The free Patina Windows desktop app on the same computer. |
| Pairing | Save the local port and bearer token together. Clear either field and save to remove both. |
| Extension sync destinations | `http://127.0.0.1:<port>/web-activity` or `http://localhost:<port>/web-activity` only. |
| Supported pages | The active regular `http` or `https` tab in the focused window. |
| Private browsing | Private pages supply no page data. A fixed stop notification may end a previous regular page. |
| Languages | The extension UI and manifest include Simplified Chinese, English, Russian and Spanish. The reusable store descriptions below cover English and Simplified Chinese. |
| Accounts and payment | No account, paid feature, subscription, advertisement, analytics service, or cloud sync. |
| Category | Productivity |
| Mature content | No |
| Homepage | `https://github.com/Ceceliaee/patina/blob/main/extensions/web-sync/README.md` |
| Support | `https://github.com/Ceceliaee/patina/issues` |
| Privacy policy | `https://github.com/Ceceliaee/patina/blob/main/extensions/web-sync/PRIVACY.md` |

## English (`en-US`)

### Name

```text
Patina Web Sync
```

### Short Description / Summary

```text
Automatically sync the active non-private website to local Patina for time tracking.
```

Character count: 84, including spaces and punctuation. This is the same English message shipped in the manifests.

### Detailed Description

```text
Patina Web Sync adds the website you are using to your time records in the free Patina Windows desktop app. It runs on the same computer and requires no account.

Enable Web Sync in Patina, copy the local port and token into the extension settings and select Save. Until you save, the previous connection settings remain in effect. To disconnect, clear either field and save.

The extension automatically checks the active regular HTTP or HTTPS tab in the focused browser window on startup, when the tab, page, window focus or saved connection changes, and during periodic refreshes. To sync manually, open the extension popup on a regular webpage and select “Sync current page”. “Synced” means Patina reported a change to your records. “Connected” means Patina received the page without reporting a change. Open the extension settings to check a connection error.

Each page report includes the complete URL (path, query and fragment), page title and website icon information when available, and an incognito=false marker. A URL query may contain search terms or other information you entered. Patina can include the full URL in local exports for named records. Anonymous records retain time without page details. Depending on data permissions, reports may include a generated browser client identifier, browser kind and extension version.

The extension sends sync reports only to Patina on your computer at 127.0.0.1 or localhost. The token authenticates those requests. The extension never visits websites to retrieve icons.

The extension skips private and browser-internal pages. When you leave a regular page, the extension may send a stop notification with a fixed about:blank value and no page details. The desktop app checks the source, so timing may take a short while to stop.

Patina Web Sync does not read page body or DOM content, form values, passwords, cookies, screenshots, clipboard contents, download history or the browser history database. Choose Simplified Chinese, English, Russian or Spanish in the extension settings.
```

### Search Terms

```text
Patina, time tracking, local first, website activity
```

## Simplified Chinese (`zh-CN`)

### 名称

```text
Patina Web Sync
```

### 短描述 / 摘要

```text
自动将当前非私密活动网站同步到本机 Patina，用于补全时间记录。
```

字符数：34（包含空格和标点）。这是 manifests 中随包提供的简体中文等价消息。

### 详细描述

```text
Patina Web Sync 会将你正在使用的网站补充到 Patina 的时间记录中。扩展需要同一台电脑上的免费 Patina Windows 桌面应用，无需账号。

在 Patina 中开启网页同步，把本机端口和 Token 填入扩展设置页，选择「保存」。保存前，原设置继续生效。如需断开连接，清空任一项后保存。

扩展会在启动、切换标签页或窗口、网页变化、配对变更和定时刷新时，自动检查聚焦窗口里的普通 HTTP 或 HTTPS 活动标签页。如需手动同步，在普通网页打开扩展弹窗，选择「同步当前页」。「已同步」表示 Patina 报告记录有变化。「已连接」表示 Patina 收到网页信息，未报告记录变化。连接出错时，可在扩展设置页查看原因。

普通网页同步时，扩展发送完整 URL（含路径、查询参数和片段）、可用的页面标题和网站图标信息，以及 incognito=false 标记。查询参数可能包含搜索词或你输入的其他信息。Patina 的本机数据导出可以包含具名记录的完整 URL。匿名记录保留时长，不保留网页身份。根据数据权限，扩展还可能发送生成的浏览器客户端标识、浏览器类型和扩展版本。

扩展只向本机 127.0.0.1 或 localhost 上的 Patina 发送同步报告。Token 只用于这些请求的身份验证。扩展本身不会访问网站取图。

扩展会跳过私密页面和浏览器内部页面。离开普通网页时，扩展可能发送使用固定值 about:blank 的停止通知，不包含页面信息。桌面端需要核对来源，计时可能稍后才结束。

Patina Web Sync 不会读取页面正文或 DOM 内容、表单值、密码、Cookie、截图、剪贴板内容、下载历史或浏览器历史数据库。扩展设置页可选择简体中文、英语、俄语或西班牙语。
```

### 搜索词

```text
Patina, 时间记录, 本地优先, 网页活动
```

## Data Processing Matrix

| Data | Source | Purpose | Destination and retention | Store classification |
| --- | --- | --- | --- | --- |
| Local port | User input | Construct the local Patina endpoint | Kept in extension local storage; not a payload field | Local configuration / technical data |
| Bearer token | User input | Authenticate the local request | Kept in extension local storage and sent only in the `Authorization` header to local Patina | Authentication information |
| Complete page URL | Focused active tab | Identify the active page and support the local `url` export field | Sent to local Patina. Named records keep the full URL. Anonymous records omit it. | Browsing activity / web history. Search terms may appear in queries. |
| Page title | Active-tab metadata | Give the local time record useful website context | Sent to and retained by local Patina according to user controls | Website content |
| Website icon image | Active tab image or Chromium local favicon cache | Display the website icon in Patina | Sent to local Patina as a small image when available. Anonymous records omit it. | Website content |
| Firefox icon address | Active tab with only an HTTP or HTTPS icon address on a standard HTTPS page | Suggest a same-origin image path without query or fragment, or `/favicon.ico` on the same host | Sent only to local Patina. The [AMO disclosure](#firefox-amo-fields) explains the separate desktop request and what DNS servers, a proxy and the original site may see. | Website content |
| `incognito: false` | Fixed protocol field | Preserve compatibility for regular pages and stop notifications | Sent to local Patina. Private pages contribute no data. | Browsing activity safeguard |
| Pending stop flag | A regular page may have been sent | Retry a stop after a background restart | Only the boolean is stored locally. The stop sends the fixed URL `about:blank` to Patina without any actual page data. | Local interaction state |
| Browser client identifier | Extension-generated UUID | Distinguish local browser clients | Chromium: sent to local Patina. Firefox: sent only after optional consent | Technical and interaction data |
| Browser kind and extension version | User agent and manifest | Local compatibility and diagnostics | Chromium: sent to local Patina. Firefox: sent only after optional consent | Technical and interaction data |
| Language preference | User selection | Localize extension UI | Kept only in extension local storage | Local setting; not transmitted |
| Recent sync status | Local bridge result | Show connection state | Kept only in extension local storage | Local interaction state; not analytics |

The extension never sends tab ID, window ID, capture timestamp, or event reason. It preserves the complete URL, so a query string can include search terms; this is disclosed even though the extension does not separately inspect or classify the query.

## Permission Justifications

### Chromium and Microsoft Edge

- `tabs`: identify the active regular tab, obtain its complete URL, title, icon reference, and private-browsing state, and react when the active tab changes. The extension does not read page body content.
- `favicon`: read the browser's local favicon cache so local Patina can display the website icon without fetching it from a remote server.
- `storage` keeps the local port, token, generated client identifier, language preference, recent connection status and pending stop flag on the user's computer.
- `alarms`: perform a lightweight 30-second refresh so Patina does not retain stale active-site context when browser events are missed.
- `http://127.0.0.1/*` and `http://localhost/*`: send authenticated Web Sync requests only to Patina running on the same computer.

### Firefox

- `tabs`, `storage`, `alarms`, and the two local host permissions have the same purposes as above.
- Firefox uses icon metadata already available for the active tab. No additional permission or website access is needed in the extension.
- Required built-in data permissions: `authenticationInfo`, `browsingActivity`, `searchTerms`, and `websiteContent`.
- Declining optional `technicalAndInteraction` keeps core website sync available. Both regular reports and stop notifications omit the client identifier, browser kind and extension version. If Patina cannot match a stop to its source, the last page observation may remain valid until the next eligible page or foreground session end, up to 45 seconds from receipt.
- Minimum Firefox version: 142.0. Firefox Desktop supports built-in consent from 140, but the conservative 142 floor also satisfies AMO's Android compatibility validation without declaring an Android target.

## Privacy Form Answers

- Single purpose: automatically add the current non-private active website context to local Patina time records.
- Remote code: No. The packages contain only local extension files and do not execute remotely hosted code.
- Data access or transmission: Yes. The extension transmits the fields in the matrix only to the user's Patina app on the same computer.
- Disclose: authentication information, browsing activity / web history, search terms, website content, and technical and interaction data where the platform exposes that category.
- Search terms: Yes. The extension preserves complete URL queries for local export, and those queries may contain search terms.
- The extension does not sell data, use it for advertising, analytics or profiling, or share sync reports with third parties. For Firefox, disclose the desktop icon request separately as described below.
- Privacy policy URL: `https://github.com/Ceceliaee/patina/blob/main/extensions/web-sync/PRIVACY.md`

## Chrome Web Store Fields

- Item ID: `gimdckblhckibmeklhemgccabmbnoemd`.
- Package: `dist/extensions/chromium/patina-chromium-extension-vX.Y.Z.zip`
- Localized listings: English and Simplified Chinese, backed by `_locales/en` and `_locales/zh_CN` in the package.
- Category: `工作流程与规划` (`Workflow & Planning`), the closest current Chrome Web Store category for local time tracking and productivity workflows.
- Store icon: `store-assets/chrome-web-store/extension-icon-128.png`
- Upload screenshot: `store-assets/chrome-web-store/screenshots/01-options-ready-en-US-1280x800.png`
- Small promotional tile: `store-assets/chrome-web-store/small-promo-tile.png`
- Marquee image and video: omit for the first submission unless the dashboard makes one mandatory.
- Use the privacy answers above. Confirm pricing, distribution, certifications and publication settings against the existing item before submission.
- Link the [reviewer instructions](docs/reviewer-guide.md) for local Patina setup and the example page.

## Firefox AMO Fields

Append the following text to the corresponding detailed description for this package only. Include the same disclosure in the reviewer note. The desktop app identifies the foreground browser from its executable, so declining optional technical data does not disable this behavior.

**English**

```text
The extension prefers an embedded icon. If a regular HTTPS page provides only an icon address, it can suggest an icon on the same site. After accepting a live, named record, a compatible Patina desktop app may fetch a missing icon from that public host over HTTPS. The request includes no cookies, referrer or Patina token and follows no redirects. Private browsing, anonymous tracking, imports and viewing records never trigger this request.

Patina can use a supported Windows or environment proxy. It connects directly only when it can confirm that neither is configured. If the proxy fails, excludes the site or has unclear or unsupported settings, Patina skips the download. Local icons still work. Patina cannot detect a proxy configured only in the browser or control how a proxy routes traffic.

Even with a proxy, Patina uses system DNS to verify that the site’s addresses are public. DNS servers may see the domain, a proxy may see the destination IP and domain, and the original site may see the connection’s exit IP and icon path.
```

**简体中文**

```text
扩展优先使用内嵌图片。普通 HTTPS 网页只提供图标地址时，扩展可向本机 Patina 提供同一网站的图标地址。支持此功能的桌面端接受实时具名记录后，可能通过 HTTPS 向原网站的公网主机补取本机缺少的图标。请求不带 Cookie、来源页信息或 Patina Token，也不跟随重定向。私密浏览、匿名统计、导入和查看记录均不会触发取图。

Patina 可以使用 Windows 或环境变量中配置的受支持代理。只有确认两处均未配置代理时才会直连。代理失败、网站列在代理例外中、代理设置不明确或不受支持时，Patina 会跳过下载，保留本地图标。桌面端无法识别仅在浏览器内设置的代理，也无法控制代理内部如何转发流量。

即使使用代理，桌面端也会通过系统 DNS 查询域名并确认返回的地址均为公网地址。DNS 服务器可能看到域名，代理可能看到目标 IP 和域名，原网站可能看到出口 IP 和图标路径。
```

- Distribution: `On this site` (listed add-on).
- Package: `dist/extensions/firefox/patina-firefox-extension-vX.Y.Z.zip`; `manifest.json` is at the zip root.
- Stable Gecko ID: `web-sync@patina.local`
- Minimum Firefox version: 142.0
- Category: select `Productivity` when AMO offers it; otherwise use the closest available option and record the actual choice in the version evidence.
- License: MIT
- Experimental: No
- Requires payment, a non-free service, or additional hardware: No. Patina is free software and is the declared desktop dependency.
- Icon: `store-assets/firefox-amo/icon-64.png` (with `store-assets/firefox-amo/icon-32.png` available if requested).
- Upload screenshot: `store-assets/firefox-amo/screenshots/01-options-ready-en-US-1280x800.png`
- Provide the [standalone source archive and build instructions](docs/release.md#复建-firefox-审核包) for the submitted version. Extract it into an empty directory. The build strips TypeScript annotations and generates the UI and locale files. Use Node.js 24.24.0 and pnpm 12.30.1 in the directory containing `package.json`, `pnpm-lock.yaml`, `pnpm-workspace.yaml`, `tsconfig.json` and `src/tsconfig.json`. No desktop checkout or private credentials are needed.
- Run `pnpm install --frozen-lockfile`, `pnpm run check:types`, `pnpm run i18n:generate`, `pnpm run check:i18n`, `pnpm run check:parity`, then `pnpm run extension:firefox:package`. Compare the unsigned ZIP under `dist/extensions/firefox/` with the submitted ZIP.
- Do not use the repository's unlisted signing helper for the listed submission.

## Microsoft Edge Add-ons Fields

- Product ID: `1c97f45f-593b-4d9b-a75e-67e8d46e1e25`.
- Package: use the validated Chromium package unless Edge validation requires a documented target-specific variant.
- Localized listings: English and Simplified Chinese, backed by the Chromium `_locales` directories.
- Category: Productivity
- Pricing: Free
- Availability: choose the intended public markets at submission time; do not infer distribution from account country.
- Extension logo: `store-assets/edge-add-ons/extension-logo-300.png`
- Use `store-assets/edge-add-ons/small-promo-tile.png` for both English and Simplified Chinese listings.
- Screenshots: omit for the first submission while they remain optional. If later supplied, capture them in Edge rather than reusing Chrome browser chrome.
- Description length: both copy-ready detailed descriptions above exceed 250 characters and remain below 10,000 characters.

## Reviewer Note

```text
Install the free Patina Windows app on the same computer. No account is required. Enable Web Sync in Patina Settings, copy the port and token into the extension options and save. Focus https://example.com/?review=test#full-url in a normal window. The extension automatically sends the full URL and available title and icon information to local Patina. To sync manually, select “Sync current page” from the popup. Leaving a regular page may send a fixed about:blank stop without private or internal page details. Technical fields follow the build's data permissions. Clear the port or token and save to disconnect. See https://github.com/Ceceliaee/patina/blob/main/extensions/web-sync/docs/reviewer-guide.md for full steps.
```
