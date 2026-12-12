# 架构

## 所有权

Patina Web Sync 拥有浏览器侧客户端。Patina 拥有接收端、校验、存储和桌面端展示。

边界刻意保持简单：

```text
Browser extension -> local HTTP POST -> Patina desktop app -> local Patina data model
```

本仓库不应长出 Patina 数据层、远程后端或桌面应用运行时。它应该保持为一个浏览器扩展项目，只带少量构建和发布自动化。

## 仓库结构

- `src/shared/`：两个目标共用的 Popup、Options、语言运行时、状态模型与平台适配契约；目标副本由生成器产出。
- `src/chromium/`：Chromium 系 Manifest V3 目标入口、manifest、后台脚本、图标与生成产物。
- `src/firefox/`：Firefox 目标入口、manifest、后台脚本、图标、稳定 Gecko id、Firefox 142+ 数据同意声明与生成产物。
- `locales/`：用户可见语言的唯一人工维护源、locale registry 和审核哈希。
- `scripts/`：验证、构建、打包和签名辅助脚本。
- `store-assets/<store>/`：各浏览器商店可上传成品；`store-assets/source/` 只保留源图和历史图。
- `STORE_LISTING.md`：Chrome Web Store、Firefox AMO 和 Microsoft Edge Add-ons 共用商店信息草案。
- `docs/product-principles-and-scope.md`：产品边界和范围规则。
- `docs/architecture.md`：长期所有权和模块边界规则。
- `docs/engineering-quality.md`：验证、隐私、发布和跨浏览器质量规则。
- `docs/quiet-pro-component-guidelines.md`：轻量扩展 UI 设计规则。
- `docs/localization.md`：语言事实源、生成、审核和语言无关状态规则。
- `docs/store-submission.md`：浏览器商店上架准备参考。
- `docs/versioning-and-release-policy.md`：扩展版本和发布规则。
- [Web Sync 本机协议](web-sync-protocol.md)：与 Patina 共享的本机协议。

## 运行流程

1. 设置页把端口和 Token 作为一对草稿。点击保存或按 Enter 一次写入完整配对，清空任一项后保存则清除两项和待停止标记。后台只读取有效的已保存配对。换配对或断开会撤销旧任务，断开后不再发起请求。语言独立即时保存。
2. 扩展确认最后聚焦窗口仍处于 `focused` 状态，再读取该窗口真正活动的普通标签。失焦、私密窗口及内部页不提供页面元数据；手动同步也遵循相同资格。
3. 扩展校验活动 URL 为普通 `http` / `https` 页面，再构造包含完整 URL、标题、图标信息和 `incognito: false` 的协议 payload。Chromium 携带 client id、浏览器类型和扩展版本；Firefox 只在用户授予 optional technical consent 后携带这些字段。
4. 扩展使用 `Authorization: Bearer <token>` 向 `http://127.0.0.1:<port>/web-activity` 发送 payload。
5. Patina 按 Patina 拥有的规则接收、拒绝、存储、清洗和展示记录。
6. 扩展分别记录页面状态、最近普通页请求的错误和“可能已有观察”的布尔值。切入设置页或发送停止通知都保留未解决的连接错误。相同配对可在后台重启后补发停止通知。收到确认即清除标记，实际截止由接收端根据来源决定。

自动、周期、弹窗手动同步和停止通知共用单个发送任务，只保留最新待处理请求。切页、导航、关闭和焦点变化立即撤销旧观察并尝试中止在途请求。忽略已知后台窗口的标签更新。同页标题和图标变化从首次事件起合并 200 毫秒，后续更新不延后执行。异步查询后重查窗口、标签、URL 和私密状态，发送前和处理响应前核对配对。

HTTP 超时为 5 秒，包含读取响应体。Chromium 本地图标和 Firefox 可选权限查询限时各 2 秒，无法确认授权时省略技术字段。普通网页返回成功且 `changed: false` 时可在 1 秒后复查一次。停止通知只在仍待确认且配对未变时随下一次合格事件重试。观察截止与来源要求见[协议](web-sync-protocol.md#无页面信息的停止通知)。

设置页、弹窗和后台通过同一扩展来源的 Web Locks 串行处理配对提交、旧状态迁移和配对相关的状态写入。后台在锁内重读配对并启动请求，等待网络响应前释放锁，写回结果时重新检查。单靠存储变更通知无法阻止上一次配对已经排队的写入。

## 共享 UI 与平台边界

Popup、Options、消息格式化和状态到视图模型的映射属于稳定的双目标能力，放在 `src/shared/`。构建前生成器把这些文件和 locale catalog 确定性写入两个目标目录，使直接加载和商店打包都使用完整目标目录。

`platform.js` 是 UI 的薄适配边界，只封装 storage、tabs、runtime message 与 options page API 的 Promise 差异。Chromium 与 Firefox 后台入口保持目标专属：Chromium 拥有本地 favicon cache，Firefox 拥有 optional technical data consent。共同的状态/错误分类使用同一生成状态模块。

生成的目标副本没有独立所有权，不得手工修补。`check:i18n` 和 `check:parity` 必须在目标副本漂移时失败。parity 允许差异清单必须同时写明文件和稳定理由；没有列入清单的目标文件必须字节一致。

## 浏览器目标规则

Chromium 和 Firefox 目标应提供一致的用户行为，除非浏览器 API 差异需要目标专属实现。

Chromium 专属行为可以使用 Chromium-only API，例如 `favicon` 权限和本地 favicon cache 查询。

Firefox 专属行为必须保留稳定的 `browser_specific_settings.gecko.id`，并使用 Firefox 142+ 内置数据同意。用户拒绝 optional technical data 时，核心同步仍然工作。同一个 Gecko id 一旦产出过 AMO 签名版本，Firefox manifest version 不得回退。

## 协议边界

协议契约位于 [`web-sync-protocol.md`](./web-sync-protocol.md)。

Patina Web Sync 只有在确认 Patina 能安全忽略或接收新字段后，才能添加客户端字段。扩展开始依赖新版 Patina 前，Patina 应先能接收旧客户端和新客户端 payload。

普通桌面更新不应引入 Patina 和 Patina Web Sync 同日锁步发布要求。

## 隐私与安全边界

扩展应继续避免 content scripts，除非有明确且经过审视的理由。

扩展不得读取页面正文、表单内容、密码、截图、剪贴板、cookie、下载历史或浏览器历史数据库。

完整 URL 是 Patina 数据导出契约的一部分，因此扩展应保留浏览器提供的 path、query 和 fragment。该数据只发送到本机 Patina；私密窗口必须在读取和发送前跳过，商店声明必须覆盖查询参数可能包含的搜索词或敏感内容。

连接凭据是用户输入的本机 Patina bearer token。扩展只应把它保存在浏览器扩展本地存储中，并且只用于本机 Patina 请求。

网络权限应保持限制在 `http://127.0.0.1/*` 和 `http://localhost/*`，除非产品边界被明确改变。
