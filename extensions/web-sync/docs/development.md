# Patina Web Sync 开发与验证

扩展只观察聚焦窗口中的普通活动网页，向同一台电脑上的 Patina 报告。浏览器权限、弹窗、设置页和扩展包由本目录维护。[产品范围](../../../docs/product.md)和[架构分工](../../../docs/architecture.md)适用于整个项目。鉴权、记录、SQLite、备份、清理和桌面展示留在桌面端。扩展独立验证和发布，不接入账号、远程采集、分析、团队或云服务。

## 准备工具链

按[项目清单](../package.json)固定 Node 和 pnpm。若本机没有对应的 pnpm，可在已安装指定 Node 的 Windows 或 Linux x64 上，用 PowerShell 7.4 或更新版本在当前终端准备 CLI。以下命令从项目外的空目录执行。npm 只负责取得指定工具，项目依赖由 pnpm 按扩展锁文件安装。

```powershell
$target = node -p 'process.platform + "-" + process.arch'
if ($target -notin 'linux-x64', 'win32-x64') { throw "Unsupported target $target" }
$prefix = [IO.Directory]::CreateTempSubdirectory('web-sync-pnpm-').FullName
npm install --prefix $prefix --no-save --no-package-lock --ignore-scripts --no-audit --no-fund "@pnpm/exe.$target@12.15.0"
if ($LASTEXITCODE) { throw "pnpm installation failed" }
$bin = Join-Path $prefix "node_modules/@pnpm/exe.$target"
$env:PATH = $bin + [IO.Path]::PathSeparator + $env:PATH
if ((pnpm --version) -ne '12.15.0') { throw "Unexpected pnpm version" }
```

准备好指定版本后进入扩展目录执行 `pnpm install --frozen-lockfile`。从旧版切换时用干净目录，避免沿用 npm 布局。项目关闭了执行脚本前的自动安装，缺少依赖时先检查锁文件与安装结果。给脚本传参时直接追加版本或路径，不在脚本名后加 `--`。

## 开始修改

按[从源码运行](../README.zh-CN.md#从源码运行)准备工具链。本文命令在 `extensions/web-sync/` 执行。先用 `node --version` 和 `pnpm --version` 对照 [.node-version](../.node-version) 与 [package.json](../package.json) 的 `packageManager`，再用 `pnpm install --frozen-lockfile` 按 `pnpm-lock.yaml` 安装依赖。清单与锁不一致时先查明原因。普通桌面开发无需这一步。

后台、共享页面脚本、语言源和开发工具统一用 TypeScript 编写。增加框架、构建器或共享设施前先说明维护收益。

1. 修改源码后执行 `pnpm run check:types`。它用 `tsc --noEmit` 分别严格检查[工具和语言源](../tsconfig.json)与[浏览器脚本](../src/tsconfig.json)，不会写出 JavaScript。
2. 执行 `pnpm run i18n:generate` 重建两个浏览器目标，或用下表的构建命令只生成要调试的目标。生成器用 Node 的 `stripTypeScriptTypes` 移除类型标注，保留各自独立的经典脚本。浏览器代码只用可擦除的类型语法，避免运行时模块导入。生成步骤本身不检查类型。
3. 从 `dist/extensions/<目标>/unpacked/` 加载或重新加载扩展。每次构建、打包都会从源码重新生成目标，无需预先准备 `dist/`。

| 要处理的问题 | 修改入口 | 如何观察结果 |
| --- | --- | --- |
| Chrome 或 Edge 中事件丢失、图标异常 | [Chromium 后台](../src/chromium/background.ts)和 [manifest](../src/chromium/manifest.json) | `pnpm run extension:chromium:build`，加载 `dist/extensions/chromium/unpacked/` |
| Firefox 数据权限或事件 | [Firefox 后台](../src/firefox/background.ts)和 [manifest](../src/firefox/manifest.json) | `pnpm run extension:firefox:build`，临时加载 `dist/extensions/firefox/unpacked/manifest.json` |
| 设置冲突、同步错误 | [设置页](../src/shared/ui/options.ts)、[弹窗](../src/shared/ui/popup.ts)、[状态模型](../src/shared/background-status.ts) | 重新生成两个目标，比较相同配对下的自动和手动结果 |
| Patina 收到请求后如何处理 | [本机协议](../../../docs/web-sync-protocol.md)、[请求处理](../../../crates/activity/src/platform/web_activity_request.rs)、[活动记录](../../../crates/activity/src/engine/web_activity/mod.rs) | 对照[停止通知用例](../../../crates/activity/src/engine/web_activity/tests/stops.rs)核查接收、拒绝和实际截止 |

两个目标使用 Manifest V3。Chromium 使用 service worker，Firefox 使用后台脚本。仅浏览器 API 或商店要求可以造成行为差异。把原因写进实现或发布说明，在[差异清单](../scripts/check-parity.ts)逐文件列明稳定理由并补检查。其余文件须双向存在、字节一致。共享 UI 的 [platform.ts](../src/shared/ui/platform.ts) 只适配存储、标签、消息和打开设置页所需的浏览器 API。

## 浏览器权限

- 两个目标都需要 `alarms`、`storage`、`tabs`。仅 Chromium 可另用 `favicon` 读取浏览器本地图标缓存。Firefox 使用活动标签提供的图标信息。图标缺失时仍可同步网页，禁止向网站另行取图。
- 主机权限仅含 `http://127.0.0.1/*` 和 `http://localhost/*`。普通可选权限、可选主机权限和 `content_scripts` 只能缺失或为空。CSP 禁止远程连接和代码。不加载远程脚本、字体、样式、分析或界面素材。
- Firefox 固定 Gecko ID `web-sync@patina.local`，最低版本 `142.0`。使用内置数据同意以覆盖平台兼容要求，避免第二套同意界面。必需类别精确为 `authenticationInfo`、`browsingActivity`、`searchTerms`、`websiteContent`。
- Firefox 仅将 `technicalAndInteraction` 列为可选数据。拒绝、撤销、查询失败或超时时，核心同步继续，普通网页和停止通知均省略 `browserClientId`、`browserKind`、`extensionVersion`。授权后可发送这三项，Chromium 默认发送。
- 不读取 DOM、正文、表单、密码、截图、剪贴板、Cookie、下载或历史数据库。完整 URL 包含路径、查询参数和片段，可能含搜索词。核对[隐私政策](../PRIVACY.md)、[商店披露](../STORE_LISTING.md)与[审核步骤](reviewer-guide.md)。若需新增数据，先说明用户收益、隐私成本、权限和接收兼容性。协议变化按[接收端先行](../../../docs/web-sync-protocol.md#变更策略)处理。

## 配对与同步

1. **保存配对**。设置页只在首次打开且两项均未存储时预填端口 `12345`。端口须为 `1024–65535` 的整数，Token 去除首尾空白。选择保存或按 Enter 才一次提交两项。端口非法且两项均已填时保留旧配对。清空任一项后保存会同时清空两项。损坏的存储不得通过默认值恢复为有效配对。
2. **防止旧状态覆盖新配对**。扩展同源页面和后台通过 Web Locks 串行执行配对提交、旧状态迁移和状态写入。锁内重读配对、启动请求，在等待网络响应前释放锁，写回时复查。跨页冲突保留草稿，要求重新加载。存储读取失败时禁用保存，写入失败仍沿用上次成功值。更换或清除配对时撤销旧任务，重置错误和待停止标记。重复保存相同有效配对不得重置状态。断开后不再发起请求，已发出的请求可能到达。
3. **选择当前页**。启动、安装、切页、导航、关闭、焦点和配对变化、周期刷新及弹窗操作都交给同一个发送任务。刷新周期设为 30 秒。只保留最新待处理请求。页面或焦点变化时撤销旧观察、尝试中止在途请求并取消旧重试。忽略已知后台窗口的更新，同页标题或图标从首次变化起合并 200 毫秒，后续事件不能无限延后执行。
4. **核实再发送**。只取最后聚焦窗口的活动标签。窗口失焦时，Chromium 仅在同一普通窗口的工具栏弹窗可见且持有焦点时继续。弹窗须在 300 毫秒内确认窗口归属，超时或关闭即停止。私密、内部和其他非 HTTP(S) 页面在图标解析和网页请求构造前排除，不回退到其他标签。Chromium 图标和 Firefox 数据权限查询各限时 2 秒。异步操作后复查窗口、标签、URL、私密状态及配对。按[请求字段](../../../docs/web-sync-protocol.md#request-body)保留完整 URL、可用标题、图标信息和 `incognito: false`，不发送标签页或窗口 ID、采集时间和事件原因。Token 仅存于扩展本地存储，仅用于本机请求的 Bearer 鉴权，禁止写入日志、仓库或测试证据。
5. **区分网页与停止通知**。普通页发出前记下 `webActivityPublished` 布尔值。若无合格页面且没有旧观察，不发请求。若同一配对可能已有观察，按[停止通知](../../../docs/web-sync-protocol.md#无页面信息的停止通知)发送固定 `about:blank`，省略真实页面、图标、标题和原因。未送达时可在下一次事件或后台重启后重试。收到确认即清除标记，即使 `changed: false` 也不循环补发。
6. **区分确认与计时**。桌面端只有核对来源才能提前结束记录。Firefox 无标识等情况下，旧记录可能持续到下一条合格观察、原生活动截止或[末次观察满 45 秒](../../../docs/web-sync-protocol.md#活动资格与有效截止)，以先到者为准。旧扩展无停止通知也受此截止约束。[匿名统计](../../../docs/web-sync-protocol.md#匿名统计与标题隐私)仍需本机收到网页信息，匿名记录不保留 URL、标题、图标或客户端标识。扩展不得缓存网页历史。

## 状态与错误

弹窗只有在当前普通页与后台最近一次成功确认匹配时才显示「已同步」。[后台与弹窗](../src/shared/background-status.ts)用窗口、标签、URL 和确认时间计算摘要。后台只保留当前一份，换页、失焦、换配对或重启后失效。摘要不写入存储或同步请求。Chromium 读取浏览器本地图标缓存，不在扩展中维护按网页地址索引的缓存。

[状态模型](../src/shared/background-status.ts)用稳定代码、时间戳和结构化参数保存状态。迁移时直接读取原始值，识别旧 `lastMessage` 后删除。不得持久化翻译、服务自由文本或异常，也不允许用服务消息决定控制流。若增加诊断详情，须单独限长、排除凭据，并与主提示分离。

| 场景 | 记录与恢复 |
| --- | --- |
| 配对不完整、新配对已保存、普通页请求进行中 | 依次为 `needs-config`、`configured`、`connecting`。缺 Token 时可附 `missing-token`。提示用户完成设置、打开普通页或等待结果 |
| 无普通页或处于私密页 | `disconnected` 或 `private`。新配对还没有同步结果时可保留 `configured`。回到普通页再试 |
| 普通网页收到[有效确认](../../../docs/web-sync-protocol.md#response-body) | 只有 `changed: true` 为 `synced`。明确前台不匹配为 `foreground-mismatch`，其余为 `connected`，包括旧服务缺少变化原因。`changed: false` 时最多在 1 秒后重新核实并补一次 |
| 明确关闭、鉴权失败 | `disabled` 与 `web-recording-disabled` 提示开启服务。HTTP 401/403 或已知鉴权错误映射为 `invalid-token`，提示重新配对 |
| 请求体过大 | 标题最多保留 512 个 Unicode 码点，图标地址超过 8192 个 UTF-16 码元时省略。按[请求体字节上限](../../../docs/web-sync-protocol.md#request-body)继续缩减可选字段。仍超限时本地返回 `error` 和 `payload-too-large`，不发请求，提示尝试较短的网址 |
| 其他 HTTP 失败、无效成功响应、未知拒绝 | `error` 下分别用 `http-error`、`invalid-response`、`service-rejected`。只允许前者携带整数 `httpStatus`（100–599）。空对象、数组、非 JSON 或缺布尔 `ok` 均不能确认同步 |
| 网络异常或超时、无法识别的旧错误 | `request-failed` 包含读取响应体在内的 5 秒超时。检查本机服务与端口。无法归类的旧错误或缺少代码用 `unknown-service-error` |

保存反馈单独显示。设置页优先保留最近普通页错误，切换语言、进入内部页和收到停止响应均不能清除它。只有更换或清除配对、普通页成功才解除旧错误（`none`）。停止通知不产生网页同步成功提示。

## 界面与本地化

按 [Quiet Pro](../../../docs/ui.md) 和[本地化原则](../../../docs/localization.md)设计。320 像素宽的弹窗展示当前页与状态，只有这里提供手动同步。设置页纵向排列配对字段、保存操作与语言菜单。使用系统字体、共用 CSS 变量和简单分隔，避免嵌套卡片、装饰背景、强阴影、动画和无必要的新页面。所有输入有相邻可见标签。保持默认、悬停、按下、键盘焦点、禁用和等待状态可辨。成功、警告和错误用可读文字说明，错误给出下一步。

- 语言菜单用 `menu` 与 `menuitemradio`。检查打开后的焦点、方向键、Home/End、Enter/Space、Escape 和关闭后的焦点恢复。动态状态使用固定位置、原子更新的 `polite` live region，避免抖动或重复播报。
- [注册表](../locales/registry.ts)定义顺序、默认值和浏览器目录。扩展默认 `zh-CN`，旧 `en` 迁移为 `en-US`，未知值回写默认值。设置页即时保存语言，弹窗随之显示。浏览器管理页按自身语言选用 manifest 翻译。显式传入 locale，若缓存也须按 locale 区分。切换语言不得提交草稿、改变状态、时间戳、配对或请求字段。
- [消息结构](../locales/schema.ts)和 `locales/<locale>/{ui,manifest}.ts` 是界面、状态、错误、帮助、辅助名称、默认回退及 manifest 名称与描述的唯一人工源。按语义命名键，所有语言使用同一组键和命名参数，禁止拼接前缀。产品名、Token、协议标识、存储键和内部检查标识保持原样。暂不引入复数 DSL，真实复数、复杂格式、批量审校、RTL 或共享语言包需求出现时再评估工具。
- 新增语言前由维护者确认翻译和审核安排，更新结构、注册表、[审核记录](../locales/review-manifest.ts)及自测。按稳定键排序规范化后计算 SHA-256，源文或译文变化都使旧审核失效。0.2.0 公开文案仅可作为历史基线。日常检查允许 `pending`，实现审查可以如实记录，不能冒充人工审校。发布时所有生产语言须有当前哈希、日期、实际审核者与 `approved`，仅接受已完成的 `copy-review` 或既有 `maintainer-copy-review`，遵循[审核策略](../scripts/i18n/review-policy.ts)。不按语言放宽。反馈只需产品版本、页面、预期语义和脱敏示例，修订时核对桌面术语。
- 执行 `pnpm run i18n:generate`，连续两次输出应一致。只修改语言源、TypeScript 和 HTML 模板，勿手改或提交 `dist/` 中的产物。用 `pnpm run check:i18n` 核对消息结构、审校信息和生成内容。硬编码例外须精确列出文件、值或模式、负责人和理由。禁止整目录或整语言豁免。缺键、硬编码、过期例外及生成漂移均应失败。

## 验证

先看[验证范围](../../../docs/quality.md#验证范围)。从[项目脚本](../package.json)按改动选取短检查，如 `pnpm run check:parity`。提交扩展改动前运行 `pnpm run check`，其中包含两组类型检查。界面和隐私测试加载构建后的 HTML 与 JavaScript。应能从失败信息定位文件与约束。

| 改动 | 定向验证 |
| --- | --- |
| 工具链、版本、平台声明 | `check:toolchain`、`check:versions`、`extension:chromium:check`、`extension:firefox:check` 与 `extension:firefox:lint`。检查版本、图标、入口、CSP 和精确权限，Firefox lint 视警告为错误 |
| UI 和语言 | `check:i18n:self-test`、`check:i18n`、`check:parity`、[check:ui-accessibility](../scripts/check-ui-accessibility.ts)。两目标至少实测中英文的弹窗、设置、菜单和动态状态，改动语言一并覆盖 |
| 配对、权限、同步 | [check:runtime-privacy](../scripts/check-runtime-privacy.ts)。共享模拟存储驱动真实监听器，覆盖冲突、写入失败、重启、乱序、后台窗口持续更新、超时、取消、有限重试和上述响应矩阵。私密首访请求数为零。Firefox 拒绝和授予可选同意时分别检查网页及停止字段 |
| 依赖、素材和发布 | `check:store-assets`、`check:release-workflow`。依赖改动和候选均执行 `pnpm audit --prod --audit-level high` 和 `pnpm audit`。涉及 manifest、打包脚本、工作流、签名、包或附件命名时加跑 `pnpm run release:check`，按[候选验证](release.md#候选验证)处理告警并检查产物 |

模拟检查不能替代[真实浏览器与公开桌面版联调](reviewer-guide.md)。记录实际使用的浏览器、版本、安装来源、包哈希和脱敏结果。无法执行时说明原因与未覆盖范围。
