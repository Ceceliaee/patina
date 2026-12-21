# Changelog

[扩展发布规则](docs/release.md) · 商店记录 [0.2.0](docs/store-releases/0.2.0.md) / [0.2.1](docs/store-releases/0.2.1.md) / [0.2.2](docs/store-releases/0.2.2.md)

## [Unreleased]

Release: 扩展弹窗读取连接设置或当前标签页失败时，可以点击「重新加载」重试。

### Fixed

- 修复读取失败后弹窗停在「读取中」或仍显示上一页信息的问题。「重新加载」只刷新弹窗，不会触发手动同步。
- 点击「同步当前页」后，扩展会重新核对连接设置和当前标签页。读取失败或已切换到私密页时，不会发起这次同步。

### Internal

- 开发、CI 和 Firefox 审核复建统一使用 Node.js `24.24.0`、pnpm `12.30.1` 和 TypeScript `7.1.2`。
- Chromium 和 Firefox 的测试会核对同步请求的字段、停止通知是否携带网页信息，以及请求体是否超过 64 KiB。
- 生成正式发布说明时，重复的版本条目、无效日期以及缺失、重复或仍为占位文字的摘要都会使检查失败。

## [0.2.2] - 2026-12-14

Release: 新增俄语和西班牙语。保存连接后，可在扩展弹窗同步当前页，查看同步结果或未记录的原因。

### Added

- 新增俄语（Русский），覆盖设置、弹窗和连接提示。Refs [patina#61](https://github.com/Ceceliaee/patina/issues/61)
- 新增西班牙语（Español），覆盖弹窗、设置、同步状态、错误提示及扩展描述。Refs [patina#76](https://github.com/Ceceliaee/patina/issues/76)

### Changed

- 浏览器工具栏、弹出窗口和设置页采用 Patina 新图标。
- Chrome 和 Edge 从浏览器的本地缓存读取图标，Firefox 使用标签页提供的图标信息。扩展不再为查找图标单独保留访问过的网页地址。
- 设置页点击保存或按 Enter 后，端口和 Token 才会一起生效。清空任一项并保存即可断开。手动同步移到普通网页的扩展弹窗。

### Fixed

- 自动、周期和手动同步统一确认聚焦窗口中的活动标签，避免继续报告后台窗口的网页。
- 修复在 Chrome 打开扩展弹窗时，普通网页被误判为「无网页」、无法手动同步的问题。
- 切换网页或重启浏览器后台后，弹窗不会把上一页的「已同步」状态显示在当前页。
- 标题或图标过大时，优先发送完整网址。网址本身过长、请求无法发送时，设置页会提示原因。
- 修复网页记录没有变化时扩展仍显示「已同步」的问题。新版 Patina 确认前台浏览器不匹配时，弹窗和设置页会显示具体原因。Refs [patina#93](https://github.com/Ceceliaee/patina/issues/93)
- 浏览器失焦、标签关闭或切换到内部或私密页面时，按需发送不含页面信息的停止通知。相同配对下可在后台重启后重试。兼容的 Patina 只结束来源匹配的记录。Firefox 未提供来源时，旧记录最迟在末次观察后 45 秒截止。
- 修复切换配对时混用新旧凭据、断开后继续请求和后台状态覆盖草稿的问题。打开设置或切换语言后仍可看到最近的连接错误。
- 其他窗口持续更新标题时，当前页面仍能切换和续报。扩展包内的浏览器名称和描述翻译现已覆盖中、英、俄、西四语。
- 切换网页后取消过时的同步请求，避免旧网页覆盖新网页。若桌面端尚未识别刚切入的浏览器，扩展会重新确认当前页，最多补发一次。

### Internal

- 补充 Chromium 与 Firefox 的匿名统计兼容测试，验证扩展沿用协议 v1、不保存网页身份，也不自行维护 Patina 的匿名规则。
- 开发、CI 和 Firefox 审核复建统一使用 Node `24.23.0`、pnpm `12.15.0` 和冻结锁文件。Firefox 扩展校验工具 web-ext 升级至 `10.8.0`。
- 后台、设置页和弹窗脚本改用 TypeScript，与开发工具一起执行严格类型检查。两个浏览器包从源码生成可直接运行的 JavaScript，不包含类型声明。
- 固定打包顺序，避免系统语言影响 ZIP 内容。生成来源证明前，逐项核对 AMO 公开 XPI 和同标签 Firefox 构建的运行文件。
- 修复发布工作流查询草稿附件时返回 404 的问题，使发布前预检和远端回读同时支持草稿与已公开 Release。

## [0.2.1] - 2026-08-09

Release: Patina Web Sync 0.2.1 改善中英文切换、键盘操作和同步状态提示，统一 Chromium 与 Firefox 的设置页和弹出窗口。

### Changed

- Chromium 与 Firefox 共用设置页和弹出窗口实现，保持设置、操作和状态展示一致。
- 语言菜单支持方向键、Home / End、Enter / Space 和 Escape，关闭后恢复焦点；动态同步状态支持屏幕阅读器播报。
- 同步状态与错误按当前选择的语言显示，切换语言保留端口、Token 和实际同步状态。

### Fixed

- 细分 Token 无效、网页同步关闭、响应格式异常、服务拒绝、HTTP 错误和网络异常，显示对应的中英文提示。
- 将旧版保存的状态消息迁移为稳定状态码和错误码，避免切换语言后仍显示旧语言的提示。

### Internal

- 中英文文案统一维护在 `locales/`，加入审核哈希、生成一致性和硬编码检查，覆盖界面、manifest、状态、错误及无障碍名称。
- 扩展验证覆盖两端隐私、Firefox 可选技术数据授权、响应失败、存储迁移、键盘操作、目标一致性和包确定性。
- 发布流程增加校验和、artifact attestation 与远端回读；相同附件复用、缺失附件补齐，同名附件哈希冲突时失败。
- 固定开发与 CI 工具链，并修复本地发布检查未正确校验传入候选版本的问题。

## [0.2.0] - 2026-07-23

Release: Patina Web Sync 0.2.0 是首个三家浏览器商店正式版本，补齐私密窗口过滤、成功响应校验和上架材料。

### Added

- 补充浏览器商店上架用的共用隐私政策。
- 补充审核员测试说明，覆盖本机 Patina 配置、普通网页同步、私密窗口跳过和错误状态。
- 补充浏览器商店提交参考，以及 Firefox AMO / Microsoft Edge Add-ons 商店页文案草稿。
- 为 Chromium 与 Firefox manifest 增加英语和简体中文 locale messages，支持商店本地化 listing。
- Firefox 142+ 使用内置数据同意声明，核心鉴权、浏览活动、可能包含在完整 URL 查询中的搜索词和网站内容为 required，本机技术与交互数据为 optional。

### Changed

- 将项目版本与两个扩展 manifest 版本更新到 `0.2.0`。
- 扩展会在发送本机网页同步请求前跳过无痕 / 私密标签页。
- 保留当前活动页面的完整 URL（包括 path、query 和 fragment），使 Patina 可以在本机保存并导出“URL 地址”。
- Firefox 最低支持版本调整为 142，以使用浏览器内置数据同意并通过桌面 / Android compatibility validator；拒绝可选技术数据不会影响核心同步。

### Fixed

- 弹窗和选项页只有在本机桥接响应明确返回 `ok: true` 后，才会显示为已同步。

### Removed

- 移除扩展本地伪造的 `enabled` 状态，让 Patina 桌面端继续作为网页同步是否启用的来源。
- 从新 payload 中移除 tab/window ID、采集时间和事件原因等非必要技术字段。

### Internal

- 扩展校验现在覆盖精确权限、本机主机权限、空可选权限、空内容脚本、无痕 / 私密过滤和 `ok: true` 成功响应。
- 扩展校验现在覆盖完整 URL 传输、Firefox 数据同意、manifest locales 和商店素材尺寸；生成 zip 的根目录直接包含 `manifest.json`。
- README 中的发布附件示例改用版本占位符，避免保留旧的 `v0.1.0` 文件名。
- 发布流程新增版本一致性校验；三家商店公开后，Tag 工作流从 AMO 获取同版本公开 listed XPI，并与 Chromium zip 一次性发布 GitHub Release。

## [0.1.1] - 2026-07-05

Release: Patina Web Sync 作为独立伴生扩展首次发布，提供 Chromium zip 与 Firefox 签名 XPI。

### Added

- 首次独立发布 Patina Web Sync 伴生扩展，用于把浏览器前台网页活动写入 Patina 本机接收端。
- 发布 Chromium 系 zip 与经 AMO 签名的 Firefox 系 `.xpi` 安装包。

### Changed

- Chromium 和 Firefox 扩展版本统一为 `0.1.1`，并与独立仓库首个 GitHub Release 对齐。

### Fixed

### Removed

### Internal
