# Patina 发版前全仓审查整改方案

2026-12-13 · 本地整改完成，外部验收已转交 · 维护者 Ceceliaee

**先保证网页时间记对、来源可证、公开内容不泄露个人信息，再决定桌面端能否发版。** 桌面 `2.1.6` 已完成本地准备。扩展目标 `0.2.2` 仍需查三店版本占用。两个版本分别验收，桌面更新不能要求用户当天换扩展。

| 决策点 | 先完成什么 | 失败时怎么办 |
| --- | --- | --- |
| 主仓推送前 | F04 清理当前文件中的个人路径，复核待提交内容 | 当前文件仍有个人路径时暂停推送，保留双方 Git 历史 |
| 桌面候选 | F01、F02 通过，F03 有新旧客户端对照和过渡结论 | 仍会错记、误停，或旧版影响尚未查清时暂缓发布 |
| 扩展候选 | F05–F07 通过运行验证，F08 证明可重复打包，F09 通过离线正反例 | 只暂停受影响的候选。源码或工具变化后重验受影响的包 |
| 扩展正式附件 | 三店同版公开后，F09 用实际 AMO 文件核验 | 内容不符时停止生成来源证明和发布附件 |

本方案负责九项整改和验证交接。[商店准备计划](../working/web-sync/0.2.2-store-readiness-execution-plan.md)继续负责版本占用、公开桌面版联调、三浏览器实装、审核材料和候选签收。提交、推送、打标签、发布、商店上传与签名遵循[仓库授权规则](../../AGENTS.md#github-push-and-issue-rules)和[扩展发布流程](../../extensions/web-sync/docs/release.md)，本清单本身不授予操作权限。

## 从原始事实推导验收条件

1. **谁能结束一段计时，取决于最近一次被接受的观察。** 接收时间、观察时间和数据库是否新建行是三个不同事实。数据库拒绝的输入不能改变内存中的来源、标题确认或截止时间。
2. **能证明多少就记录多少。** 前台进程可以证明浏览器家族，无法证明具体配置。缺少同意时保留信息缺口，不额外采集，也不把旧页补记到新会话。
3. **每份数据只保留到它完成任务。** 完整 URL 用于当次上报，图标缓存无需保存浏览轨迹。弹窗只展示能归属于当前页面和配对的结果。可选元数据不能挤掉必要字段。
4. **发布结论必须绑定实际交付物。** 同一源码应得到相同的未签名包。版本号和下载哈希能识别下载物，仍需逐文件证明签名包运行内容来自候选源码。

## 审查基线与复现准备

审查范围为桌面 `v2.1.5`（`3fcf0ad8`）至本地 `5ea64cc8` 加当时 91 个未提交路径。旧扩展取[商店运行内容基线](../../extensions/web-sync/docs/store-releases/0.2.1.md)对应的原仓提交 `818db4ca`。合仓后的开发包仍标 `0.2.1`，与商店包内容不同。

审查时 217 项 Rust 定向测试通过，1 项性能测量默认跳过。另用内存 SQLite 复现 F01、F02，用合成时钟和浏览器模拟复现过渡与交互问题。远端 `9ab676cb` 的 Verify 只覆盖旧提交。这些结果用于复现，修复后重新判断。

- [x] 记录执行起点的完整提交、暂存和未暂存差异、未跟踪文件及相关输入哈希。保留现有合仓、pnpm、TypeScript 与依赖修复。区分商店旧包、本地开发包和待冻结候选。
- [x] 使用内存 SQLite、独立浏览器资料、合成页面和本机测试接收端。按同一输入复现故障后复验。只记录合成标识、相对时间、计数和哈希。

## 一、桌面计时与公开内容

### F01 · P2 · 拒绝乱序观察时保留正确来源

- [x] 在[接收端用例](../../crates/activity/src/engine/web_activity/tests/stops.rs)使用真实 SQLite 存储。以同一有效采样为零点，A 在 200 ms 上报匿名网页。B 的兼容字段 `capturedAtMs` 对应 100 ms，到达时间为 250 ms。商店 `0.2.1` 和当前扩展均省略该字段，另测无此字段时两个请求的接收顺序与处理顺序相反。保持窗口、进程和标题相同。修复前验证数据库仍停在 200 ms，内存却允许 B 停止。
- [x] 让[匿名存储](../../crates/activity/src/data/repositories/anonymous_activity.rs)区分拒绝过期输入、接受续期和新建区间，经[存储适配](../../crates/activity/src/data/web_activity_store/sqlite.rs)传到[接收端](../../crates/activity/src/engine/web_activity/mod.rs)。只有成功接受后才更新[来源确认](../../crates/activity/src/engine/tracking/title_state.rs)。保持对外 `changed` 语义，避免把合法续期一起丢弃。
- [x] 分别核对数据库的 `observed_until`、结束时间、内存确认和总时长。B 为 100 ms 时只有 A 能结束，改为 225 ms 时只有 B 能结束。先发错误来源的停止，再发正确来源的停止。另验等时、写入失败、无标识续期、暂停、过期以及具名和匿名网页双向切换。拒绝或失败不得更换来源，匿名行不得新增身份字段或重复计时。

### F02 · P2 · Firefox 未提供技术字段时准确记录类型

- [x] 在具名 Firefox 会话拒绝可选技术数据，发送不含三项技术字段的普通网页观察，复现 `browser_kind=chrome` 与 `browser_exe_name=firefox.exe` 同行。补齐现有测试遗漏的类型断言。
- [x] 对照[字段清洗](../../crates/activity-model/src/web_activity.rs)与[接收端](../../crates/activity/src/engine/web_activity/mod.rs)，在前台家族已确认后填入有依据的类型。不得从缺省值判断来源，不猜具体配置，不要求扩展增加字段，不批量改写历史记录。
- [x] 从新写入的行经[导出读取](../../crates/activity/src/data/export/common.rs)检查 CSV 和 Markdown。Firefox 无技术字段时类型和进程一致，显式合法类型保持原值，Chromium 前台仍拒绝缺失类型的观察，匿名路径不产生具名网页行。

### F03 · P2 · 商店旧版与新版分开验收

- [x] 在同一时钟下运行 `818db4ca` 的 `src/firefox/background.js` 和[当前 Firefox 后台](../../extensions/web-sync/src/firefox/background.ts)生成的脚本。关闭可选技术数据，聚焦已加载的 Firefox 普通页。切入时为零点。200 ms 首报时桌面仍持有效 Chrome 采样，900 ms 时采样改为 Firefox。用[真实接收逻辑](../../crates/activity/src/engine/web_activity/mod.rs)核对首报返回 `changed: false` 和 `foreground-browser-mismatch`，不改 Chrome 记录和来源。
- [x] **旧版**分别测试短访问提前离开、页面产生新事件、静置到下一次周期上报。记录首次合格观察时间和漏记窗口。旧版没有主动补发，短访问可能零记录，30 秒为计划周期，实际等待可能更长。不得把被拒的 URL 缓存到下一会话重放。
- [x] **新版**在首报约 1 秒后最多补发一次，重新确认当前普通页、焦点和配对。切页、进入私密页或断开后不得补发旧页，暂停时接收端不得开段。持续不匹配不得循环重试。无来源证明的停止不得提前截断，核对[原生截止和 45 秒有效期](../web-sync-protocol.md#活动资格与有效截止)。
- [x] **维护者已决定继续准备桌面候选。** 保留严格来源校验，接受并说明 0.2.1 的短访问漏记风险。在[桌面更新说明](../../CHANGELOG.md)和[中英文扩展说明](../../extensions/web-sync/README.zh-CN.md#连接-patina)写明限制与临时操作。公开版本的 C01–C07 联调交给商店准备计划 P2。

### F04 · P2 · 清理公开归档中的个人路径

- [x] 将[私密标签方案](web-sync/incognito-private-tab-privacy-hardening-execution-plan.md)的三处路径和[商店材料方案](web-sync/three-store-shared-listing-materials-execution-plan-2026-07-10.md)的一处路径改成相对当时仓库根的写法。保留历史文件名、日期及事实，不把旧实现改写成今天的结构。
- [x] 按[公开身份约定](../../AGENTS.md#public-identity)分别检查当前文件、待提交差异和待推送提交。确认当前四处命中归零，未引入真实凭据和新个人路径。原仓历史仍可能保留旧值，单列来源与影响，不回显原值、不改写 Git 历史。若发现真实凭据，停止对外操作并单独处理。

## 二、扩展运行时

以下测试在[运行时测试](../../extensions/web-sync/scripts/check-runtime-privacy.ts)和[界面测试](../../extensions/web-sync/scripts/check-ui-accessibility.ts)中加载生成的 JavaScript，经过真实监听器和弹窗。实现修改落在 TypeScript 源文件。

### F05 · P2 · 图标缓存不保留浏览轨迹

- [x] 让[Chromium 图标读取](../../extensions/web-sync/src/chromium/background.ts)成功返回小图标，连续切换 130 个带不同查询和片段的合成页面。复现断开后工作线程内存仍有 128 个完整地址键。该证据只涉及内存保留。
- [x] 优先移除扩展自己的页面地址缓存，复用浏览器本地图标能力。若仍需缓存，说明必要性和失效边界，不保存可还原页面历史的键。核对成功、超时、失焦、换配对、清空任一字段和在途结果晚到。断开后无残留或回填，正常上报仍保留完整 URL，私密页不查询图标，不增加外部请求。

### F06 · P2 · 弹窗只确认当前网页

- [x] 在 [Chromium](../../extensions/web-sync/src/chromium/background.ts) 与 [Firefox](../../extensions/web-sync/src/firefox/background.ts) 上让 A 收到 `changed: true`，随后切到 B，延迟图标或权限查询，令 B 最终收到 401。在合并事件的 200 ms 内、等待期间和响应后分别打开[弹窗](../../extensions/web-sync/src/shared/ui/popup.ts)检查页面与状态。
- [x] 页面、配对或观察失效时撤销旧成功状态。无法证明当前页已获确认时显示中间状态。覆盖 A 的迟到响应、B 成功、B 未匹配、后台重启及私密页。B 在自己的成功响应前不得显示“已同步”。不要持久化页面地址或标签标识。新增文案按[四语验证规则](../../extensions/web-sync/docs/development.md#验证)验收。

### F07 · P3 · 超长标题和图标不能挤掉网页上报

- [x] 用短 URL 和含 22,000 个三字节字符的标题，另测 Chromium 图标缓存未命中且原图标地址超长。按最终 JSON 的 UTF-8 字节数复现超过[桌面请求上限](../../crates/activity/src/platform/web_activity_bridge.rs)后整条请求被拒。覆盖转义字符和多字节字符。
- [x] 两端在发送前按 65,536 字节预算处理可选字段，结合[接收端字段限制](../../crates/activity-model/src/web_activity.rs)缩减或省略图标、标题。保留完整 URL、协议和来源语义。必要字段单独超限时明确失败，不截断网址、不误报成功、不重复发送超限请求。
- [x] 用 65,535、65,536 和 65,537 字节三组输入验证最终请求体与接收结果。仅可选数据超限时普通网页仍能计时。复核停止通知、私密过滤和 Firefox 同意边界不变。

## 三、扩展包与发布来源

### F08 · P2 · 相同输入生成相同字节

- [x] 先固定[生成清单](../../extensions/web-sync/scripts/runtime.ts)、[Chromium ZIP](../../extensions/web-sync/scripts/chromium-extension.ts)、[Firefox ZIP](../../extensions/web-sync/scripts/firefox-extension.ts)及[校验器](../../extensions/web-sync/scripts/check-package-determinism.ts)的排序。用统一的归档相对路径和明确的非区域化顺序，避免默认 `localeCompare` 受系统语言影响。
- [x] 分别用 `en-US`、`zh-CN`、`th-TH` 的独立进程验证排序，用同一源码、版本和工具各打包两次。独立读取 ZIP 条目顺序、内容和 SHA-256，按浏览器分别比对。加入人为交换条目的负例。确认泰语排序能复现旧实现将 `background.js` 排到语言目录之前的差异，新实现结果一致。
- [x] **本地复建通过，跨平台已转交。** 在 Windows 验证打包和 Firefox 独立审核源码复建，记录每包 22 个条目及哈希。[双平台工作流](../../.github/workflows/web-sync-packages.yml)同提交 Windows、Linux 清单与 ZIP 对照仍待 M6，正式候选复建和签收转交 P6、P7。

### F09 · P2 · 证明 AMO 签名包与候选运行内容一致

- [x] 在[扩展发布工作流](../../.github/workflows/web-sync-release.yml)加入同标签 Firefox 未签名包重建及对照。校验 AMO 公开状态、下载哈希、版本和 Gecko ID 后，逐项比对两个包的解压路径及运行文件字节。在生成来源证明、写入 GitHub Release 前完成检查。
- [x] 用本地合成包验证[发布检查](../../extensions/web-sync/scripts/check-release-workflow.ts)。签名元数据仅允许明确列出的路径，manifest 只允许经核实的序列化差异，解析后的内容必须一致。拒绝重复路径、额外或缺少文件、权限变化及同版本同 ID 但脚本差一个字节的包。负例必须在对外写入前失败，不能只断言工作流含命令文本。
- [x] **已转交签名后的验收。** [正式附件流程](../../extensions/web-sync/docs/release.md#发布扩展附件)和后续清单已写明实际公开 XPI、来源证明、远端附件与桌面 Latest 的验收条件。新包未签名、未验证，历史 XPI 和离线样本只验证比对工具。

## 四、复验与交接

### 可在本机执行的定向检查

从主仓根目录运行，复用已缓存的 Rust 依赖。下列定向检查覆盖本次新增用例。

```powershell
cargo test --locked --offline -p patina-activity --lib -- engine::web_activity engine::tracking data::repositories::web_activity data::repositories::anonymous_activity data::export:: platform::web_activity_request platform::web_activity_bridge
cargo test --locked --offline -p patina-activity --lib -- anonymous_web_subset_preserves_boundaries_and_selection snapshot_restore_discards_anonymous_ownership_before_replace_or_merge snapshot_archive_round_trips_a_consistent_database
cargo test --locked --offline -p patina-activity-model --lib -- web_activity
cargo test --locked --offline -p xtask -- docs:: ci:: release::tests:: release::workflow_tests::
cargo fmt --check -p patina-activity -p patina-activity-model -p xtask
cargo clippy --locked --offline -p patina-activity -p patina-activity-model -p xtask --tests -- -D warnings
```

扩展在干净副本按[固定工具链](../../extensions/web-sync/README.md#run-from-source)安装。联网前核对工具、环境与系统代理，输出中隐藏凭据。从主仓根目录执行以下命令。

```powershell
pnpm --dir extensions/web-sync install --offline --frozen-lockfile
pnpm --dir extensions/web-sync run check
pnpm --dir extensions/web-sync run check:i18n:release
pnpm --dir extensions/web-sync run release:check
pnpm --dir extensions/web-sync audit --prod --audit-level high
pnpm --dir extensions/web-sync audit
```

- [x] 登记复现输入、修复后结果和复验环境。开发包通过 `release:check` 仅覆盖当前版本。确定扩展版本后核对生成输出与[扩展更新日志](../../extensions/web-sync/CHANGELOG.md)已转交 P4。
- [x] 依据[本机限制](../quality.md#验证范围)避开受火绒隔离的目标及聚合命令。独立检查[现行文档与归档增量](../documentation.md#验证文档)。仓库工具、正式版本说明校验、无头测试和标准归档增量命令交给 M6、M8 与 CI。
- [x] **桌面交接。** 对照[版本选择与发布验证](../release.md#发布前的最低验证门槛)复核范围、版本文件和[中英文更新说明](../../CHANGELOG.md)，记录 F01–F04 处置结论。获准推送后，须按同一候选提交核验 [Verify 六项作业](../../xtask/src/release/gate.rs)。任何一项缺失或失败均暂缓发版。
- [x] **扩展交接。** F03、F05–F09 证据与未执行的外部验收已交给[商店准备计划](../working/web-sync/0.2.2-store-readiness-execution-plan.md#2026-12-13-全仓审查交接)的 M6–M8、P2、P4–P7。维护者 Ceceliaee 按公开兼容版、最终候选和三店公开三个时间点验收。

### 执行记录与归档

以下为 2026-12-13 的本机结果。勾选表示该动作已有证据。标记转交的条目仅确认已登记责任人、触发条件和所缺证据，实际验收在[后续清单](../working/web-sync/0.2.2-store-readiness-execution-plan.md#2026-12-13-全仓审查交接)保持未勾选。

#### 本地输入

- 工作区为 `main`，起点 `5ea64cc87d402d873c275e85a98c52f18d623647`。暂存区为空，42 个修改、32 个删除、18 个未跟踪路径。比审查时多出本方案。执行前 `git diff --binary HEAD` 的 SHA-256 为 `f19ede67a7f776e0d3cf8b3b6398b6804a4e31e0e9b4b341f0bc0d03cd87226c`，未跟踪文件另列入输入对照。
- 核对 Git 跟踪及未忽略的新文件，取 `extensions/web-sync/`、`crates/activity/`、`crates/activity-model/`、`xtask/`、`.github/` 下的非 Markdown 文件。按仓库相对路径排序，每行由路径、零字节、文件 SHA-256 小写十六进制值和 LF 组成，按 UTF-8 计算总 SHA-256。整改前 419 个文件为 `e9a8cb65e3bd93c9c85970e21d0619f3ea3578e5f4399e4591259282c0548557`，整改后 422 个文件为 `b4ea62410ebbd6e13d26df0fb386777f171fe4e3228f9f8156b5850a29a4c2a2`。另核对根版本文件及更新说明。原有合仓、pnpm、TypeScript 和依赖修复保留。
- 环境为 Windows x64、Node.js 24.23.0、pnpm 12.15.0。使用内存 SQLite 和合成浏览数据，未访问用户活动库。工作区含未提交修改，尚无本轮冻结提交。

#### 九项处置

| 编号 | 复现与对照 | 本地验收与后续 |
| --- | --- | --- |
| F01 | 旧逻辑允许早于 A 的 B 停止匿名记录。双向切换时迟到的网页还可能清除匿名授权或提前关闭具名记录。 | [SQLite 回归](../../crates/activity/src/engine/web_activity/tests/stops.rs)确认 100 ms 的 B 无权停止，225 ms 续期和等时后到的 B 可停止，总计 350 ms。跨域双向乱序、同刻解除匿名、具名写入失败四例均先失败后通过。具名页从 200 至 350 ms 保留 150 ms。 |
| F02 | Firefox 缺少技术字段时，原导出行的浏览器类型为 Chrome。 | CSV 和 Markdown 均取得 `firefox` 与 `firefox.exe`，显式 `zen` 与 `zen.exe` 保持一致。未改变历史行、数据库结构或同意范围。 |
| F03 | 模拟 200 ms 首报、900 ms 前台采样。旧版短访无记录，触发新事件时 2,200 ms 再报，静置时 30,200 ms 再报。 | 新版在 1,200 ms 补报一次。切走、换页、私密、断开后不重发旧页。真实接收逻辑拒绝首次错配，不重放，核对原生截止与 45 秒有效期。30 秒是计划周期，实际等待可更长。维护者接受旧版风险，稍候手动同步只从成功时开始计时。 |
| F04 | 两篇历史归档共 4 处个人绝对路径。 | 当前路径命中归零。检查工作区、差异和相对 `origin/main` 的 458 个历史文件对象，未发现真实凭据。两处带认证格式的链接均为合成测试地址。原仓旧归档、历史包配置与许可证仍有身份字样，未改写历史。 |
| F05 | 连续 130 次浏览后，旧图标映射在断开后仍有 128 个完整地址键。 | 移除扩展内映射，残留地址键为零。只使用浏览器内部图标接口。经[隐私测试](../../extensions/web-sync/scripts/check-runtime-privacy.ts)检查延迟、断开、私密页和原始地址。 |
| F06 | 旧弹窗会把 A 的成功带到 B。 | 两端在切页后 199 ms 和 2,199 ms 均不误报。验证后续 401、前台不匹配、成功、同页重载和后台重启。仅在后台内存保留一份确认摘要，不写入存储或请求。 |
| F07 | 长标题与图标样本原请求为 Chromium 132,263 字节、Firefox 66,111 字节。 | 对最终 JSON 计数。两端和[本机 HTTP 读取器](../../crates/activity/src/platform/web_activity_bridge.rs)验证 65,535 与 65,536 可接收，65,537 超限。必要字段超限时扩展不发送。Chrome for Testing 147.0.7727.15 实装开发包，22,000 字标题缩至 512 字，请求 2,592 字节且地址完整，切回设置发送停止，清空配对后无新增请求。 |
| F08 | 旧包随排序变化，Chromium 哈希前缀从 `85ab28db` 变为 `74bea14e`，Firefox 从 `62a1908a` 变为 `35ef39fb`。 | Windows 默认区域为中文，按进程显式使用并核对三种 `Intl.Collator`，共 12 次打包。每端条目顺序、字节、哈希均相同。交换条目会失败。Linux 对照待 M6。 |
| F09 | 旧流程仅核对公开下载物。 | [签名包对照](../../extensions/web-sync/scripts/release/verify-firefox.ts)通过合成正例，拒绝 15 种负例。历史公开 0.2.1 XPI 与 `818db4ca` 的 15 个运行文件相符，改动后台脚本一个字节即失败。仅允许实测的 5 个签名元数据路径，manifest 比较解析后完整内容。新签名包仍须另验。 |

#### 复验结果

- Rust 定向检查通过 242 项，其中活动模块 198 项（含匿名范围查询、备份还原与合并等 3 项补验）、模型 12 项、仓库工具单元测试 32 项。默认跳过 1 项缓存容量测量。格式检查及 Clippy 零警告通过。已核对 `cargo metadata --locked --offline --no-deps`、5 个本地包的锁定版本、中英文摘要及 3 条修复，外部依赖版本和以往版本说明未改。
- 干净副本离线冻结安装后，`check`、`check:i18n:release`、`release:check` 全部通过，Firefox lint 无错误、警告或提示。生产与全量依赖审计均为零告警。验证了四语资源与自动化界面行为。真实三浏览器四语联调仍待 P5。
- 工作区、冻结安装与无项目依赖的 Windows 副本得到相同的 ZIP，每包 22 个条目。独立审核源码包含 75 个与工作区逐字节一致的输入和一份复建说明，解压后不依赖父仓即可复建相同的 Firefox ZIP。以下仅为本轮 `0.2.1` 开发包。
  - Chromium 共 111,038 字节，SHA-256 为 `312770c4615b379e9a889700fdd951c4b9e84916233873fd341485e5ac94a49a`。
  - Firefox 共 110,658 字节，SHA-256 为 `287cc0522b2a48b0f2ad49650579be1892d0c3222e6f0345051700c94f372fd9`。
- 独立核对相对路径与锚点，现行断链为零。相对 `1fb4ca47` 的归档遗留 603 处，新增零处。本机已有火绒 `Trojan/ShellLoader.gx` 隔离记录，按[本机限制](../quality.md#验证范围)跳过 `cargo xtask`、聚合无头测试及受影响的更新器目标。定向单元测试不代替这些命令。
- 关闭模拟接收端、销毁合成配对和临时浏览器资料，清理独立复验副本。保留忽略目录中的正常开发产物。没有提交、推送、签名、上传或发布。

#### 发版结论

**桌面可继续准备，暂不可发布。** 公开基线为 `v2.1.5`，本地候选 `2.1.6`。旧版限制已披露，桌面无须等待扩展上架。仍缺最终提交及该提交的六项 Verify 结果。

**扩展暂不可冻结，正式附件暂不可发布。** 目标 `0.2.2` 待三店占用核对。最终包须通过双平台对照、公开桌面联调、实装、审核源码复建和同版说明验收。三店同版公开且取得授权后才能验收实际 AMO 签名包和正式附件。

- [x] 逐项核对 F01–F09 的修复、保留风险或明确转交。分别写出桌面可否发布、扩展可否冻结、正式附件可否发布及原因。无人承接的问题保持开启。
- [x] 停止本机接收端，清空临时配对，清理本轮专用测试资料。更新协议、开发和发布专题。按[归档规则](../documentation.md#工作记录与归档)移入 `docs/archive/`，修复入站链接并复验现行文档与归档增量。
