# 工程质量

## 目的

本文定义 Patina Web Sync 作为小型浏览器扩展伴生项目的质量门槛。

这里的质量指：保护隐私边界、保持浏览器目标可预期、让发布失败在签名前暴露，并避免不必要的项目重量。

## 核心质量原则

- 默认保持本机-only 和隐私保护。
- 对稳定不变量，优先用显式验证脚本，而不是依赖 reviewer 记忆。
- 除非浏览器 API 强制分化，保持 Chromium 和 Firefox 行为一致。
- 让发布步骤可重复、版本感知，并保护 Firefox AMO listed 版本历史与正式 XPI 获取边界。
- 保持仓库小而清楚。只有在减少真实重复或编码稳定边界时才增加抽象。

## 必要验证

提交前默认验证：

```bash
npm run check
```

该命令必须覆盖：

- Node/npm/CI/类型定义工具链一致性
- 本地化 schema、review hash、生成一致性、硬编码自测与目标 parity
- `package.json` 和两个 manifest 的版本一致性
- Chromium 扩展结构和权限检查
- Firefox 扩展结构、权限和 Gecko id 检查
- Firefox AMO `web-ext lint --warnings-as-errors` 检查
- Firefox 142+ data collection permissions 与运行时 optional consent 门
- 三个平台商店素材的 PNG 尺寸、数量和文档路径检查
- 双目标 bridge 成功、关闭、拒绝、HTTP、非 JSON、网络异常和 storage 迁移矩阵
- 语言菜单键盘行为、焦点恢复和动态状态 live region

如果改动触及 manifests、package scripts、release workflow、签名、打包或 asset 命名，还要运行：

```bash
npm run release:check
```

`release:check` 可以生成本地 package artifact，但不得执行 AMO 签名。

## 浏览器扩展不变量

验证和 review 应保护以下不变量：

- 每个目标的 `manifest_version` 保持在受支持的扩展平台版本。
- host permissions 继续限制在 `http://127.0.0.1/*` 和 `http://localhost/*`。
- permissions 和 host permissions 使用精确 allowlist；不得静默接受额外权限。
- `optional_permissions` 和 `optional_host_permissions` 必须为空或缺失。
- `content_scripts` 必须为空或缺失；该扩展不读取页面正文。
- Content security policy 不新增远程 fetch 目标。
- Chromium-only API 和权限留在 Chromium 目标内。
- Firefox 保持 `browser_specific_settings.gecko.id` 为 `web-sync@patina.local`。
- Firefox 保持 `strict_min_version: "142.0"`；required 数据类型精确为 `authenticationInfo`、`browsingActivity`、`searchTerms`、`websiteContent`，`technicalAndInteraction` 只能 optional。
- Firefox 用户拒绝 optional 技术数据时，核心同步必须继续，payload 不得包含 browser client id、browser kind 或 extension version。
- Firefox 不请求 `favicon` 等 Chromium-only 权限。
- 两个目标的 manifest name 和 description 覆盖注册表中的全部语言。包检查须从语言源独立核对 ZIP 内 `_locales/{zh_CN,en,ru,es}/messages.json` 的路径和内容，拒绝缺失、内容不符及额外文件。
- 两个目标都保留有效的 popup、options、icons 和 background 入口。
- 后台在构造网页观察和解析图标前排除私密页。仅当同一配对可能已有观察时，才可发送[不含页面信息的停止通知](web-sync-protocol.md#无页面信息的停止通知)。断开配对后禁止补发。
- 普通 `http` / `https` payload 可以继续携带协议 v1 的 `incognito: false` 字段，以保持 Patina 接收端兼容。
- background 必须保留普通活动页面的完整 URL，使 path、query 和 fragment 可进入本机 Patina 数据导出。
- 新 payload 不发送 tab/window ID、采集时间或事件原因。Patina 可以兼容旧字段，但不能依赖它们。
- 只有普通网页请求的 HTTP 成功、JSON 包含 `ok: true`、服务未关闭且 `changed: true` 时才显示已同步。前台不匹配单独提示，其他成功结果只显示已连接。停止响应不能抹去普通页错误或产生同步成功提示。
- background 与 storage 只保存稳定状态码、错误码及结构化参数，不保存扩展生成的本地化句子。
- Popup、Options、manifest、ARIA 和状态文案只从 `locales/` 生成；目标生成文件不得手改。

## 隐私与数据处理

不得添加读取页面正文、表单内容、密码、截图、剪贴板、cookie、下载历史或浏览器历史数据库的能力。

扩展应只发送 Patina 需要的活动标签页元数据。如果未来变化需要更多数据，先记录用户收益、隐私成本、浏览器权限和 Patina 接收端兼容性，再开始实现。

完整 URL 是明确的产品与导出契约。扩展只对 scheme 做 `http` / `https` 验证，不裁剪 path、query 或 fragment；隐私边界由本机-only 目标、bearer token、私密窗口发送前过滤、公开披露和用户控制共同保证。测试必须证明完整 URL 原样进入 payload，并将查询参数可能包含的 search terms 纳入商店声明。

私密窗口或标签的 URL、标题、图标以及私密状态均不得发送到本机服务。没有旧观察时，切入私密页的请求数须为零。接收端仍忽略带有私密标记的输入。

本地连接 secret 是 Patina bearer token。不要记录、提交或发送到除本机 Patina bridge 请求以外的任何地方。

## 跨浏览器一致性

改动通常应保持 Chromium 和 Firefox 用户行为一致。

当行为必须分化时：

- 在实现或 release notes 中记录浏览器 API 或商店政策原因
- 保持共享协议 payload 兼容
- 保持面向用户的设置说明在浏览器目标之间一致
- 如果该差异成为稳定不变量，更新验证脚本

共同 Popup、Options 和状态映射应来自 `src/shared/`。`npm run check:parity` 必须阻止只更新一个目标、未声明目标文件或生成副本漂移。

## 本地化与无障碍质量

- 每个支持 locale 必须拥有完全相同的消息键和插值参数。
- 中文源或译文变化必须使旧 review hash 失效。
- 硬编码检查必须包含自测，证明缺键、硬编码和 stale exception 会失败。
- 语言菜单使用真实 menu/menuitemradio 键盘模式：打开聚焦、方向键、Home/End、Enter/Space、Escape 与焦点恢复。
- Popup 和 Options 动态状态使用稳定、原子的 polite live region；状态不能只依赖颜色。
- 连续运行两次生成器必须得到零 diff。

## 运行时失败矩阵

让设置页、弹窗和后台共享模拟存储，覆盖提交与断开、写入失败、跨页草稿冲突、后台重启及旧响应晚到。驱动实际注册的事件监听器，对照其他窗口静默与持续更新两种情况。覆盖图标和权限延迟、响应体挂起、取消与有限重试，确认无来源停止通知被确认后不会循环发送。

Chromium 和 Firefox 都必须动态覆盖：成功、Web Sync 关闭、已知/未知 `ok:false`、空对象、`null`、非 JSON 2xx、401/403、其他 HTTP 错误、网络异常、缺 token、私密标签页、内部 URL 与完整 URL。Firefox 还要覆盖 optional technical data 有/无授权。

## 发布质量

发布改动必须防止签名或发布错误版本：

- 打包或发布前，`npm run check:versions` 必须通过。
- Git tag、package version、Chromium manifest version、Firefox manifest version、release title 和 asset 名称必须一致。
- 正式 ZIP/XPI 必须有稳定 `SHA256SUMS`、artifact attestation 和发布后远端回读验证。
- 已存在的同名 Release asset 只有与本次已验证产物 SHA-256 相同时才可复用；缺失资产可补齐，不同哈希必须失败。
- AMO 已接受某个 Firefox manifest version 后，不要再次签同一个版本。
- 不要把未签名 Firefox zip 作为面向用户的 release asset 发布。
- 不要把 `dist/`、`dist-release/` 和 `web-ext-artifacts/` 生成物提交进 git。
- Chrome 和 Firefox zip 根目录必须直接包含 `manifest.json`，不得额外包一层版本目录。
- 商店成品只放对应的 `store-assets/<store>/`；`source/` 不直接上传。
- `npm run check:store-assets` 必须阻止错误尺寸、超量截图、过时素材路径和错误支持链接。
- listing、隐私政策、审核说明、manifest 数据声明和真实 payload 是同一事实的不同表示；任何一处变化都要反向检查其余来源。

## 代码变更风格

优先使用直接、可读的 JavaScript 和 TypeScript。这个仓库刻意保持紧凑，因此不要引入框架迁移、bundler 或共享基础设施，除非它们解决具体维护问题。

脚本的失败信息要足够具体，让未来维护者知道哪个文件或不变量坏了。

UI 文件保持行为简单，不引入远程依赖。扩展页面应能在当前 content security policy 下工作。

## 依赖安全

- 每次依赖调整和候选发布都运行 `npm audit --omit=dev --audit-level=high`；运行时依赖出现 high 或 critical 时不得发布。
- 开发依赖告警不能靠破坏性降级、`--force` 或扩大运行时攻击面来消除；必须核对最新直接依赖、上游修复状态、实际输入边界与产物包含范围。

## 文档质量

当某条质量规则变成长期规则时，更新相关长期文档，而不是只留在临时计划或 commit message 里。

`AGENTS.md` 用于仓库级协作规则。本文用于指导实现和 review 的工程质量规则。
