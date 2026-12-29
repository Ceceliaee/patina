# 版本与发布

从[完整发布范围](#发布对比基线)选择版本，按[本机限制](quality.md#验证范围)准备候选。桌面程序、[Web Sync](#patina-web-sync-发布签收) 和[官方插件](#官方插件独立发布)独立发布。

## 默认发布流程

1. 核实上次正式发布后的全部变化。同步版本，完成中英文说明并验证受影响的行为。
2. 推送前确认目标和授权。确认 `main` 上同一提交符合[桌面发布门槛](#发布前的最低验证门槛)。推送版本标签会触发公开发布，事先分别取得标签和发布授权。
3. [发布工作流](../.github/workflows/desktop-release.yml)从可信主线核验候选，用标签对应的提交构建、验签并发布。GitHub 发布成功后才同步镜像。
4. 标签已存在且尚无 Release 时只能按原标签补跑。若需要修改源码，使用新版本。

目标标签包含 `desktop-release.yml` 时，用 `gh workflow run desktop-release.yml --ref v<version> -f version=<version>` 补跑。历史标签若只包含 `release.yml` 或 `prepare-release.yml`，先核对原工作流和原验证记录。仍可重试时用 `gh run rerun <run-id> --failed` 重跑原发布的失败任务。缺少所需验证时停止发布。[GitHub 运行重试说明](https://docs.github.com/en/actions/how-tos/manage-workflow-runs/re-run-workflows-and-jobs)

## 稳定发布线

[工作区清单](../Cargo.toml)持有产品版本。[版本工具](../tools/xtask/src/release/version.rs)核对继承关系与锁文件。桌面标签加 `v` 前缀。默认使用稳定 SemVer，只有明确要求测试版、候选版或灰度验证时才用 `beta.1` 或 `rc.1` 等可辨认的预发布后缀。跨主版本升级在发布说明中交代兼容范围和迁移方法。

## 版本升级策略

### 稳定版本的兼容承诺

纯向后兼容的修复用 PATCH。兼容的新功能用 MINOR。不兼容的数据变化、移除用户依赖的核心行为、改变已承诺的安装更新或恢复语义，以及必须手动迁移才能继续使用的变化，都用 MAJOR。

## 已发布版本的不可变规则

标签创建即冻结源码引用，禁止改指、强推或删除重建。桌面版在 GitHub Release 公开后才算正式发布，后到的修复进入新版本。仅当标签与 Release 均不存在时，才可原版本修改交付内容。

### 旧备份读取器的丢弃窗口

普通开库、启动时执行待搬迁和恢复候选库，都须在修改资料前核对迁移版本。资料迁移版本高于当前程序时保留原库及位置指针，用匹配的新版打开，或在独立资料目录恢复升级前的备份。受支持的历史迁移及已确认的 Windows 换行校验值继续走原升级路径。

SQLite 快照的 ZIP 格式沿用原契约。紧凑数据库超过 512 MiB 时，恢复端也需要支持[新的容量上限](architecture.md#备份与恢复)。为容量较小的旧读取器保留升级前可恢复的备份。

v1.8.5 于 2026-07-20 首次发布 SQLite 快照，旧结构化备份读取器的 90 天迁移窗口于 2026-10-18 结束。现行实现已移除旧读取器。恢复界面按结果区分覆盖与合并。

持有旧结构化备份的用户应保留原文件，并通过仍含读取器的 [v1.9.10](https://github.com/Ceceliaee/patina/releases/tag/v1.9.10) 转换：

1. 在独立 Windows 用户或虚拟机中运行该版本，确认是空白数据目录；不要让旧程序打开当前生产数据库。
2. 恢复旧备份的副本，核对记录、设置和旧格式原本支持的数据。
3. 立即创建新的 SQLite 数据快照备份，保留旧文件和新文件。
4. 回到当前版本预览新快照，核对统计后选择覆盖或合并。预览失败时停止操作并保留两份文件；覆盖前先备份当前数据。

此路径转换的是备份副本，不是安装降级或数据库原地降级。源文件损坏或包含旧版本无法表达的数据时，转换不能补回缺失事实。

---

### 存储位置配置的升级边界

当前版本通过[资料目录内的定位文件](../crates/storage/src/location.rs)读写 `database-location.json`。以下导入与退出条件仅适用于将来改用注册表存储位置配置的情况。

首次交付注册表存储配置时，发布说明必须告知旧定位文件自动转存、数据本身不搬动及配置异常的恢复方式。届时旧 JSON 格式只由首次导入入口读取，新运行时不双写、不回退。

维护者在每次拟删除该导入器的发布中核对仍支持的直接升级来源。只要未迁移版本仍可直接更新到候选版本，就保留窄导入入口；删除前必须明确并验证替代升级路径、完成用户提醒和失败恢复验证。不能套用旧备份的 90 天窗口，也不能用客户端日期自动拒绝导入。卸载或安装旧版不构成本机路径配置的自动回滚方案。

WebDAV 凭据引用的升级与恢复另遵循[凭据与跨资源保存](architecture.md#webdav-凭据与跨资源保存)。首次交付该协议的发布说明须说明旧配置在首次保存时转换、备份恢复后的密码配置要求，以及旧程序无法读取新凭据引用的降级限制。只要无引用的旧配置仍属于支持中的直接升级来源，就保留窄凭据读取入口，删除前验证替代升级路径。不能把安装旧版当成跨资源保存协议的回滚操作。

安装验收须覆盖旧正式版自定义目录升级、后续更新保留路径、普通用户权限以及发行架构。源代码或测试 profile 的验证不能代替正式安装/updater 证据；缺少这些证据时不得宣称该发布的升级验收完成。

## `CHANGELOG.md` 规则

[更新日志](../CHANGELOG.md)是发布正文来源。结构、日期、必填摘要、可见分类与条数上限由[发布解析器](../tools/xtask/src/release/changelog.rs)校验。

### `Release:` 与 `App note:`

摘要用用户熟悉的词依次概括新增、改变、修复和去除，跳过空类别。新稿的 `Release:` 和 `App note:` 默认用同一段中文，`App note en:` 传达相同事实。已发布版本保留原文。

摘要随版本发布，单改正文无需生成翻译资源。承载更新说明的标题、按钮与辅助名称遵循[本地化](localization.md)。解析或展示变化另按实际风险验证。

### 分类规则

每条说明一个可感知的结果。新增能力归 Added，行为或默认值变化归 Changed，上一发布版本确有的问题归 Fixed，真正移除的能力归 Removed。正式版本略去空组。Internal 只保留解释稳定性、性能或验收边界所需的内容。

写入 Unreleased 时逐条核实对应 Issue 和 PR。整条适用时在句末另写 `Refs #1`，只限定其中一句时用 `(Refs #1)`。发布前重新核对关联。

### 发布对比基线

以最近已发布的桌面标签为基准，排除 `web-sync-v*` 和 `plugin-*-v*`。检查 `git log <基准>..HEAD`、`git diff --stat <基准>..HEAD`、关键差异和未提交的发布准备内容。合入扩展历史时用 `--first-parent` 区分主线和导入历史。只记录最终交付的变化，排除中途回退和仅在开发中出现的问题。

开发时在 Unreleased 累积变化，允许摘要待定。发布前整理为带版本和日期的正式节，完成摘要并重建空的 Unreleased。

## GitHub Release 规则

[正文生成器](../tools/xtask/src/release/changelog.rs)把总括语整段加粗，展开面向用户的分类并附两个架构的下载入口。Internal 不公开。预览正文时核对摘要是否能独立读懂，确认安装和升级注意事项没有遗漏。

### 应用内更新说明

应用内更新提示默认使用对应版本节的 `App note:` 或 `App note en:`，而不是完整 release 正文；简体中文使用中文字段，其他界面语言优先使用英文，旧版本缺少英文时再回退到中文。

### 附件命名

[打包和资产验证](../tools/xtask/src/release/)负责安装包名称、双架构清单、最终公开文件的摘要和签名匹配。[发布工作流](../.github/workflows/desktop-release.yml)只发布两个签名 NSIS 安装包、`SHA256SUMS.txt` 和 `latest.json`。

校验和用于核对文件字节。Artifact Attestation 关联仓库、源码和工作流。客户端用 Minisign 验证更新包与目标版本、架构的绑定。三者均不表示 Windows Authenticode 签名。ARM64 以原生 CI 和资产验证为门槛，实机未验证的行为应明确保留。

<a id="patina-web-sync-跨仓签收契约"></a>

#### Patina Web Sync 发布签收

扩展商店和下载入口保持独立，保留旧客户端下载路径。协议变化先发布兼容的桌面接收端，再用同一扩展候选联调。普通扩展发布不得依赖未公开的桌面行为。

按[扩展发布与签收](../extensions/web-sync/docs/release.md#发布扩展附件)核实候选提交、三店同版本公开、维护者确认、AMO 来源、附件、证明与远端回读。扩展发布必须保留桌面 Latest 及其更新清单。扩展验收不属于桌面安装包的发布步骤。

#### 官方插件独立发布

官方插件安装包只发布到 Cloudflare R2 标准存储。GitHub 仓库的[官方插件目录](../plugins/official)只保留源码、构建配置、锁文件、插件清单和语言资源。不要提交 `plugin.wasm`、`signature.json` 或 ZIP。GitHub Actions 在发布时生成安装包，直接上传到 R2，随后清理临时 ZIP 和 Wasm。工作流不上传 Actions 构件，也不创建插件 Release。

发布以 R2 的 `plugins/catalog.json` 为准。市场卡片可能来自内置清单或缓存，只有[联网核对在架版本](architecture.md#安装与授权)后才能开始线上安装。若有旧版，发布前保留一份已安装该版本的独立测试资料，供升级验收使用。

**首次启用**

维护者将原发布者现有的 Ed25519 PKCS#8 私钥按标准 Base64 编码，保存为仓库的 Actions 机密 `PATINA_PLUGIN_SIGNING_KEY`。不要打印密钥或将它写进仓库、命令行参数或日志。[签名工具](../crates/plugin-host/src/bin/pack-tool.rs)在签名前核对[官方公钥](../crates/plugin-host/src/official.rs)。机密缺失、格式错误或公钥不匹配都会停止发布，工具不会生成替代密钥。

1. 核对仓库机密 `R2_ACCOUNT_ID`、`R2_BUCKET`、`R2_ACCESS_KEY_ID` 和 `R2_SECRET_ACCESS_KEY`。将 `downloads.ceceliaee.com` 绑定到 `patina-releases` 桶。插件检查和发布回读共用[插件下载地址](../plugins/origin.txt)。
2. 确认该桶的 `plugins/` 下没有发布历史。如已有目录，请跳过初始化。如曾发布过但目录丢失，先恢复最近一次有效目录，避免丢失下架记录。
3. 取得授权后，在 `main` 上手动运行 [Plugin Release](../.github/workflows/plugin-release.yml)，选择 `initialize`，留空 `release_tag`。工作流创建修订号为 1 的空目录，不覆盖已有目录。核对[公开目录](https://downloads.ceceliaee.com/plugins/catalog.json)，用已安装插件的测试配置在「插件 → 插件管理」选择「检查更新」，确认检查成功。每款插件需单独发布后才会在目录中列出。

**发布一个版本**

1. 在[官方插件工作区](../plugins/official/Cargo.toml)维护 `plugins/official/<slug>/`。每个插件只占一个目录，包名为 `patina-<slug>`，ID 为 `patina.<slug>`，后缀遵循[路径规则](../crates/plugin-host/src/official.rs)。修改源码或译文时，在该插件的 `Cargo.toml` 和 `manifest.json` 同步递增稳定版本号，并更新[锁文件](../plugins/official/Cargo.lock)。在[插件译文](localization.md#插件翻译)中填写对应版本的更新说明。
2. 在仓库根目录用 Node.js 24.24.0 或更高版本执行 `node plugins/catalog.ts --write`，把[候选清单](../plugins/catalog.json)与插件一起合入 `main`，确认同一提交符合[插件发布门槛](#发布前的最低验证门槛)。候选清单仅供发布校验，客户端不读取这份文件。
3. 推送前确认目标和范围，按[授权规则](../AGENTS.md#github-push-and-issue-rules)分别取得签名、打标签和发布授权。向已验证的 `main` 提交打上 `plugin-<slug>-vX.Y.Z` 标签。推送新标签即触发公开发布。
4. 工作流核对标签、提交和候选清单，在隔离容器中从标签对应的插件和 SDK 源码编译 Wasm。编译时不提供签名密钥或 R2 凭据。[校验编译产物和插件入口](../.github/scripts/plugin-release/compiled.ts)后，工作流用 `main` 的 `pack-tool --official` 自动签名、打包，再回读 ZIP 验签，逐项比对发布者、清单、语言资源和 Wasm。
5. 上传前工作流再次核对标签指向的提交、最新主分支清单和 ZIP 摘要。安装包写入 R2 的 `plugins/<slug>/<version>/patina.<slug>.zip`，同一路径禁止覆盖。[发布脚本](../.github/scripts/plugin-release/r2.ts)从公开地址回读 ZIP，下载失败或 SHA-256 不符时停止，保留原目录。通过后按上次读取的 ETag 写入目录，避免覆盖并发发布或下架记录，再回读公开目录。
6. 核对公开目录的修订号、插件版本和摘要，再按[市场指南](../plugins/README.zh-CN.md#安装与管理)联网验收。首次发布验证首装，有旧版时还要验证升级。
   - **首装**　使用全新测试资料，进入「插件 → 前往插件市场」。等目录刷新后，打开目标插件卡片，点击「安装」。核对发布者、来源、目标版本和全部所需权限。确认安装后检查已安装版本。
   - **升级**　使用已装官方旧版的测试资料，在「插件管理」点击「检查更新」。此时只刷新目录。在目标插件一行点击「更新」，核对新旧版本、[目标版本的更新说明与缺译回退](localization.md#插件翻译)和权限增减。权限不变时两组均应隐藏。点击「立即更新」后核对已安装版本、启用状态和原有数据。

**核验、下架和恢复**

手动操作均从 `main` 运行，只有 `withdraw` 需要填写 `release_tag`。

| 情况 | 处理方式 |
| --- | --- |
| 核对线上状态 | 选择 `verify`，只读检查当前目录和所有在架安装包。若 R2 无法访问，核对桶、访问密钥和公开地址，恢复后重试 |
| 签名密钥校验失败 | 由维护者核对机密配置和原发布者私钥备份。恢复正确的机密后重跑原任务，切勿修改客户端信任的公钥来绕过校验 |
| 发布中断或公开回读失败 | 目录回读失败时，写入可能已生效。先核对原标签、R2 对象和公开目录，排除故障后重跑原任务。已上传的同版本包只有内容一致才可复用。若摘要冲突，停止发布并排查原因，修复后使用新版本 |
| 已发版本需要下架 | 选择 `withdraw`，填写当前在架版本的完整标签。工作流移除该条目，将此版本及以下版本记入 `withdrawn`。核对公开目录，再检查客户端。下架保留历史 ZIP、已安装实例及用户数据。离线客户端要等下次成功同步才知道下架 |
| 已修复插件 | 用更高版本重新走发布流程。重跑旧任务无法恢复已下架版本 |

[Verify](../.github/workflows/verify.yml) 在涉及插件的候选提交上离线检查目录生成、[R2 发布、下架与核验](../.github/scripts/plugin-release)和[账户沙箱](../services/plugin-api/README.md)。本机可在仓库根目录用 Node.js 24.24.0 或更高版本运行这些检查，无需安装额外依赖。

```powershell
node plugins/catalog.ts
node --test --test-isolation=none plugins/*.test.ts
node --test --test-isolation=none .github/scripts/plugin-release/*.test.ts
node --test --test-isolation=none services/plugin-api/test/*.test.ts
```

### 更新源与镜像规则

GitHub Release 保留桌面版完整历史。桌面端优先读取 GitHub 的更新清单，获取或解析失败时再尝试[备用清单](https://downloads.ceceliaee.com/latest.json)。旧格式清单只能确认已安装同版或更高版本，不能用于提供原生安装。

安装包地址返回 HTTP 404 或 410 时，[更新服务](../crates/updater/src/service.rs)清除失效的下载项，按原顺序重新检查一次清单。当天重查时会跳过最近一次确认失效的地址。若没有其他可用来源，等清单提供新地址后选择「重新检查」，原地址次日才会重试。换用新地址或新版本时，先核对版本再选择下载和安装。该版本即使开启自动更新也会等待确认。断网、下载中断或验签失败不会触发这次换源。

[R2 同步](../tools/xtask/src/release/delivery.rs)只镜像桌面稳定版。发布工具从[桌面更新配置](../crates/updater/config.json)的第二个地址取得下载域名，用它生成两个架构的安装包链接。回读新包后再发布清单，确认清单后再清理旧镜像。不得回退版本或用内容不同的文件覆盖同版本资产。镜像失败不影响已公开的 Release。

公共开发地址停用后，内置该地址的旧版只能从 GitHub 更新。更换域名后，首次发布更高的稳定版时，核对备用清单中两个安装包的域名和下载结果。

验收镜像时分别记录以下结果。

| 证据 | 可以确认的范围 |
| --- | --- |
| [配置检查](../.github/workflows/desktop-release.yml)输出 `enabled=false` 或日志含 `skipping R2 sync` | 缺少配置，本轮跳过同步。工作流仍可成功 |
| 同步步骤执行完毕，[桶内回读](../tools/xtask/src/release/delivery.rs)的摘要一致 | 桶中安装包与清单写入成功，公开下载仍待验证 |
| 从备用清单的公开地址取得目标版本，按其链接下载 x64 和 ARM64 安装包，并逐个与本版 `SHA256SUMS.txt` 核对一致 | 两个架构的公开下载均已验证。只验证了一个架构时单列结果 |

### Windows 安装与更新

首次手动安装使用英文向导。选择安装目录和开始菜单文件夹，也可勾选「Do not create shortcuts」跳过开始菜单。完成页的「Run Patina」「Create desktop shortcut」「Run at startup」默认勾选，可分别取消。点击「Finish」才执行所选操作。保留资料重装时不显示自启动选项，沿用原偏好。之后可在「设置 → 常驻」更改。Windows 已禁用 Patina 时，须在 Windows 的启动应用中重新允许。

手动确认「重启安装」或满足[后台自动安装条件](architecture.md#桌面更新)后，更新器将通过验签的安装包交给安装器。安装器沿用原目录，等待旧宿主退出并核对正常退出回执，自动完成安装，再用原资料打开新版。升级和静默安装跳过首次安装选项。

Tauri v1.10.0 通过 `latest.json` 取得同一架构的签名安装包。首个升级版本须高于 1.10.0，并使用旧客户端信任的签名密钥。安装器按旧版的 `/UPDATE` 参数读取 Windows 安装登记，在原位置替换程序。旧数据库和备份目录继续使用自定义位置或旧默认位置 `%APPDATA%/Patina/`。资料位置冲突、数据库不可用或旧版仍有待完成的数据搬移时，安装停止并保留旧程序。新安装的默认位置见[桌面资料目录](architecture.md#运行身份与持久化隔离)。

手动迁移也可在 v1.10.0 创建本地 ZIP 备份，退出旧版，安装新版，再通过「备份与恢复」预览并恢复。首次正式发布前，使用面向用户的签名候选包从已发布客户端验收检查、下载、安装和重启。

从 Tauri 版升级时，应用内更新和手动打开安装包都按旧安装登记确认目录。安装器沿用已保存的自启偏好。如果 v1.10.0 资料从未保存过这项偏好，就沿用该版的默认值「开」。新程序就位后，安装器交接启动项，保留 Windows 已作出的禁用决定。核对新登记后再移除属于旧安装的命令和已退役的批准记录。交接失败可重新打开安装包重试。已经升级的用户手动打开 Patina 时也会按原偏好补回缺项。[安装器](../packaging/windows/patina.nsi) · [启动项交接](../apps/patina/src/upgrade.rs)

[更新器配置](../crates/updater/config.json)持有端点和公钥。稳定版不接受预发布更新。已签名的版本与架构必须和下载目标一致，防止用旧包或另一平台包替代当前更新。

[打包工具](../tools/xtask/src/release/package.rs)与[安装器](../packaging/windows/patina.nsi)将 GUI 程序和命令行客户端一起交付和回滚。升级保留命令行开关。卸载清理本安装登记的用户 PATH 项、登录启动命令及快捷方式，保留其他安装、原有路径和 Windows 的禁用决定。若主程序已被删除或隔离，卸载仍可继续，需手动检查启动项和用户 PATH。私钥及密码仅进入受控签名步骤。

卸载默认保留用户资料。勾选「Delete the application data」后点击「Uninstall」会直接删除当前用户默认资料库中的记录和偏好，不再二次确认。备份、独立资料和自定义位置的数据库会保留。遇到资料被占用、位置不明或迁移未完成时，[宿主](../apps/patina/src/uninstall.rs)拒绝清理，卸载器提示后继续移除程序。静默卸载和升级不会请求清理资料。

## 发布前的最低验证门槛

推标签前，找到同一仓库、同一完整提交 SHA 下最近一次 `main` 推送触发的 [Verify](../.github/workflows/verify.yml)。[发布门禁](../tools/xtask/src/release/gate.rs)只接受该次运行最新一轮的结果。三个产品均须通过 `Verify commit` 和 `Repo checks`，再按下表核对。

| 发布入口 | 标签 | 额外必需作业 |
| --- | --- | --- |
| [桌面](../.github/workflows/desktop-release.yml) | `v<version>` | `Desktop checks`，x64 与 arm64 各自的 `Headless` 和 `E2E` |
| [官方插件](../.github/workflows/plugin-release.yml) | `plugin-<slug>-vX.Y.Z` | `Plugin checks`、`Plugin API` |
| [Web Sync](../.github/workflows/extension-release.yml) | `web-sync-v<version>` | `Web Sync checks`、`Package (Linux)`、`Package (Windows)`、`Compare packages` |

查看 `Verify commit` 的[联动范围](quality.md#github-actions-验证范围)。涉及共享接口时，两端都须通过。两项联动同时生效时须通过全部产品检查。一次推送里独立产品的失败不会阻止其他产品发布，前提是每个失败都能明确归到无关产品。运行未完成、已取消、结果来源不明，或必需作业缺失、重复、跳过、失败时均停止发布。

重试验证时重新运行整个 Verify，避免混用不同轮次。手动验证 PR 或单独重跑扩展打包均无法替代主线结果。若原提交未触发目标产品检查，选用包含该产品改动且验证齐全的主线提交。确需重新验证同一份源码时，经授权推送空提交可触发全量联动，随后按新 SHA 验收。已推送的版本标签不可移动。

准备桌面版本时，可用环境从仓库根运行 `cargo xtask release validate-version-files <version>`。受限环境直接核对清单、锁文件、日期和中英文摘要，标明缺少的验证。两个架构分别构建、签名，合并后独立回读验证并生成证明。除明确排查流水线问题外，资产生成与密钥操作留给发布工作流。

### 授权与事项引用

[操作授权](../AGENTS.md#github-push-and-issue-rules)分别覆盖分支推送、标签和公开发布。提交范围与事项引用见[贡献指南](../CONTRIBUTING.md#43-write-clear-commits)。
