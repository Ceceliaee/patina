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

- [日常 CI](../../../.github/workflows/verify.yml)使用扩展自己的工具链。`pnpm run check` 包含工具和浏览器脚本的严格类型检查。[本地发布检查](../scripts/release-check.ts)依次验证版本、完整检查、候选说明、两目标打包及可重复性，不调用 AMO 签名。指定版本时直接在脚本名后传参，如 `pnpm run release:check X.Y.Z`。
- 每次依赖变化和候选发布都要分别审计生产依赖与完整依赖树，记录范围、退出码和结果。审计服务不可用时记为未验证。生产依赖出现 high 或 critical 阻止发布。即使没有生产依赖，仍须核查开发工具告警、最新直接依赖、上游修复、输入和产物范围。禁止强制更新、破坏性降级或扩大运行时风险来消除告警。
- 使用 `pnpm run extension:chromium:package` 生成 `dist/extensions/chromium/patina-chromium-extension-vX.Y.Z.zip`，Chrome 与 Edge 使用同一文件与哈希。`pnpm run extension:firefox:package` 生成 `dist/extensions/firefox/patina-firefox-extension-vX.Y.Z.zip`，供开发、临时调试和 AMO listed 提交。两个 ZIP 根目录必须直接包含 `manifest.json`。
- 逐项核对[Chromium](../scripts/chromium-extension.ts)和[Firefox](../scripts/firefox-extension.ts)的文件白名单、图标、后台、权限、CSP 和内容。对照[语言源](../locales/registry.ts)独立核验四语目录 `_locales/{zh_CN,en,ru,es}/messages.json` 的路径与内容、共享目录生成结果、`default_locale: "en"` 和 `__MSG_...__` 字段。缺失、额外或漂移文件均阻止发布。禁止夹带源码父目录、密钥、依赖、截图、其他包或远程代码。
- 固定源码提交、工具链、文件清单、大小和 SHA-256。干净重建后比较结果，用同一组包在三种浏览器和四种语言下完成[审核步骤](reviewer-guide.md)，覆盖 Firefox 授权和拒绝两种情况。内容变化须重新验证。不得在审核期间用同版本替换上传内容。

[双平台打包检查](../../../.github/workflows/web-sync-packages.yml)在主分支有相关变更时运行，也可在主分支手动执行。此作业不安装项目依赖，类型检查由日常 CI 执行。Windows 与 Linux 使用同一提交，各自重复打包，再比对两个目标的生成文件、两个 ZIP 和包内各项的 SHA-256。生成清单与归档文件名均以 `/` 分隔，按 UTF-16 码元排序。[可重复性检查](../scripts/check-package-determinism.ts)另设三种语言环境打包，并独立核对条目顺序，避免系统忽略语言变量时漏检。仅保留校验清单 7 天。重试时重新运行全部作业，避免混用不同轮次的清单。

## 提交三家商店

核对[商店字段表](../STORE_LISTING.md)、[隐私政策](../PRIVACY.md)、[审核指南](reviewer-guide.md)、[素材索引](../store-assets/README.md)、manifest、实际请求和可公开访问的链接。后台字段名可以转换，披露含义须一致。上传前运行 `pnpm run check:store-assets`。仅选用对应商店成品，不直接上传 `source/` 原图或历史图。

- 三店均披露本机鉴权、浏览活动、查询中的搜索词、网页内容和适用的技术数据。保留完整 URL、私密页过滤、无页面信息的停止通知和来源限制。说明单一用途、各权限理由、无远程代码和无第三方接收。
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

扩展用 Node 的 `stripTypeScriptTypes` 从浏览器 TypeScript 源码生成 JavaScript，并用自定义脚本生成界面和语言文件。产物不压缩、不混淆、不合并成单一脚本。AMO 审核源码包应与候选版本一致，根目录对应 `extensions/web-sync/`。收录 `.node-version`、`package.json`、`pnpm-lock.yaml`、`pnpm-workspace.yaml`、`tsconfig.json`、`src/tsconfig.json`、`LICENSE`、`locales/`、`src/`、`scripts/` 和独立构建说明，排除凭据、个人配置、依赖目录和本地产物。

把操作系统、工具版本、[安装方法](development.md#准备工具链)、以下步骤和输出路径写入随包说明。解压到空目录，用 Node.js 24.23.0 和 pnpm 12.15.0 在含 `package.json` 的目录执行。复建无需父仓、工作流或私有凭据。`pnpm run check` 还会读取主仓文件，留给完整检出环境验证。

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

1. [自动发布工作流](../../../.github/workflows/web-sync-release.yml)仅由扩展标签推送触发，无手动入口和 AMO 签名凭据。核对标签提交、版本、完整检查、四语审核与正式说明，再从已验证源码生成 Chromium ZIP。
2. 通过 AMO 公开版本 API 取得下载地址和 SHA-256。必须为同版本 `listed`、文件状态 `public`。核验下载哈希后，[逐文件比对](../scripts/release/verify-firefox.ts)原始 XPI 与同标签重建的未签名 Firefox ZIP。只排除已核实的五个非空签名元数据文件。manifest 版本、Gecko ID 和完整 JSON 内容必须一致，其余运行文件逐字节一致。拒绝重复路径、缺失或多出的文件、未经确认的签名结构和任何运行内容差异。失败时在生成来源证明和写入 Release 前停止。保留原 XPI，不重新签名或打包。
3. [附件验证](../scripts/release-assets.ts)只接受 `patina-chromium-extension-vX.Y.Z.zip`、`patina-firefox-extension-vX.Y.Z.xpi` 和覆盖两者的 `SHA256SUMS`。禁止混入未签名 Firefox ZIP、unlisted XPI 或桌面更新文件。两个二进制都须生成并验证 GitHub Artifact Attestation，绑定源码提交、标签和发布工作流。
4. [发布预检与恢复](../scripts/release/github-release.ts)对照远端标签、草稿和已公开版本。用 `gh release view <tag> --json assets` 获取已有附件，不能只查已发布标签端点。查询失败、数据歧义和意外文件均停止。已有同名同哈希附件直接复用，只补缺失且已验证的文件。同名异哈希立即失败，禁止覆盖、删除再传或更换候选。通过预检后才可更新说明。
5. 发布前后核对桌面 Latest 的稳定标签、安装包集合和 `latest.json` 指向。创建、编辑或公开草稿均使用 `--latest=false`。重新下载远端附件，核对名称、数量、大小、哈希、版本和 Gecko ID。新草稿回读通过后再公开并复核公开状态。重跑沿用同一候选和 AMO 文件。

完成签收须能同时证明候选身份、三店同版本公开、维护者确认、正确的标签提交和标题、完整公开附件、AMO 来源、校验和与来源证明、远端回读、桌面 Latest 未变及必要的接收端兼容。两端无需同日发布。

## 历史证据

- 独立扩展从 `0.1.1` 起统一两个浏览器目标的版本。合仓前标签保留在原仓库。查旧版本时用原仓库链接和提交号，主仓同名标签属于桌面。
- [首个三店版本 0.2.0](./store-releases/0.2.0.md)分别列出 Chromium 上传 ZIP、Firefox 上传 ZIP 和 AMO 公开 XPI。前两个哈希可与[商店素材执行记录](../../../docs/archive/web-sync/three-store-shared-listing-materials-execution-record-2026-07-10.md)第 3.3 节逐一核对。第 4 节说明为何舍弃只保留来源地址的旧包。
- [0.2.1 公开包及补发核验](./store-releases/0.2.1.md)从 Chrome、Edge 的分发 CRX 和 AMO 的 XPI 追到[运行内容基线](https://github.com/Ceceliaee/patina-web-sync/commit/3f765cfe276dc8fa44fce672931e2a336feb5c10)、[补发提交](https://github.com/Ceceliaee/patina-web-sync/commit/818db4ca751587650966423e88de8dfc91e57364)和[原仓库发布页](https://github.com/Ceceliaee/patina-web-sync/releases/tag/v0.2.1)。原上传 ZIP 哈希未找回。不能用 CRX 或补发重建 ZIP 的哈希替代。原工作流和证明仍按当时仓库、标签与路径查验。
