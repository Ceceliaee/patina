# Patina Web Sync Privacy Policy

Updated December 12, 2026

English is the primary policy text. The Simplified Chinese section below is an equivalent convenience translation.

## English

This text describes the source build with explicit pairing. For version 0.2.1, see [User Controls](#user-controls) before disconnecting.

### Purpose and Local-Only Boundary

Patina Web Sync is a browser extension companion for the free Patina Windows desktop app. Its single purpose is to add the current non-private active website context to local Patina time records.

Patina Web Sync does not provide an account, cloud sync, advertising, analytics, or a remote collection service. Its sync requests are limited by the extension manifest to Patina on the same computer at `127.0.0.1` or `localhost`.

### Data Processed

For a regular active `http` or `https` tab, the extension may process:

- The complete page URL, such as `https://example.com/search?q=keyword#result`, including its path, query string, and URL fragment. Query strings may contain search terms or other information entered into a website.
- The page title.
- Website icon information. Chromium-family builds may read the browser's local favicon cache; Firefox uses icon metadata exposed for the active tab.
- An `incognito: false` marker for protocol compatibility.
- A generated browser client identifier, browser kind, and extension version. Chromium-family builds send these local technical fields to Patina. Firefox sends them only if the user grants the optional `technicalAndInteraction` data permission.

The extension does not transmit tab ID, window ID, capture timestamp, or sync event reason.

The extension also handles local configuration and state:

- Patina local port.
- Patina bearer token.
- Generated browser client identifier.
- Language preference.
- Recent connection and sync status.
- A boolean indicating that a prior observation may still need to be stopped after the background worker restarts.

### Automatic and Manual Triggers

After pairing, the extension checks the active tab in the focused browser window when the browser or extension starts, a tab, page or window changes, the saved connection changes, or a periodic refresh runs. The refresh is scheduled every 30 seconds. If Patina reports no change, the extension may check the current page again once after one second. You can also choose **Sync current page** from the extension popup on a regular webpage.

Every trigger follows the same destination and private-browsing checks. Automatic synchronization does not expand the data fields described in this policy.

### Local Authentication and Transfer

Enter the port and bearer token from Patina Settings and choose **Save**. The extension stores them together in local extension storage. Until a save succeeds, the last saved settings remain in effect. Language changes take effect immediately and leave the connection unchanged. The port selects the local Patina endpoint. The extension sends the token only in the `Authorization` header of requests to local Patina.

The extension transfers JSON to the desktop app on the same computer at `http://127.0.0.1:<port>/web-activity`. Its permissions also allow the equivalent `localhost` address. The developer, cloud services, and third-party servers do not receive the synced webpage data.

### Storage and Retention

The source build keeps a single temporary digest in background memory to check whether **Synced** applies to the current page. It uses the window and tab identifiers, the URL and the time of the last response. This digest stays inside the extension and disappears when the background process restarts. The extension no longer keeps a separate list of page URLs for icon lookup.

The extension stores the port, token, generated client identifier, language preference, recent sync status and pending stop flag in browser extension local storage. Disconnecting removes the saved pair and resets its status and pending stop flag. The client identifier and language preference remain until you clear extension storage or uninstall the extension.

The desktop app applies your local recording rules after it receives the page data. For named records, Patina stores the full URL for the optional `url` export field and derives the domain for classification and statistics. Title retention depends on your settings. When anonymous tracking applies, Patina records time without retaining the page URL, title, icon or browser client identifier in the anonymous record. You control retention, editing, deletion, backup and restore in Patina. Uninstalling the extension leaves existing desktop records in place.

### Private Browsing and Unsupported Pages

Incognito, private, and InPrivate tabs are detected and skipped before website icon resolution or payload construction. Their complete URL, title, icon, and sync payload are not sent to Patina. Browser internal pages, extension pages, and other non-`http`/`https` pages are also skipped.

If an earlier regular page may still be counted, losing focus, closing the last eligible tab or moving to an unsupported or private page can trigger a stop notification with `url: "about:blank"` and `incognito: false`. It contains no actual page URL, title, icon or stop reason. The same consent rules apply to technical fields. A local flag allows a later retry if delivery fails, including after a background restart. It contains no browsing history and clears when Patina acknowledges the notification or you change or remove the saved pair.

Patina checks the source before ending a record. For example, Firefox can omit the browser client identifier. If Patina cannot match the source, the earlier page may still count until the next eligible page, the end of the foreground session or expiry of the last observation. The [local protocol](../../docs/web-sync-protocol.md#无页面信息的停止通知) limits each observation to 45 seconds from receipt.

Patina retains receiver-side private-payload rejection as a compatibility safeguard for older or abnormal local clients. It is not a substitute for the extension's pre-send filtering.

### Data the Extension Does Not Read

Patina Web Sync does not read or collect page body or DOM content, form values, passwords, cookies, screenshots, clipboard contents, download history, or the browser history database.

### Browser Differences and Firefox Consent

Chromium-family builds request the `favicon` permission to read the browser's local favicon cache. Firefox does not request that Chromium-only permission.

Firefox 142 or later uses Firefox's built-in data consent declaration. `authenticationInfo`, `browsingActivity`, `searchTerms`, and `websiteContent` are required for the local sync and full-URL export purpose. `searchTerms` is declared because a complete URL query may contain a search term. `technicalAndInteraction` is optional. If the user declines or removes that optional permission, Firefox continues the core sync without the browser client identifier, browser kind, or extension version.

### Sharing, Sale, and Secondary Use

Patina Web Sync does not sell user data. It does not use synced webpage data for advertising, analytics, profiling, credit decisions, or cross-site tracking. It does not share synced webpage data with the developer or third parties.

### User Controls

To stop new requests, clear either the port or the token in the extension options, choose **Save**, then check for **Disconnected**. A request already sent may still reach Patina. If saving fails or your build lacks this confirmation, disable or uninstall the extension. In version 0.2.1, clearing the fields can leave the old connection active.

Turning off Web Sync in Patina stops the desktop app from accepting new records. A configured extension may still try to connect to the local port.

### Changes and Contact

This policy may be updated when the extension changes its data handling. The updated policy and source will be published in this repository.

For privacy questions or support, use [Patina Issues](https://github.com/Ceceliaee/patina/issues). Omit tokens, private URLs and personal records.

## 简体中文

本文说明带有显式保存功能的源码版本。使用 0.2.1 时，请先查看[用户控制](#用户控制)中的断开方法。

### 用途与本机边界

Patina Web Sync 是免费 Patina Windows 桌面应用的浏览器伴生扩展。它的单一用途是把当前非私密活动网站的上下文补充到 Patina 本机时间记录中。

Patina Web Sync 不提供账号、云同步、广告、分析或远程采集服务。扩展 manifest 把同步请求限制在同一台电脑上的 `127.0.0.1` 或 `localhost` Patina。

### 处理的数据

对于当前普通 `http` 或 `https` 活动标签页，扩展可能处理：

- 完整页面 URL，例如 `https://example.com/search?q=keyword#result`，包括路径、查询字符串和 URL 片段。查询字符串可能包含搜索词或用户输入网站的其他信息。
- 页面标题。
- 网站图标信息。Chromium 系版本可能读取浏览器本地 favicon 缓存；Firefox 使用活动标签页提供的图标元数据。
- 用于协议兼容的 `incognito: false` 标记。
- 扩展生成的浏览器客户端标识、浏览器类型和扩展版本。Chromium 系版本会把这些本机技术字段发给 Patina；Firefox 只有在用户允许可选的 `technicalAndInteraction` 数据权限后才发送。

扩展不会发送标签页 ID、窗口 ID、采集时间或同步事件原因。

扩展还会处理以下本机配置和状态：Patina 本机端口、Patina bearer Token、扩展生成的浏览器客户端标识、语言偏好、最近连接和同步状态，以及表示旧观察可能仍需停止的布尔值。

### 自动与手动触发

配对后，浏览器或扩展启动、标签页或窗口切换、网页变化、保存的配对发生变化时，扩展会检查当前聚焦窗口中的活动标签页。定时刷新间隔为 30 秒。若 Patina 返回记录未变化，扩展可能在 1 秒后再检查一次当前网页。你也可以在普通网页打开扩展弹窗，选择「同步当前页」。所有触发方式都遵守相同的本机连接和私密窗口限制。

### 本机鉴权与传输

从 Patina 设置中取得端口和 Token，填入扩展设置页后选择「保存」。扩展会将两项一起写入浏览器的扩展本地存储。保存成功前，原设置继续生效。语言选择即时保存，不改变连接。端口决定本机 Patina 的连接地址。扩展只在发给本机 Patina 的请求头 `Authorization` 中发送 Token。

扩展通过 `http://127.0.0.1:<port>/web-activity` 将 JSON 数据传给同一台电脑上的桌面应用，权限也允许使用等价的 `localhost` 地址。开发者、云服务和第三方服务器不会收到同步的网页数据。

### 存储与保留

源码版本只在后台内存中保留一份临时摘要，供弹窗判断「已同步」是否属于当前页面。摘要由窗口和标签标识、网址及最近响应时间计算得到，只在扩展内部核对，后台重启后失效。扩展不再为查找图标单独缓存页面地址列表。

端口、Token、生成的客户端标识、语言偏好、最近同步状态和待停止标记保存在浏览器的扩展本地存储中。断开连接会移除保存的端口和 Token，并重置对应的状态和待停止标记。客户端标识和语言偏好保留到你清除扩展存储或卸载扩展。

Patina 桌面应用收到网页数据后，按你的本机规则处理。具名记录保留完整 URL，供可选的「URL 地址」字段导出，并提取域名用于分类和统计。标题是否保留取决于你的设置。适用匿名统计时，Patina 记录时长，匿名记录中不保留网页 URL、标题、图标或浏览器客户端标识。你可以在 Patina 中管理记录的保留、编辑、删除、备份与恢复。卸载扩展不会自动删除已有的桌面记录。

### 私密窗口和不支持页面

扩展会在读取网站图标或构造 payload 之前识别并跳过无痕、私密和 InPrivate 标签页，不会向 Patina 发送其完整 URL、标题、图标或同步 payload。浏览器内部页面、扩展页面和其他非 `http`/`https` 页面也会被跳过。

此前的普通网页可能仍在计时时，浏览器失焦、关闭最后一个可同步标签或切到不支持的页面、私密页面，都可能触发停止通知。通知使用固定的 `url: "about:blank"` 和 `incognito: false`，不含真实网页地址、标题、图标或停止原因。技术字段遵循相同的授权规则。若发送失败，扩展可根据本地标记稍后重试，后台重启后也能重试。标记不含浏览历史，在 Patina 确认收到通知或用户更换、移除配对后清除。

Patina 会核对来源再结束记录。例如，Firefox 可能省略浏览器客户端标识。若 Patina 无法确认来源，旧网页可能持续计时，直到收到下一条有效网页信息、前台会话结束或上次观察到期。[本机协议](../../docs/web-sync-protocol.md#无页面信息的停止通知)规定每次观察从接收起最多有效 45 秒。

Patina 接收端继续保留拒绝私密 payload 的兼容保护，用于应对旧客户端或异常本机客户端；它不替代扩展发送前的过滤。

### 扩展不会读取的数据

Patina Web Sync 不会读取或收集页面正文或 DOM 内容、表单值、密码、Cookie、截图、剪贴板内容、下载历史或浏览器历史数据库。

### 浏览器差异与 Firefox 同意

Chromium 系版本请求 `favicon` 权限，用于读取浏览器本地 favicon 缓存。Firefox 不请求这一 Chromium 专属权限。

Firefox 142 及以上版本使用 Firefox 内置的数据同意声明。`authenticationInfo`、`browsingActivity`、`searchTerms` 和 `websiteContent` 是本机同步与完整 URL 导出用途所需的数据类型；声明 `searchTerms` 是因为完整 URL 的查询参数可能包含搜索词。`technicalAndInteraction` 为可选。如果用户拒绝或撤销该可选权限，Firefox 仍会继续核心同步，但不会发送浏览器客户端标识、浏览器类型或扩展版本。

### 分享、出售与二次使用

Patina Web Sync 不出售用户数据，不把同步的网页数据用于广告、分析、画像、信贷决策或跨站跟踪，也不会把这些数据分享给开发者或第三方。

### 用户控制

要停止新请求，请在扩展设置页清空端口或 Token，选择「保存」，并确认显示「已断开连接」。已经发出的请求仍可能到达 Patina。如果保存失败，或所用版本没有断开确认，请在浏览器中停用或卸载扩展。0.2.1 版清空输入框后仍可能沿用旧配对。

在 Patina 中关闭网页同步后，桌面端停止接收新记录。已配对的扩展仍可能尝试连接本机端口。

### 变更与联系

当扩展的数据处理方式变化时，本政策可能更新。更新后的政策和源码会发布在本仓库。

隐私问题或支持请求请使用 [Patina Issues](https://github.com/Ceceliaee/patina/issues)。请省略 Token、私人网址和个人记录。
