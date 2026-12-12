# 浏览器商店提交参考

## 目的与当前边界

本文是 Patina Web Sync 在 Chrome Web Store、Firefox AMO 和 Microsoft Edge Add-ons 提交时的长期参考。

已完成版本的日期、哈希和审核结果见 `docs/store-releases/<version>.md`。每个新版本仍需分别完成包、文案、隐私政策、审核说明、素材和 go / no-go 检查；真实上传、提交审核、发布或分发范围选择是单独的外部操作，需要用户明确执行或授权。

扩展发送当前非私密活动页面的完整 URL（包括 path、query 和 fragment），使 Patina 可以保存并导出“URL 地址”；不发送 tab/window ID、采集时间或事件原因。Firefox 最低版本为 142.0，并使用内置数据同意。具体候选版本和审核状态只记录在对应的版本化商店记录或当前发布工作记录中。

## 唯一事实来源

- 中英文 listing、字段对照、权限理由和数据分类：根目录 `STORE_LISTING.md`。
- 共用隐私政策：根目录 `PRIVACY.md`。
- 审核员步骤：`docs/store-reviewer-test-instructions.md`。
- 运行时 payload：[Web Sync 本机协议](web-sync-protocol.md) 和两个目标的 `background.js`。
- 上传素材：`store-assets/<store>/`；`store-assets/source/` 不直接上传。
- 版本与签名规则：`docs/versioning-and-release-policy.md`。

三个后台不得现场创造与上述来源冲突的事实。平台必须使用不同字段名时，只转换格式，不改变含义。

## 商店文案隔离规则

- 面向用户的商店名称、短描述和详细描述只能描述当前提交的构建，不得提及或对比其他浏览器、其他扩展商店。
- 共用描述保持平台中立；平台特有的权限或兼容性事实放到该平台专属字段、隐私表单或审核员说明。
- 粘贴公开描述前，必须搜索 `Chrome`、`Edge`、`Firefox`、`Safari` 和商店名称。除非平台要求且名称指向当前目标，否则必须移除匹配项。
- 审核员说明也优先使用当前平台术语；测试内部页面时只写当前平台的内部 URL。

## 提交前版本门

1. 读取 `package.json` 和两个 manifest，确认版本一致。
2. 查看本地 Git tag 和 GitHub Release。
3. 在 AMO Developer Hub 检查稳定 Gecko ID `web-sync@patina.local` 已接受、签名或上传的最高版本。
4. 检查 Chrome Web Store 和 Edge Partner Center 是否已有同版本草稿或上传记录。
5. 只有候选版本未被相关平台占用时，才可继续上传；否则先把 package 与两个 manifest 统一前进到更高版本。
6. 运行 `npm run check` 和 `npm run release:check`。

不得为了验证文档、manifest 或本地包而运行 `npm run extension:firefox:sign`。

## 共用隐私与产品事实

- 单一用途：为本机 Patina 自动补充当前非私密活动网站的时间记录上下文。
- 依赖：同一台 Windows 电脑上的免费 Patina 桌面应用。
- 鉴权：Patina Settings 生成的本机端口和 bearer token。
- 网络：只允许 `127.0.0.1` 和 `localhost`。
- 数据：完整页面 URL、页面标题、网站图标信息和 `incognito: false`；Chromium 还发送本机技术字段，Firefox 只在可选同意后发送这些字段。
- 完整 URL 的 query 可能包含搜索词或其他用户输入，因此三平台数据声明必须披露 browsing activity / web history 与 search terms。
- 不处理：正文、表单值、密码、Cookie、截图、剪贴板、下载历史和浏览器历史数据库。
- 私密窗口：在 favicon 解析和 payload 构造之前跳过。
- 无账号、云同步、广告、分析、远程代码、付费功能或第三方数据接收方。

共用公开隐私政策 URL：

```text
https://github.com/Ceceliaee/patina-web-sync/blob/main/PRIVACY.md
```

支持 URL：

```text
https://github.com/Ceceliaee/patina-web-sync/issues
```

## 多语言规则

Chromium 包必须包含 `default_locale: "en"` 和 `_locales/{zh_CN,en,ru,es}/messages.json` 四份翻译。manifest name / description 使用 `__MSG_...__`。浏览器管理页跟随浏览器语言，扩展内语言由设置页单独选择。商店详情页按各后台实际填写的语言验收。

Firefox 包也携带相同 manifest locale；AMO 商店页翻译仍需在 AMO 后台单独填写。包内 locale 不会自动替代 AMO listing 翻译。

## Firefox 数据同意

Firefox 142+ 的 manifest 必须保持：

- required：`authenticationInfo`、`browsingActivity`、`searchTerms`、`websiteContent`。
- optional：`technicalAndInteraction`。
- `technicalAndInteraction` 不得进入 required。
- 用户拒绝 optional 后，核心网站同步必须继续工作，payload 必须省略 browser client id、browser kind 和 extension version。
- Gecko ID 必须保持 `web-sync@patina.local`。

Firefox Desktop 140 已支持内置同意，但 Firefox Android 到 142 才支持。当前包采用保守的 142 最低版本，使 AMO compatibility validator 在未声明 Android target 时也保持无警告，并避免维护重复的旧版自定义同意 UI。

## Chrome Web Store

提交前：

1. 生成并上传 `dist/extensions/chromium/patina-chromium-extension-vX.Y.Z.zip`。
2. 确认 zip 根目录直接包含 `manifest.json`。
3. 从 `STORE_LISTING.md` 填写英语和简体中文 listing；公开描述不得引用其他浏览器。
4. 上传 `store-assets/chrome-web-store/` 中明确列出的 icon、截图和 small promo tile。
5. 在 Privacy practices 填写单一用途、每项权限理由、数据类别、No remote code 和共用隐私政策 URL。
6. 分类选择当前最接近时间追踪与生产力工作流的 `工作流程与规划`（`Workflow & Planning`）。
7. 首次提交选择 Free、Public、all regions；本次提交启用了审核通过后自动发布。
8. 如果 validator 提到权限、隐私、远程代码或 package 根目录，停止提交并修复，不接受带警告发布。

## Firefox AMO

公开上架流程：

1. 选择 `On this site`，作为 listed add-on。
2. 上传 `dist/extensions/firefox/patina-firefox-extension-vX.Y.Z.zip` 让 AMO validator 检查。
3. 确认上传版本严格高于 AMO 对稳定 Gecko ID 已接受的最高版本。
4. 填写英语与简体中文 summary / description、MIT、No experimental、No payment，以及共用隐私政策和审核说明。分类优先选 `Productivity`；若 AMO 当前分类列表没有该项，则选择 `No suitable category` 并记录实际选择。
5. 确认 Firefox 142+ built-in consent 显示 required / optional 数据类型。
6. 当前源码不压缩、不混淆、不 bundle。AMO 要求源码时，提供语言源、共享界面、生成和打包脚本、版本锁文件及对应目标源码。在源码根目录依次运行 `npm ci`、`npm run i18n:generate`、`npm run check:i18n`、`npm run check:parity`、`npm run extension:firefox:package`。不要提供密钥、依赖目录或本地发布产物。

本仓库的 `extension:firefox:sign` 只用于明确的 unlisted 测试，不能代替 AMO listed submission，也不能用于生成正式 GitHub Release 附件。

## Microsoft Edge Add-ons

1. 默认上传已经通过检查的 Chromium-family zip；只有 Edge validator 提出稳定差异时才建立 Edge 专属 target。
2. 从 `STORE_LISTING.md` 填写英语与简体中文 listing；每种语言的详细描述需保持 250–10,000 字符。
3. 上传 `store-assets/edge-add-ons/extension-logo-300.png` 和 `store-assets/edge-add-ons/small-promo-tile.png`，并分别应用到英语和简体中文 listing。
4. 首发截图保持省略，只要后台仍将其标记为可选。未来若上传，必须在 Edge 中捕获，不得用 Chrome 浏览器外观冒充。
5. Privacy 如实选择会访问 / 传输信息，逐项填写权限理由、数据用途、No remote code、共用政策 URL、项目 URL 和支持入口。
6. 账号国家/地区不自动决定扩展 availability；市场与公开范围需在提交时单独确认。

## 自动验证与包审计

提交前运行：

```bash
npm run check
npm run release:check
```

检查生成包：

- zip 根目录直接包含 `manifest.json`，没有版本命名的额外父目录。
- 只包含构建脚本 allowlist 中的扩展文件。
- 包含英语和简体中文 `_locales`。
- 不包含 `.secrets`、`node_modules`、`dist`、source screenshots 或其他发布产物。
- 没有远程 host permission、content scripts、远程代码或未声明权限。
- `npm run check:store-assets` 验证平台图片尺寸、数量和文档路径。

## 上传后的证据

每个平台真实上传后记录：上传版本、package hash、validator 结果、listing locale、privacy 选择、素材集合、提交时间和当前状态。后台截图可作为一次性证据，但稳定规则应回写本文或其他长期文档，不能只存在截图中。

### 版本化提交记录

版本日期、包哈希、提交标识与最终审核结果放在 `docs/store-releases/<version>.md`，不在本长期流程文档中重复维护。

- [`0.2.1` 商店版本记录](./store-releases/0.2.1.md)
- [`0.2.0` 商店版本记录](./store-releases/0.2.0.md)：首个三商店公开版本。
