# Patina Web Sync 开发与验证

扩展只向同机 Patina 报告聚焦窗口的普通活动网页。鉴权、记录、清理和展示由桌面端负责。两端共同遵守[本机协议](../../../docs/web-sync-protocol.md)。

## 准备工具链

使用[项目清单](../package.json)指定的 Node 与 pnpm。在缺少 pnpm 的 Windows 或 Linux x64 环境，可用 PowerShell 7.4 以上版本从扩展目录运行以下命令。安装在仓库外的临时目录完成。

```powershell
$version = (Get-Content -Raw -LiteralPath package.json | ConvertFrom-Json).engines.pnpm
if ($version -cnotmatch '^\d+\.\d+\.\d+$') { throw 'Missing pinned pnpm version' }
$target = node -p 'process.platform + "-" + process.arch'
if ($target -notin 'linux-x64', 'win32-x64') { throw "Unsupported target $target" }
$prefix = [IO.Directory]::CreateTempSubdirectory('web-sync-pnpm-').FullName
Push-Location -LiteralPath $prefix
try {
    npm install --prefix $prefix --no-save --no-package-lock --ignore-scripts --no-audit --no-fund "@pnpm/exe.$target@$version"
    if ($LASTEXITCODE) { throw "pnpm installation failed" }
} finally { Pop-Location }
$bin = Join-Path $prefix "node_modules/@pnpm/exe.$target"
$env:PATH = $bin + [IO.Path]::PathSeparator + $env:PATH
if ((pnpm --version) -ne $version) { throw "Unexpected pnpm version" }
```

准备好指定版本后进入扩展目录执行 `pnpm install --frozen-lockfile`。从旧版切换时用干净目录，避免沿用 npm 布局。项目关闭了执行脚本前的自动安装，缺少依赖时先检查锁文件与安装结果。给脚本传参时直接追加版本或路径，不在脚本名后加 `--`。

## 开始修改

下列命令从 `extensions/web-sync/` 执行。`pnpm run check:types` 做严格类型检查。`pnpm run i18n:generate` 只擦除类型并重建两套经典脚本，加载方式见[从源码运行](../README.zh-CN.md#从源码运行)。

| 要处理的问题 | 修改入口 | 如何观察结果 |
| --- | --- | --- |
| 上报合并、停止、超时或重试异常 | [共用后台逻辑](../src/shared/background-worker.ts)由[生成脚本](../scripts/runtime.ts)拼接在各自的浏览器适配代码之后。每个后台实例独立维护请求和定时器 | `pnpm run check:runtime-privacy`，核对两端上报顺序及次数 |
| 图标未显示或重复传输 | [本地图标处理](../src/shared/favicon.ts)、[Firefox 图标地址](../src/firefox/background.ts)、[后台发送](../src/shared/background-worker.ts)与[本机协议](../../../docs/web-sync-protocol.md#request-body) | 运行 `pnpm run check:runtime-privacy`，检查大图缩放、同源地址、无图继续同步、换图重发、私密页与失焦取消 |
| Chrome 或 Edge 中事件丢失 | [Chromium 后台](../src/chromium/background.ts)和 [manifest](../src/chromium/manifest.json) | `pnpm run extension:chromium:build`，加载 `dist/extensions/chromium/unpacked/` |
| Firefox 数据权限或事件 | [Firefox 后台](../src/firefox/background.ts)和 [manifest](../src/firefox/manifest.json) | `pnpm run extension:firefox:build`，临时加载 `dist/extensions/firefox/unpacked/manifest.json` |
| 设置冲突、同步错误 | [设置页](../src/shared/ui/options.ts)、[弹窗](../src/shared/ui/popup.ts)、[状态模型](../src/shared/background-status.ts) | 重新生成两个目标，比较相同配对下的自动和手动结果 |
| Patina 收到请求后如何处理 | [本机协议](../../../docs/web-sync-protocol.md)、[请求处理](../../../crates/activity/src/platform/web_activity_request.rs)、[活动记录](../../../crates/activity/src/engine/web_activity/mod.rs) | 对照[停止通知用例](../../../crates/activity/src/engine/web_activity/tests/stops.rs)核查接收、拒绝和实际截止 |

仅浏览器 API 和商店要求可以造成目标差异。[一致性检查](../scripts/check-parity.ts)维护逐文件例外和原因。

## 浏览器权限

目标权限由 [Chromium](../scripts/chromium-extension.ts) 和 [Firefox](../scripts/firefox-extension.ts) 检查。扩展不得访问网站取图，图标缺失时照常同步。Firefox 使用浏览器内置同意。可选权限不可用时，普通页和停止通知均省略整组技术字段。

不读取 DOM、正文、表单、密码、截图、剪贴板、Cookie、下载或历史数据库。完整 URL 包含路径、查询参数和片段，可能含搜索词。核对[隐私政策](../PRIVACY.md)、[商店披露](../STORE_LISTING.md)与[审核步骤](reviewer-guide.md)。若需新增数据，先说明用户收益、隐私成本、权限和接收兼容性。协议变化按[接收端先行](../../../docs/web-sync-protocol.md#变更策略)处理。

## 配对与同步

图标优先使用内嵌图片。Chrome 和 Edge 可读取浏览器本地图标缓存。Firefox 系浏览器只提供 HTTP 或 HTTPS 图标地址时，[Firefox 后台](../src/firefox/background.ts)仅为符合条件的标准端口 HTTPS 页面构造同源 `favIconUrl`。保留合适的图片路径，去掉查询参数和片段。跨源地址、CDN 地址或不合适的路径改用原网站的 `/favicon.ico`。不得发送第三方图标地址，也不得以当前页面路径取图。完整页面 `url` 继续单独上报。

桌面端依据前台可执行文件识别 Firefox 系浏览器。仅当桌面端接受实时具名同步且该完整域名缺少本地图标时，才可能[向原网站取图](../../../crates/activity/src/platform/firefox_favicon.rs)。扩展的可选技术字段不决定取图资格。

桌面端在解析域名和发送请求前分别检查[Windows 代理设置](../../../crates/windows-integration/src/windows/proxy.rs)和[环境代理](../../../crates/activity/src/platform/firefox_favicon/route.rs)。可使用手动设置的 HTTP 或 HTTPS 代理、明确指定的 SOCKS5 代理，或 `HTTPS_PROXY`、`ALL_PROXY` 指定的兼容代理。仅设置 `HTTP_PROXY` 或 `SOCKS_PROXY` 不足以确定 HTTPS 请求使用的代理。只有确认系统和环境均未配置代理时才允许直连。

代理例外（包括匹配的 `NO_PROXY`）、代理失败、设置不明确或前后变化、凭据不受支持、配置了自动配置脚本（PAC）或仅有自动检测时，跳过下载，保留本地图标。不得因代理失败或例外改用直连。

即使使用代理，桌面端也要通过系统 DNS 查询原域名，逐一确认返回的 IP 均为公网地址。无法确认时跳过下载。[传输层](../../../crates/activity/src/platform/firefox_favicon/transport.rs)向代理指定已检查的目标 IP 和 443 端口建立隧道，使用原域名验证 TLS 证书。桌面端无法识别仅在浏览器内设置的代理，也无法控制代理内部转发。核对[隐私政策](../PRIVACY.md#网站图标)和[分进程验证步骤](reviewer-guide.md#check-the-desktop-request-separately)，分开验证扩展上报、桌面请求和本地保存。

同一完整域名的图标信息实际随请求发出且收到 `changed: true` 后，后台用一份内存摘要在 5 分钟内省略重复图标。手动同步、重新配对、失焦或进入私密页会清除这份摘要。重传周期从上次成功发送图标算起，后续省略图标的请求不能延长它。图片处理与 Firefox 权限查询共用准备时限。图片超时仍可同步页面。

保存时一起提交端口和 Token。并发修改保留本页草稿，提醒用户先重载。不要持锁等待网络响应。每次异步查询之后，重新确认配对、窗口、标签和私密状态，防止旧页面写入新配对。

私密浏览、失焦或内部页不得回退到其他标签。此前可能有记录时，按[停止通知](../../../docs/web-sync-protocol.md#无页面信息的停止通知)处理。收到确认只说明请求已处理。无法识别来源时，旧记录仍可能持续至有效截止。Token 只用于本机鉴权，日志和复现材料均需脱敏。

### 0.2.1 版兼容性

- 清空端口或 Token 后，扩展仍可能沿用旧配对。要停止请求，请在浏览器中停用或卸载扩展。
- 如果未在 Firefox 中允许提供可选技术信息，从其他浏览器切回已打开的网页时，短暂访问可能漏记。请保持 Firefox 在前台，稍等片刻后打开扩展弹窗，点击「同步当前页」。计时从匹配成功时开始，之前的时间不会补记。

## 状态与错误

弹窗的「已同步」只对应当前页最近一次有效确认，不能由服务连通推断。确认摘要留在后台内存。[状态模型](../src/shared/background-status.ts)管理迁移和错误映射，只持久化稳定代码及受限参数。服务自由文本不得用于显示、记录或控制流程。

保存反馈单独显示。设置页优先保留最近普通页错误，切换语言、进入内部页和收到停止响应均不能清除它。只有更换或清除配对、普通页成功才解除旧错误（`none`）。停止通知不产生网页同步成功提示。

## 界面与本地化

按 [Quiet Pro](../../../docs/ui.md) 和[本地化原则](../../../docs/localization.md)设计。手动同步只放在展示当前页与状态的[弹窗](../src/shared/ui/popup.html)。设置页按配对、保存、语言的顺序排列。系统字体和简单分隔足以区分层次。操作状态要可辨，错误说明用户下一步能做什么。

[语言源](../locales/)按语义命名。显式区分语言和缓存，保留产品名、Token 与协议标识。切换语言不得提交草稿或更改同步状态。浏览器管理页按浏览器语言选择翻译。

新增语言前，由维护者确认翻译和审核人。开发时可标为待审，或如实记录仅审查了实现。文案变更后重新审校，在[各语言的审校记录](../locales/review-manifest.ts)中填写当前内容哈希、日期、实际审校者、审校类型和状态。反馈只需版本、页面、预期语义与脱敏示例。

发布前须独立审校各语言的实际文案。可由人工或独立的 Codex 审校完成。将审校与起草分开，对照界面和操作结果核实含义、权限提示与失败后的处理。Codex 审校如实署名 `Codex`，类型用 `copy-review`。按[候选验证](release.md#候选验证)保留审校范围和证据。

## 验证

运行 `pnpm run check`。[检查入口](../scripts/check.ts)串联工具链、类型、语言、目标一致性和产物验证。按需单跑[界面](../scripts/check-ui-accessibility.ts)和[隐私](../scripts/check-runtime-privacy.ts)用例。界面变更实测两目标中英文及改动语言的菜单焦点、动态播报和错误恢复。Firefox 分别验证拒绝和授予可选同意。

依赖改动和候选均执行 `pnpm audit --prod --audit-level high` 和 `pnpm audit`。涉及 manifest、工作流、签名或打包产物时运行 `pnpm run release:check`，按[候选验证](release.md#候选验证)处理告警。

模拟检查不能替代[真实浏览器与公开桌面版联调](reviewer-guide.md)。记录实际使用的浏览器、版本、安装来源、包哈希和脱敏结果。无法执行时说明原因与未覆盖范围。

构建安装包、提交商店审核和发布扩展附件的步骤见[打包与发布](release.md)。
