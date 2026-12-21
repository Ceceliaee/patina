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
| Chrome 或 Edge 中事件丢失、图标异常 | [Chromium 后台](../src/chromium/background.ts)和 [manifest](../src/chromium/manifest.json) | `pnpm run extension:chromium:build`，加载 `dist/extensions/chromium/unpacked/` |
| Firefox 数据权限或事件 | [Firefox 后台](../src/firefox/background.ts)和 [manifest](../src/firefox/manifest.json) | `pnpm run extension:firefox:build`，临时加载 `dist/extensions/firefox/unpacked/manifest.json` |
| 设置冲突、同步错误 | [设置页](../src/shared/ui/options.ts)、[弹窗](../src/shared/ui/popup.ts)、[状态模型](../src/shared/background-status.ts) | 重新生成两个目标，比较相同配对下的自动和手动结果 |
| Patina 收到请求后如何处理 | [本机协议](../../../docs/web-sync-protocol.md)、[请求处理](../../../crates/activity/src/platform/web_activity_request.rs)、[活动记录](../../../crates/activity/src/engine/web_activity/mod.rs) | 对照[停止通知用例](../../../crates/activity/src/engine/web_activity/tests/stops.rs)核查接收、拒绝和实际截止 |

仅浏览器 API 和商店要求可以造成目标差异。[一致性检查](../scripts/check-parity.ts)维护逐文件例外和原因。

## 浏览器权限

目标权限由 [Chromium](../scripts/chromium-extension.ts) 和 [Firefox](../scripts/firefox-extension.ts) 检查。图标缺失时照常同步，禁止另向网站取图。Firefox 使用浏览器内置同意。可选权限不可用时，普通页和停止通知均省略整组技术字段。
- 不读取 DOM、正文、表单、密码、截图、剪贴板、Cookie、下载或历史数据库。完整 URL 包含路径、查询参数和片段，可能含搜索词。核对[隐私政策](../PRIVACY.md)、[商店披露](../STORE_LISTING.md)与[审核步骤](reviewer-guide.md)。若需新增数据，先说明用户收益、隐私成本、权限和接收兼容性。协议变化按[接收端先行](../../../docs/web-sync-protocol.md#变更策略)处理。

## 配对与同步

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

新增语言前确认翻译和审核人。[审校检查](../scripts/i18n/)可识别过期记录，开发阶段的待审或实现审查不能充当发布所需的人工审校。反馈只需版本、页面、预期语义与脱敏示例。

## 验证

运行 `pnpm run check`。[检查入口](../scripts/check.ts)串联工具链、类型、语言、目标一致性和产物验证。按需单跑[界面](../scripts/check-ui-accessibility.ts)和[隐私](../scripts/check-runtime-privacy.ts)用例。界面变更实测两目标中英文及改动语言的菜单焦点、动态播报和错误恢复。Firefox 分别验证拒绝和授予可选同意。

依赖改动和候选均执行 `pnpm audit --prod --audit-level high` 和 `pnpm audit`。涉及 manifest、工作流、签名或打包产物时运行 `pnpm run release:check`，按[候选验证](release.md#候选验证)处理告警。

模拟检查不能替代[真实浏览器与公开桌面版联调](reviewer-guide.md)。记录实际使用的浏览器、版本、安装来源、包哈希和脱敏结果。无法执行时说明原因与未覆盖范围。

构建安装包、提交商店审核和发布扩展附件的步骤见[打包与发布](release.md)。
