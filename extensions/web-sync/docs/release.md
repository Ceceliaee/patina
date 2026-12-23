# Patina Web Sync 打包与发布

扩展与[桌面发布](../../../docs/release.md)各自选版本、构建和分发。桌面不携带扩展附件，扩展不抢占桌面 Latest。本文命令在 `extensions/web-sync/` 执行。验证通过后，上传、提交审核、选择公开范围、签名、推标签和发布仍须分别取得相应授权。推送扩展标签会自动发布，须在推送前确认授权覆盖这一结果。

## 版本与发布说明

1. 选取纯数字 `X.Y.Z` 或 `X.Y.Z.N`。下文的 `X.Y.Z` 也可替换成四段版本。先查本地标签、GitHub Release、Chrome Web Store 及 Edge Partner Center 的草稿和上传记录。在 AMO Developer Hub 查稳定 ID `web-sync@patina.local` 已接受、上传或签名的最高版本。listed 与 unlisted 共用版本历史，目标必须更高。任一平台已占用时，先统一前进版本。Firefox 最低版本或数据类别变化后也须前进版本并重新验证。
2. 运行 `pnpm run check:versions` 核对 [package.json](../package.json)、[Chromium](../src/chromium/manifest.json) 和 [Firefox](../src/firefox/manifest.json) 的扩展版本。`pnpm-lock.yaml` 负责锁定依赖，扩展版本不从锁文件读取。扩展保留 `private: true`，除非明确决定发布 npm 包。
3. [扩展更新日志](../CHANGELOG.md)只写相对上一公开版本的最终变化。摘要与条目用中文，技术名词可保留原文。按需使用 `Added`、`Changed`、`Fixed`、`Removed` 和 `Internal`，内部事项只保留影响验证、签名、打包或发布判断的结果。省去个人配置、文档整理、中间尝试和提交清单。若因浏览器紧急情况单独交付某一目标，先记录原因，完整扩展发布仍须满足三店条件。
4. 候选与准备中的条目留在 `[Unreleased]`。有实际发布依据后，移到 `## [X.Y.Z] - YYYY-MM-DD` 下，正文以 `Release:` 摘要开头，无需桌面的 `App note:`。明确日期依据，不把商店首次公开与 GitHub 补发混为同一天。[发布说明脚本](../scripts/write-release-notes.ts)正式运行只读取指定版本节。本地 `release:notes:candidate` 可用未发布区预览。

## 候选验证

先按[开发与验证](development.md)准备环境，固定候选的构建输入。检查[协议变更顺序](../../../docs/web-sync-protocol.md#变更策略)。涉及新接收行为时，先确认含兼容修复的桌面版本已公开且保留旧客户端支持，用该版本验证网页同步、匿名记录、来源匹配与停止截止。仅有当前分支源码或能解析停止请求时不得宣称兼容。记录最低实测版本与安装来源，再核对审核材料。

```bash
pnpm install --frozen-lockfile
pnpm run check
pnpm run check:i18n:release
pnpm run release:check
pnpm audit --prod --audit-level high
pnpm audit
```

- [候选检查](../scripts/release-check.ts)无需签名。指定版本可用 `pnpm run release:check X.Y.Z`。
- `check:i18n:release` 按[审校规则](../scripts/i18n/review-policy.ts)逐语言核对内容哈希、日期格式、审校者字段和状态。待审、哈希过期或仅审查实现均无法通过。记录须为 `approved`，类型为 `copy-review` 或 `maintainer-copy-review`。
- 按[独立文案审校要求](development.md#界面与本地化)核对候选记录。保留实际审校者、语言和页面范围、对应内容哈希、审校结论及可复查的证据，例如脱敏的逐页核对记录与修订结果。允许独立的 Codex 审校。[自动检查](../scripts/i18n/self-test.ts)无法证明审校独立性或实际覆盖范围。证据不足时补审，内容变化后重新审校。
- 每次依赖变化和候选发布都要分别审计生产依赖与完整依赖树，记录范围、退出码和结果。审计服务不可用时记为未验证。生产依赖出现 high 或 critical 阻止发布。即使没有生产依赖，仍须核查开发工具告警、最新直接依赖、上游修复、输入和产物范围。禁止强制更新、破坏性降级或扩大运行时风险来消除告警。
- 通过[内容核对](../scripts/check-parity.ts)和[重建比对](../scripts/check-package-determinism.ts)后，Chrome 与 Edge 提交同一份 Chromium ZIP。Firefox 提交独立的未签名 ZIP。
- 固定源码提交、工具链、文件清单、大小和 SHA-256。干净重建后比较结果，用同一组包在三种浏览器和四种语言下完成[审核步骤](reviewer-guide.md)，覆盖 Firefox 授权和拒绝两种情况。内容变化须重新验证。不得在审核期间用同版本替换上传内容。

在 `main` 推送触发的 [Verify](../../../.github/workflows/verify.yml) 中核对浏览器检查和跨平台打包结果。`Compare packages` 比较 Windows 与 Linux 在同一提交上生成的文件和 ZIP。推送发布标签前，确认该提交满足[扩展发布门槛](../../../docs/release.md#发布前的最低验证门槛)。重试时重新运行整个 Verify。

单独排查打包差异时，在 `main` 手动运行 Verify，选择 `mode=packages`，留空 `pr_number`。两个平台都打包成功后，查看 `Compare packages` 的比对结果。手动运行不能作为发布依据。

## 提交三家商店

核对[商店字段表](../STORE_LISTING.md)、[隐私政策](../PRIVACY.md)、[审核指南](reviewer-guide.md)、[素材索引](../store-assets/README.md)、manifest、实际请求和可公开访问的链接。后台字段名可以转换，披露含义须一致。上传前运行 `pnpm run check:store-assets`。仅选用对应商店成品，不直接上传 `source/` 原图或历史图。

- 三店均披露本机鉴权、浏览活动、查询中的搜索词、网页内容和适用的技术数据。保留完整 URL、私密页过滤、无页面信息的停止通知和来源限制。说明单一用途、各权限理由、无远程代码，以及扩展仅向本机 Patina 发送同步请求。Firefox 提交时，按[商店字段表](../STORE_LISTING.md#firefox-amo-fields)说明桌面端取图时的代理与直连条件、代理例外或失败时跳过下载、浏览器内代理的识别限制，以及系统 DNS、代理和原网站分别可见的信息。
- 四语扩展包、浏览器管理页、扩展内语言与商店详情页分别核验。现有商店字段提供英语和简体中文，按各后台逐项填写。公开描述只说明当前构建。搜索 `Chrome`、`Edge`、`Firefox`、`Safari` 和商店名称，除平台明确要求提及当前目标外，移除匹配项。审核员备注和内部地址只使用当前平台术语。
- 各店分别确认价格、分类、市场、公开范围和自动发布选择，不继承首发决定。若权限、隐私、远程代码、包根目录或验证器出现错误或警告，先停止提交并处理。

| 平台 | 操作与区别 |
| --- | --- |
| Chrome Web Store | 提交 Chromium ZIP。按[Chrome 字段](../STORE_LISTING.md#chrome-web-store-fields)核对 Workflow & Planning、Privacy practices、图标、英文设置页截图与 small promo tile |
| Firefox AMO | 选择 `On this site`，上传未签名 Firefox ZIP 进行 listed 校验。检查 Firefox 142+ [数据同意](development.md#浏览器权限)、双语摘要和描述、MIT、非实验、免费、图标与英文设置页截图。优先选 Productivity，若无合适分类可选 `No suitable category` 并记录选择 |
| Microsoft Edge Add-ons | 只在验证器要求稳定差异时才另设目标。详细描述每种语言 250–10,000 字符。按[Edge 字段](../STORE_LISTING.md#microsoft-edge-add-ons-fields)逐语言确认图标和宣传图。截图可选时省略，需要时必须在 Edge 实拍。声明访问和传输数据，单独确认市场，不能从账号地区推断 |

仅在明确授权的 unlisted 测试中才可用 `pnpm run extension:firefox:sign`。先检查版本严格前进，再用进程环境提供 `WEB_EXT_API_KEY` 和 `WEB_EXT_API_SECRET`。输出的 `dist/extensions/firefox/patina-firefox-extension-vX.Y.Z.xpi` 只供该次测试。普通验证、listed 提交、正式附件均禁止运行此命令。

真实提交后按平台在 `docs/store-releases/<version>.md` 记录版本、包哈希、提交标识、验证结果、实际语言、隐私选项、素材、时间、审核结果、公开链接和最后核验日期。截图只作辅助证据。不要把可变状态写入可复用字段或本流程。

### 复建 Firefox 审核包

扩展用 Node 的 `stripTypeScriptTypes` 从浏览器 TypeScript 源码生成 JavaScript。[构建脚本](../scripts/runtime.ts)依次拼接对应浏览器的 `background.ts`、`shared/favicon.ts` 和 `shared/background-worker.ts`，生成 `background.js`。其他脚本分别输出，界面和语言文件由脚本生成。代码不压缩、不混淆。

AMO 审核源码包应与候选版本一致，根目录对应 `extensions/web-sync/`。收录 `.node-version`、`package.json`、`pnpm-lock.yaml`、`pnpm-workspace.yaml`、`tsconfig.json`、`src/tsconfig.json`、`LICENSE`、`locales/`、`src/`、`scripts/` 和独立构建说明，排除凭据、个人配置、依赖目录和本地产物。

随包写明操作系统、[清单](../package.json)中锁定的 Node 和 pnpm 版本、[安装方法](development.md#准备工具链)、复建步骤与输出路径。解压到空目录，在含 `package.json` 的目录执行下列命令。复建无需父仓、工作流或凭据。完整的 `pnpm run check` 还会读取主仓文件。

```bash
pnpm install --frozen-lockfile
pnpm run check:types
pnpm run i18n:generate
pnpm run check:i18n
pnpm run check:parity
pnpm run extension:firefox:package
```

核对 `dist/extensions/firefox/patina-firefox-extension-vX.Y.Z.zip` 与同版本未签名候选 ZIP 的 SHA-256 和包内生成文件。字节不一致时先查明输入、工具链和打包差异。

## 发布扩展附件

**同一版本在三店全部审核通过并公开、维护者确认且授权齐备后，才可推送扩展标签。** 复核标签提交包含正式版本说明且所有构建输入与已验证候选一致。标签使用 `web-sync-vX.Y.Z` 或 `web-sync-vX.Y.Z.N`，标题为 `Patina Web Sync vX.Y.Z`，四段版本也保留末段。桌面 `vX.Y.Z` 标签禁止复用。

[发布工作流](../../../.github/workflows/extension-release.yml)从标签生成 Chromium ZIP，确保 ZIP 根目录直接包含 `manifest.json`。Firefox 附件取用 AMO 上同版本已公开的 listed XPI，并[比对运行文件](../scripts/release/verify-firefox.ts)。保留签名原件。发现来源、哈希或内容不一致时停止，不能重签、重打或覆盖同名文件。

重跑时固定候选与 AMO 文件，按[草稿和公开版本的恢复规则](../scripts/release/github-release.ts)复核远端。[附件](../scripts/release-assets.ts)、校验和与来源证明均须验收，并确认桌面 Latest 未变。保留三家商店的公开结果、维护者确认和接收端兼容证据。两端可以不同日发布。

## 历史证据

- 独立扩展从 `0.1.1` 起统一两个浏览器目标的版本。合仓前标签保留在[原扩展仓库](https://github.com/Ceceliaee/patina-web-sync/releases)。查旧版本时用原仓库链接和提交号，主仓同名标签属于桌面。
- [首个三店版本 0.2.0](./store-releases/0.2.0.md)分别列出 Chromium 上传 ZIP、Firefox 上传 ZIP 和 AMO 公开 XPI。前两个哈希可与[商店素材执行记录](../../../docs/archive/web-sync/three-store-shared-listing-materials-execution-record-2026-07-10.md)第 3.3 节逐一核对。第 4 节说明为何舍弃只保留来源地址的旧包。
- [0.2.1 公开包及补发核验](./store-releases/0.2.1.md)从 Chrome、Edge 的分发 CRX 和 AMO 的 XPI 追到[运行内容基线](https://github.com/Ceceliaee/patina-web-sync/commit/3f765cfe276dc8fa44fce672931e2a336feb5c10)、[补发提交](https://github.com/Ceceliaee/patina-web-sync/commit/818db4ca751587650966423e88de8dfc91e57364)和[原仓库发布页](https://github.com/Ceceliaee/patina-web-sync/releases/tag/v0.2.1)。原上传 ZIP 哈希未找回。不能用 CRX 或补发重建 ZIP 的哈希替代。原工作流和证明仍按当时仓库、标签与路径查验。
