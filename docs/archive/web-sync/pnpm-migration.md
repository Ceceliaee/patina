# Web Sync 从 npm 迁移到 pnpm 的执行方案

2026-12-12 制定，2026-12-13 本地归档。负责人 Ceceliaee。基线 `5ea64cc8`。

**决定在主仓的扩展目录采用 pnpm 12.15.0。** Windows 的重复安装中位数由 3.969 秒降至 1.955 秒。349 个项目依赖、477 条解析关系和两个未签名 ZIP 均与 npm 基线相同。桌面构建入口不变。

26 项中 22 项完成。A4、B1、V2 的 Linux 部分及 V5 的其他环境验证保留空框，由 Ceceliaee 在[上架计划 M6 至 M8](../../working/web-sync/0.2.2-store-readiness-execution-plan.md#合仓后的待验收项)接手。全量审计仍报三项中危。当前开发包版本号为 `0.2.1`，本记录不能用于放行 `0.2.2`。原计划与[执行证据](#七执行证据)一并保留。

**只在 `extensions/web-sync/` 切换包管理器。** 开发者、CI 和 Firefox 审核员应能从同一份锁文件重建相同的扩展。桌面开发仍只需现有 Rust 工具链。本轮保留 JavaScript、TypeScript、Manifest V3 和现有构建方式，不升级 Node、依赖或产品版本。

建议与桌面发版分开执行。若桌面候选已经冻结，沿用冻结提交。若扩展候选已经送审，保留原工具链、源码和包，下一候选再切换。本计划不授权提交、推送、打标签、签名、上传或发布。

## 一、先确定什么值得改变

| 事实 | 推导出的选择 | 怎样判断结果 |
| --- | --- | --- |
| 浏览器执行包内文件，用户不安装包管理器 | 只改依赖解析、命令与验证入口 | 同源的 Chromium、Firefox 两个未签名 ZIP 在迁移前后分别逐字节相同 |
| 当前只有一个扩展项目，桌面已用 Cargo | 将版本声明、锁文件和必要配置留在扩展目录 | 根目录不新增 JS 清单、锁文件或 pnpm 工作区。普通桌面改动不触发 Node 或 pnpm 安装 |
| 依赖树、脚本执行和参数转发都可能随工具变化 | 固定其他输入，先测 npm，再用相同源码测 pnpm | 两次干净安装一致，解析差异可解释，漏装依赖、错版本及传参错误均会失败 |
| 改管理器本身不会给用户增加功能 | 评估重复安装、共享存储和维护成本 | 如实记录冷、热安装与磁盘增量。若收益不足以抵消新增维护成本，保留 npm 并记录理由 |
| 审核员拿到的源码包可能只有扩展目录 | 将可独立复建的步骤与全仓检查分开 | 无父仓、旧依赖、私有配置或凭据，也能生成相同的 Firefox ZIP |

**切换条件**为依赖变化已解释、检查强度不降低、产物相同、桌面保持独立，且维护者能据实测说明采用 pnpm 的收益。未满足前，npm 仍是现行入口。

归档时仅在本地候选采用 pnpm。旧提交和已冻结的发布输入保留 npm。合入发布候选前按第七节补齐跨平台证据。

## 二、盘点与基线

以下盘点只描述编写方案时的状态。执行时重新核实。除明确注明主仓外，命令均在 `extensions/web-sync/` 执行。

- [x] A1 核对[项目清单](../../../extensions/web-sync/package.json)与 [.node-version](../../../extensions/web-sync/.node-version)。当前固定 Node 24.23.0、npm 11.21.3，只有 `@types/node`、`jsdom`、`web-ext` 三个直接开发依赖，无直接生产依赖。
- [x] A2 在主仓离线检查本机版本及命令帮助。pnpm 12.15.0 可用，作为首个候选。执行 `pnpm --dir extensions/web-sync run` 列出脚本时返回 `ERR_PNPM_OTHER_PM_EXPECTED`。现有声明要求 npm，须在副本中先调整声明，再导入旧锁。
- [x] A3 在主仓记录 `git status --short --branch --untracked-files=all` 和 `git rev-parse HEAD`。准备两份相同源码的干净副本，包含必要的主仓工作流及更新器配置。标记未提交输入，排除凭据、依赖与产物。原目录保留为回退依据。
- [ ] A4 在 Windows 和 Linux 上分别用相同提交的基线副本按下列顺序执行。记录 OS、架构、Node、npm、清单与锁文件 SHA-256、直接依赖实装版本和完整解析树。保留首次生成前后的差异、两个 ZIP、包内相对路径及逐文件摘要。首次生成有漂移时先解决基线问题。缺少平台时先完成可用平台，保留另一端的基线提交与待测项。
- [x] A5 在同机同盘、同一网络条件下测 npm，B3 后对 pnpm 重复相同测量。各用独立空缓存测首次安装，再保留缓存、换干净目录测三次安装，记录原值和中位数。分别记录项目新增占用和共享存储增量，硬链接内容只计一次。保留已有全局缓存，无法取得可比数据时注明限制。

```powershell
npm ci
npm run check
npm run check:i18n:release
npm run release:check
```

联网前核对所用工具、代理环境变量与 Windows 系统代理，必要时只对本次进程设置代理。证据保存在扩展本地忽略目录 `dist/pnpm-migration/` 下，按基线和候选分开，并在重建前保留副本。不保存凭据、个人路径或浏览记录。

[合仓记录](../web-sync-integration.md#七执行证据)中的两个开发包各有 22 个文件，另有 24 个生成文件。可用来排查差异。实际对照以 A4 的同源新基线为准，不能拿商店分发包、已签名 XPI 或旧版发布附件做字节对照。

## 三、在候选副本迁移

- [ ] B1 核实候选 pnpm 与固定 Node 在 Windows、Linux 上兼容。记录可复用的精确安装方式及实际执行版本。以扩展 `package.json` 的 `packageManager` 固定版本，同步核对 `engines`、`devEngines` 与 Node 限制，保留 `private: true`。不改全局默认包管理器。
- [x] B2 保留原 `package-lock.json`，在候选副本修正管理器声明后执行 `pnpm import`。对照旧锁逐项核对实际版本、来源、完整性、peer、可选平台包和安装脚本。区分格式差异与真实换包，禁止顺带升级或用强制安装掩盖冲突。
- [x] B3 在候选目录只保留 `pnpm-lock.yaml`，从无 `node_modules` 的状态执行 `pnpm install --frozen-lockfile`。第二次干净安装不得改写清单、锁或生成文件。只允许确有必要且已审查的依赖安装脚本，记录用途。检查必要配置能随源码包带走。
- [x] B4 让[工具链检查](../../../extensions/web-sync/scripts/check-toolchain.ts)同时核对实际 Node、pnpm、版本声明、锁文件、双语入口和三份工作流。故意改错版本、删除锁、重新加入旧锁、修改依赖但不更新锁，分别确认错误可定位。正确输入恢复后重跑。
- [x] B5 修改 `package.json` 的组合脚本和[候选检查](../../../extensions/web-sync/scripts/release-check.ts)。原脚本把 `npm_execpath` 当作 JavaScript 文件交给 Node，Windows 上可能解析到可执行文件。优先让子步骤直接调用已知 Node 脚本，或采用经两平台验证的 pnpm 调用方式。保留步骤顺序、标准输出和子进程非零退出码。
- [x] B6 核对[版本参数](../../../extensions/web-sync/scripts/check-version-consistency.ts)、[发布说明](../../../extensions/web-sync/scripts/write-release-notes.ts)和[附件参数](../../../extensions/web-sync/scripts/release-assets.ts)。验证三段及四段版本、带空格目录、错误版本和互换参数。检查旧的 `--` 是否被误传，首个失败后不得继续打包。
- [x] B7 复核 [Firefox 工具入口](../../../extensions/web-sync/scripts/firefox-extension.ts)对 `node_modules/web-ext/bin/web-ext.js` 的假设。使用项目锁定的 `web-ext` 跑 lint，验证缺少本地依赖时明确失败，不借用全局安装。签名分支仅用模拟参数核对，禁止真实签名。

## 四、同步检查与发布入口

| 入口 | 应保留的行为 |
| --- | --- |
| [Verify](../../../.github/workflows/verify.yml) | 先准入并核对固定 SHA，再按实际变更决定是否准备 pnpm。本轮关闭共享缓存。以后若启用，仅限受信主分支推送，缓存键绑定扩展新锁，先确保管理器可用 |
| [双平台打包](../../../.github/workflows/web-sync-packages.yml) | 核实并记录实际 Node 与 pnpm。维持无需安装项目依赖的打包步骤。同一提交、同一次运行的两份清单相互比对，只上传哈希清单 |
| [扩展发布](../../../.github/workflows/web-sync-release.yml) | 构建作业用冻结锁安装。带写权限的发布作业保持无依赖安装、无缓存。可直接用 Node 调用附件校验脚本，保留下载工作流产物和回读公开附件两次校验 |
| [桌面发布](../../../.github/workflows/release.yml) | 保留原发布验证与双架构产物。桌面标签、更新清单及 Latest 归属不变 |

- [x] C1 按表更新三个扩展相关入口。若引入 Action，审查后固定完整提交 SHA，并更新[工作流测试](../../../xtask/src/release/workflow_tests.rs)。覆盖桌面单改、扩展单改、协议混改、未准入 PR、失败检查和候选提交变化。
- [x] C2 同步[发布流程检查](../../../extensions/web-sync/scripts/check-release-workflow.ts)与 Rust 断言。按完整命令或词边界匹配，避免 `pnpm run` 中的 `npm run` 子串造成误判。逐项换回旧安装命令、旧锁路径或跳过校验，确认用例失败。
- [x] C3 在 [PR 准入](../../../xtask/src/ci/intake.rs)保护新锁、配置与执行钩子，保留旧锁重引入检查。同步[命令识别](../../../xtask/src/ci/intake/body.rs)、[反例](../../../xtask/src/ci/intake/tests.rs)、[PR 模板](../../../.github/pull_request_template.md)及[双语贡献指南](../../../CONTRIBUTING.md)。从主仓执行 `pnpm --dir extensions/web-sync run check`，从扩展执行 `pnpm run check`。拒绝旧 npm 命令和只显示帮助的命令，混合修改仍须提供桌面或文档证据。
- [x] C4 同步[质量规则](../../quality.md#验证范围)、[扩展指引](../../../extensions/web-sync/AGENTS.md)、[中文](../../../extensions/web-sync/README.zh-CN.md)及[英文](../../../extensions/web-sync/README.md)入口、[开发](../../../extensions/web-sync/docs/development.md)、[发布](../../../extensions/web-sync/docs/release.md)、[素材索引](../../../extensions/web-sync/store-assets/README.md)、[商店文案](../../../extensions/web-sync/STORE_LISTING.md)和生成器报错提示。检查现行 `npm`、`npx`、旧锁与硬编码路径，保留历史记录、注册表名称及有效兼容字段。
- [x] C5 更新[上架计划](../../working/web-sync/0.2.2-store-readiness-execution-plan.md)中尚待执行的候选、审计、复建和打包步骤。保留已完成的 npm 实测记录。版本一致性由项目清单与两个浏览器 manifest 验证，按新锁实际结构检查依赖，不假定锁文件包含扩展版本号。

## 五、验收与失败处理

以下为迁移完成后要验证的目标命令。每条独立检查退出码，任何失败先定位原因。不要用发布操作验证脚本。

```powershell
pnpm install --frozen-lockfile
pnpm run check
pnpm run check:i18n:release
pnpm run release:check
pnpm audit --prod --audit-level high
pnpm audit
```

- [x] V1 跑完目标命令。区分生产依赖、开发依赖和审计服务失败。核对实际退出码、报告范围与高危阻断行为。生产依赖为空时也要单列开发工具风险。联网失败记为未验证，不能以空报告放行。
- [ ] V2 在 Windows 与 Linux 各自用同一源码重复生成、打包两次。先比较平台内两次结果，再比较两平台和 A4 的 ZIP 摘要、条目顺序、内容与生成文件。工具链元数据单独记录。差异逐项检查换行、时间戳、权限、排序和依赖解析，字节未对齐前停止切换。
- [x] V3 使用[包检查](../../../extensions/web-sync/scripts/check-package-determinism.ts)复核四种语言、Gecko ID、权限、后台入口与禁入文件。用独立浏览器资料和合成凭据核对配对、401 更正、解除配对、私密页过滤及 Firefox 同意变化。沿用既有证据时记录相同包哈希和未覆盖项目。
- [x] V4 按上架计划 P6-13 至 P6-16 制作本地审核源码副本，带上新锁、版本声明和必要配置。在没有主仓文件的空目录按修订的说明安装、生成、核对语言与目标一致性、打包 Firefox。重建结果与候选逐字节一致。不得依赖父仓工作流检查。
- [ ] V5 从主仓运行 `cargo test --locked --offline -p xtask -- docs:: ci:: release::tests:: release::workflow_tests::` 和受影响的格式、Clippy 检查。按[本机限制](../../quality.md#验证范围)跳过被隔离的目标。另在可用环境验证文档与仓库工具。无 Node 的桌面环境核对 Cargo 成员、锁和发布输入未变。
- [x] V6 用模拟数据验证扩展专属标签、草稿重跑、同名异哈希拒绝、AMO 来源校验和 `--latest=false`。确认本地检查没有调用真实签名、上传或发布。跨平台 CI 尚未运行时，保留待核验项与对应提交。

## 六、决策、回退与归档

- [x] S1 在隔离副本演练回退。恢复 A3 的清单、旧锁、脚本、工作流、准入和说明，移除本轮新增配置。从干净目录重新执行 A4 并核对两包哈希。已共享的改动用可审查的回退提交处理，保留后续独立修改、既有标签和发布资产。
- [x] S2 根据实测记录采用、延期或放弃的结论。若采用，锁文件、脚本、CI、准入和读者入口应在同一候选生效。按[提交规则](../../../CONTRIBUTING.md#43-write-clear-commits)规划可复查的分组，避免把迁移与功能或版本变化混在一起。
- [x] S3 将长期规则归入对应专题，核对 UTF-8、现行链接与[归档差量](../../documentation.md#验证文档)。未执行项写明接手人、下次核验时机与解除条件。按实际结果勾选，结论明确且无未接手事项后移至 `docs/archive/web-sync/`，修复上架计划及其他入站、出站链接。

## 七、执行证据

### 基线和收益

A3 至 A5、S2。起点为主仓 `main` 的 `5ea64cc87d402d873c275e85a98c52f18d623647`。当时只有本方案未跟踪。隔离副本以 1,357 个受跟踪文件为输入，排除缓存和凭据。候选是该提交加本轮本地修改。原独立仓未改动。

Windows 10.0.26100 x64，Node 24.23.0。两套 CLI 已就绪，在同机同盘使用同一公共注册表，各自从空缓存开始。npm 用 `npm ci --no-audit --no-fund`，pnpm 用冻结安装并指定独立存储。保留缓存，三次分别在新目录用同一依赖输入重装。计时不含 CLI 准备和单独审计。

| 指标 | npm 11.21.3 | pnpm 12.15.0 |
| --- | ---: | ---: |
| 首次安装，毫秒 | 4,828 | 3,793 |
| 三次重复安装，毫秒 | 3,782 / 3,969 / 4,352 | 2,140 / 1,955 / 1,931 |
| 重复安装中位数，毫秒 | 3,969 | 1,955 |
| 共享缓存与存储，MiB | 14.49 | 90.57 |
| 首个项目在共享存储之外的增量，MiB | 82.50 | 0.65 |
| 一个目录连同缓存，MiB | 96.99 | 91.22 |
| 四个目录连同缓存，MiB | 344.48 | 93.12 |

按卷和文件标识去重后累加文件长度，跳过目录连接，未计文件系统分配与元数据。pnpm 的 0.65 MiB 是硬链接去重后的增量。单份安装节省约 5.8 MiB，主要收益在同盘多副本与重复安装。样本只支持这台机器的比较，不能据此预测无共享缓存的 CI 耗时。

### 工具链与依赖

- B1 至 B3。使用[固定版本准备步骤](../../../extensions/web-sync/docs/development.md#准备工具链)，不修改全局配置。Windows 原生 CLI 实测 12.15.0。Linux x64 包的 SHA-512 与管理器锁相符，`package/pnpm` 为权限 0755 的 ELF 文件。本机没有可运行的 Linux 环境，静态核对只覆盖包内容。
- 旧锁 363 个安装位置对应 349 个唯一包。新锁中 15 个管理器记录与项目依赖分开。三个直接开发依赖实装 `@types/node@24.13.3`、`jsdom@30.0.1` 和 `web-ext@10.8.0`。项目均来自 npm 公共注册表，版本和完整性逐项一致。五个未安装的可选 peer 一致，无新增安装脚本授权。
- 初次导入时，四个父包的 `debug` 从 4.3.7 解析成 4.4.3。用[四条限定父包版本的覆盖规则](../../../extensions/web-sync/pnpm-workspace.yaml)恢复原解析，再导入并从空目录安装。对照两份锁及实际安装路径，477 条关系相同。`lighthouse-logger` 仍解析到 4.4.3。将来升级相关父包时逐条重审。
- B4 至 B7。39 个工具链反例逐个失败，每次恢复后均通过。缺锁和清单漂移在冻结安装时均退出 1。54 个参数与依赖场景覆盖三段和四段版本、带空格路径、交换顺序、误传 `--` 和缺少本地 `web-ext`。模拟检查及候选检查分别走完 13、18 步，四处注入退出码 23，均原样中止。签名只验证模拟调用参数与凭据缺失分支。

| 输入的 SHA-256 | npm 基线 | pnpm 候选 |
| --- | --- | --- |
| `package.json`，按 LF 计算 | `398a0da0d49b3f575c6442ddf8e522963842c1ff4ed7a2d6dee30ac192da4168` | `56906d3d80e4e561029535f05f9ca30936e3ab15ac530a8bec38ee384b72eb4b` |
| 锁文件，按原始字节计算 | `0b1197aa796731fc5737eeb92c64bbec01295eaa3256b3ec2fae580d75e41691` | `40f9797de7240da93ce36bd1a2662381379f2eea3cd2895925e2f89e7ca60c41` |

### 检查、产物与回退

- C1 至 C5、V5。Verify 只为符合条件的扩展变更准备工具。CI 在临时目录用 npm 获取固定版本的原生 CLI，关闭自动和共享依赖缓存。打包作业重复生成和打包后仍无 `node_modules`。发布作业直接用 Node 两次验附件，不安装依赖。没有新增 Action。桌面发布工作流、Cargo 清单、锁与更新输入无改动。移除 PATH 中的 Node 后，离线 Cargo 元数据仍有相同的 14 个成员及版本。
- V1。主仓和扩展目录两种检查入口、发布语言检查、商店素材检查及带版本和不带版本的候选检查均通过。Firefox lint 错误、警告、提示均为 0。主仓定向测试 32 项通过，xtask 的格式和 Clippy 通过。按[本机隔离范围](../../quality.md#验证范围)跳过聚合检查，未构建桌面应用。
- V1 审计。生产依赖为空，`pnpm audit --prod --audit-level high` 退出 0。全量审计退出 1。旧 npm 报六个受影响节点，两种工具指向相同三条中危公告。开发工具 `web-ext → addons-linter → cheerio → cheerio-select → css-what@6.2.2` 处理选择器，另有经 `css-select` 的路径。三项分别涉及分隔符处理、深层解析和深层序列化。未进入任一 ZIP。公告给出的 8.1.0 超出当前 `^6.1.0` 范围，未强制跨主版本替换。用本机模拟审计服务校验 high 阈值，中危退出 0，高危、严重和服务异常均退出 1。风险处置见[上架计划 P4-06a](../../working/web-sync/0.2.2-store-readiness-execution-plan.md#82-自动检查与依赖审计)。
- V2、V4、S1。Windows 基线、冻结安装候选、无项目依赖打包、主工作区和回退副本的 24 个生成文件、ZIP 字节和各 22 个有序条目全部相同。独立审核源码副本含 92 个文件，在主仓之外按说明安装、生成和打包，31 项输入未变，Firefox ZIP 相同。回退后 1,357 个原始文件全部一致，重新离线安装并通过 npm 基线检查。
- V3。复核四语、权限、后台入口、Gecko ID 和禁入文件。按下表相同哈希复用[三浏览器无头记录](0.2.2-sync-reliability-execution-plan.md#执行证据)及[合仓模拟记录](../web-sync-integration.md#七执行证据)。前者覆盖配对、401 更正和两种清空方式，后者 12 路、152 次模拟请求覆盖私密页及 Firefox 同意变化。本轮未重跑真实浏览器。真实私密窗口、同意切换、Chrome 首报偶发超时留给上架 D3 和 P5。
- V6。标签分流、草稿重跑、附件冲突和桌面 Latest 保护的离线检查通过。对工作流中的 AMO 元数据与 manifest 校验传入两组有效、七组无效样例，结果符合预期。没有调用远端发布和签名。

| Windows 未签名开发包 | SHA-256 |
| --- | --- |
| Chromium | `60117c32926efc096647c48aeb5ba14ca5240f4c32691798e2f529f91ddb27ec` |
| Firefox | `2e5f1cff63494ac3511657aca66539c04273e163142810237e6ed968459672f2` |

本机 `dist/pnpm-migration/` 下的 `baseline/` 和 `candidate/` 各保存两个 ZIP 和一份 `manifest.json`，包括清单原始哈希、依赖关系、生成文件与有序条目摘要。另有 `checks.json` 记录反例。这些副本不进入 Git，跨机复核使用上表和可重建源码。

### 交接

文档核对以 `5ea64cc8` 为基准，按 UTF-8 直接检查 Markdown 文件、相对路径与锚点。现行 34 份文档的 710 条本地引用中没有失效项。归档由 326 份增至 327 份，既有失效引用仍为 606 处，新增 0 处。此项为本地替代检查，正式文档检查和归档差量由 M6 接手。

S2、S3。若另行提交，按扩展锁与命令、CI 与准入测试、读者入口与归档分组，作为同一候选验证。主仓未提交、推送或打标签。Linux 对照及实际 Actions 结果仍须绑定候选提交，任何包差异先停止扩展放行。桌面和扩展各自发版，签名、提交商店和发布权限仍独立。
