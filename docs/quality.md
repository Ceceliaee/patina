# 工程质量与修复

追踪事实、用户数据、权限与升级的正确性优先。先保障正确性与可验证性，再考虑代码质量与性能。性能取舍须有同等条件下的测量。开发者可依据影响范围选择定位方法、实现顺序和定向检查。[系统架构](architecture.md)说明数据、生命周期与依赖的归属。

## 验证范围

本地按实际改动选择覆盖行为、消费者和失败路径的检查。任务收尾、提交、推送或准备版本本身都不触发本地全量测试。正式发布核对同一候选提交的[产品必需作业](release.md#发布前的最低验证门槛)。定向入口见[测试分层](#测试分层)。

**本机限制。** 选命令前先排除本机已被安全软件拦截的目标，以及会构建或运行它们的聚合命令。保留检测名、路径和未完成的检查。同一目标即使重编译后文件名中的哈希改变，也停止本机重试。

在已有火绒 `Trojan/ShellLoader.gx` 隔离记录的开发机上，跳过 `cargo xtask …`、`cargo test -p patina-updater --lib`、`cargo test -p patina-updater --test manual_review`、已被拦截的具名窗口测试和 `cargo test-headless`。准备版本时同样适用。更新窗口按[本机 UI Automation 验收](#本机更新窗口验收)检查。

受限时继续其余定向检查，注明哪些证据等待 [CI](../.github/workflows/verify.yml) 或其他环境补充。

涉及提醒和专注的测试直接使用[官方插件源码](../plugins/official)编译出的 Wasm。CI 的插件检查、无窗口测试和 Windows 生命周期测试会自动准备模块。单独运行相关测试时，在仓库根目录先执行以下命令。测试使用临时签名密钥，无需官方私钥。

```powershell
cargo build --locked --manifest-path plugins/official/Cargo.toml --workspace --target wasm32-unknown-unknown --release --target-dir target/plugin-fixtures
```

| 实际改动 | 本地验收范围 |
| --- | --- |
| 文档（含与代码同改） | [文档检查](documentation.md#验证文档)与事实核对。治理或验证政策变化追加 `cargo test -p xtask docs::` 及受影响规则的正反场景 |
| 插件与账户 | `cargo xtask check plugins` 检查官方插件、示例、SDK 和宿主。目录、发布脚本和账户服务另有 [Node 离线检查](release.md#官方插件独立发布) |
| Web Sync 扩展 | [浏览器端验证](../extensions/web-sync/docs/development.md#验证)。跨端协议变化另测[接收端](../crates/activity/src/engine/web_activity)。普通桌面改动无需扩展工具链 |
| 局部窗口、QuietPro 控件或选项持久化 | 所属 Rust 模块或活动数据契约、受影响的具名原生交互用例，以及相关格式、编译或本地化检查；不运行无关页面与资源长测 |
| 局部 Rust、tracking、SQLite 或桌面 runtime 行为 | 受影响模块及真实消费者的测试、相关 Rust 静态检查和命中风险的原生/数据专项；不因涉及 Rust 或持久化就运行全仓测试 |
| 跨模块改动 | 可用环境运行 `cargo test-headless --locked`，对受影响 crate 做格式、编译、Clippy 和原生专项。公共构建链或仓库工具改动追加 `cargo xtask check tools` |
| 准备发布版本 | 核对版本文件、更新日志和改动对应的定向检查，注明交由 CI 的项目。各产品所需作业见[发布验收](release.md#发布前的最低验证门槛)。 |

按实际消费者判断影响。公共 API、共享状态、全局样式、schema、权限和依赖变动可能跨模块。优先追踪调用与数据流，沿用输入及环境未变的有效证据。检查器、模板和操作说明要验证真实使用路径。外部 PR 另有[验证证据要求](../CONTRIBUTING.md#64-仅文档改动)。

[仓库检查](../tools/xtask/src/check.rs)负责工具、原生测试与依赖边界。发布相关改动在可用环境运行 `cargo xtask release validate-changelog`。依赖例外只接受 Windows 目标树证明不可达的精确公告。`cargo xtask audit --offline` 使用本地快照，发布仍需联网验收。

### GitHub Actions 验证范围

[Verify](../.github/workflows/verify.yml) 在 `main` 推送、[PR 准入](../.github/workflows/pr-intake.yml)成功或维护者手动指定 PR 后，先用可信代码复核候选提交。手动验证 PR 时，在 `main` 选择 `mode=pr` 并填写 `pr_number`。提交确认后，公共检查与受影响的产品检查并行运行，均使用只读权限。公共检查核对文档、仓库工具、凭据泄漏和依赖公告。

[范围判断](../tools/xtask/src/ci/candidate/scope.rs)比较整次推送前后的文件。PR 从共同祖先比较到候选提交。跨目录移动同时检查新旧两端。查看 `Verify commit` 摘要可知本次选中的产品及联动关系。

| 改动 | 运行的产品验证 |
| --- | --- |
| 桌面功能、安装包、桌面版本 | `Desktop checks` 检查依赖、译文、发布说明和桥接示例。Windows 矩阵并行运行 x64 和 ARM64 各自的 `Headless` 与 `E2E` |
| 插件逻辑、译文或单独升级插件版本 | `Plugin checks` 编译 Wasm，用临时密钥打包并回读，检查宿主兼容性、市场目录和发布脚本。`Plugin API` 独立运行账户服务离线测试 |
| 扩展弹窗、语言资源和浏览器打包 | `Web Sync checks` 按锁文件安装依赖并运行 `pnpm run check`。`main` 推送时 Linux 与 Windows 同时打包，两个平台都成功后再比对产物 |
| 插件 SDK、宿主、市场安装与更新、桌面账户接口、内嵌清单的非版本字段 | 桌面与插件联动 |
| Web Sync 协议、配对配置、浏览器发送端或桌面接收端 | 桌面与扩展联动 |
| 公共调度、未知路径、无法比较的基准或主线空差异 | 全部产品联动 |
| 普通仓库文档 | 只做公共检查 |

多项独立改动合并运行各自的检查。只有共享接口或全量联动才要求关联产品同时通过。受限开发机沿用上面的本机限制。其他环境可按需运行 `cargo xtask check tools`（公共工具）、`cargo xtask check desktop`（桌面工具）、`cargo xtask check native`（原生工作区）或 `cargo xtask check plugins`（插件 Rust 检查）。

## 修复与回归证据

从可观察的结果和原始数据找到负责该行为的模块，修复后核对同一入口和[读者可见的承诺](documentation.md#知识的归属)。简单文案或局部实现可以直接用现有检查验证。并发、权限、持久化与进程生命周期等仅靠成功结果无法区分的风险，需要能显现原缺陷的复现、失败输入或负向对照。跨模块时追溯数据来源、实际调用者和事务边界，避免在消费方另建状态或绕过校验。

发现改动涉及共享 API、兼容窗口、数据恢复或不可逆操作时，重新核对影响和授权。已授权的独立工作可以继续。历史格式的适用条件与退出要求见[发布兼容](release.md#旧备份读取器的丢弃窗口)，抽象和依赖的落点见[架构](architecture.md)。需要交接或恢复工作时按[执行记录](documentation.md#工作记录与归档)留证。

备份与恢复链路按受影响行为覆盖：快照一致性与摘要校验、危险 ZIP 路径和资源上限拒绝、覆盖恢复中断回滚、合并事务回滚与重复导入幂等、父子 ID 重映射、当前数据冲突优先，以及 WebDAV 下载后重新走正式 preview。涉及文件切换或格式分派时必须验证受影响的失败与恢复路径；跨模块影响按[验证范围](#验证范围)运行全量，不能只用成功路径证明安全。

## 测试分层

日常使用与官方升级用正式版。开发和回归用[独立开发资料](../CONTRIBUTING.md#34-安装依赖)。只有隔离桌面无法覆盖待验收的系统行为时才用本地修复版。说明启动路径和实际版本，任务栏及托盘用蓝色区分开发版、红色区分本地修复版。

从仓库根目录执行 `cargo local-fix` 构建本地修复版，直接运行 Cargo 目标目录下的 `local-fix/patina.exe`。测试资料保存在该程序旁的 `Patina/`。本地修复版使用专用目录，禁止覆盖正式安装。验收结束后，先在本地修复版中关闭本次启用的自启动，再从托盘退出。核对测试进程和对应登录项均已消失后，删除本次专用构建目录及其中的测试资料。正式安装、正式资料和日常开发资料各自保留。

Windows 登录自启的日常回归用自动化测试验证启动项迁移、系统禁用状态，以及从登记命令启动后宿主能否按偏好采样。真实登录通过后，后续改动未影响登录链路时沿用该结果。只有新故障或相关改动留下了自动化无法回答的登录问题，才安排实机复测。可在维护者下次正常登录时核对启动的程序路径和对应资料的采样。涉及冷启动的问题可等下次正常重启。

桌面和 QuietPro 使用 Rust 测试。无头测试能验证生产控件的输入、状态和回调。像素渲染、UI Automation、托盘、安装和升级仍需原生环境。

### 桌面测试文件与定向入口

纯逻辑随所属模块测试。数据变动走[临时库契约](../crates/activity/tests/contracts.rs)，实时采样和退出封口走[进程生命周期](../apps/patina/tests/lifecycle.rs)。布局直接打开[目标页面](../apps/patina/tests/pages/)，交互优先在[真实控件](../crates/quietpro/tests/headless.rs)上验证。跨目标环境放在[测试支持库](../crates/test-support/)。

[插件市场交互测试](../apps/patina-ui/src/features/tools/store/tests.rs)分别从「浏览」和「前往插件市场」进入，核对仅打开管理页、上次成功检查后不足 5 分钟、刚满 5 分钟及手动刷新时的请求次数。模拟断网，确认已有内容仍可浏览。[插件服务测试](../apps/patina/src/tool_service/update_tests.rs)核对启动时不查询目录，刷新无需登录、不会下载插件包，安装前仍要联网核对所选版本。

[测试入口和特性](../tools/xtask/src/check.rs)由 Cargo 清单和 CI 核对。可用环境从根目录运行 `cargo test --locked -p <crate> --test <target> -- --list` 查找具名用例。对应原生特性及过滤方式见 [Windows 验收用例](../tools/xtask/src/ci/windows.rs)。资源、凭据或专用会话用例保持 `#[ignore]`，按名运行。禁止无差别启用全部忽略项。

零匹配和只编译均不能证明用例通过。移动测试要核对新旧清单、断言和忽略原因。原生窗口在临时非输入桌面中运行。测量托盘重开时以实际可操作的排行行出现为终点，窗口句柄出现的时间另计。

测试入口受阻时，标明未运行的用例。其他入口获得的证据单独说明实际覆盖的行为。

验收真实前台焦点、系统托盘、物理鼠标或交互会话资源基线时，使用专用 Windows 虚拟机或独立交互登录会话。在该环境的 PowerShell 中设置进程级 `$env:PATINA_DEDICATED_TEST_SESSION = '1'`，再运行对应的具名用例或 `native-lifecycle` 示例。这个变量声明运行环境已经专用，设置它本身不会创建会话。日常桌面保持未设置；显式选中这类用例时，测试会在启动窗口前报告缺少专用会话。

共享状态、顺序或编排改变时重验对应组合。合并要求同一候选通过必需 CI，发布另按[发布政策](release.md)验收。

### 本机更新窗口验收

在独立 Windows 测试会话中使用调试版 Patina 和 Windows UI Automation 客户端（例如 Windows SDK 的 Inspect）。从仓库根目录执行下列命令，或在已有调试版本上设置相同的进程环境。`PATINA_PROFILE_PARENT` 指向新建的临时资料目录，`PATINA_UPDATE_FIXTURE` 指向本机与 CI 共用的[离线更新样本](../crates/updater/tests/fixtures/feed/manifest.json)。

```powershell
# PowerShell 7.4+
cargo build --locked -p patina --bin patina
if ($LASTEXITCODE -ne 0) { throw "Patina build failed" }
$testProfile = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString()))
Start-Process .\target\debug\patina.exe -ArgumentList '--today' -Environment @{
    PATINA_PROFILE_PARENT = $testProfile.FullName
    PATINA_UPDATE_FIXTURE = (Resolve-Path 'crates/updater/tests/fixtures/feed').Path
}
```

从该实例的「关于 → 检查更新」核对测试版本 `0.1.0 → 0.2.0`。简体中文界面显示「离线样本更新说明」，其余支持的界面语言显示 `Migration fixture release notes`。下载完成后点「稍后」，再点「检查更新」应直接看到已下载版本的说明。按 Esc 关闭后仍可重新打开，点一次「重启安装」即可提交。样本通过签名验证，但内容无法执行，界面应报告安装失败，宿主继续运行。开启自动更新后，在错误详情中重新检查，前台应显示更新说明并等待下载。点「稍后」并最小化，宿主应继续下载。验收后从托盘退出测试实例，再清理临时资料目录。

完整的[更新交互用例](../apps/patina/tests/updater.rs)由 [Verify](../.github/workflows/verify.yml) 的 Windows x64 和 ARM64 端到端任务运行，覆盖跨页导航、Esc 取消和无效安装包等失败路径。

<a id="风险追加与桌面验收"></a>

安装器、签名、系统托盘和资源长测按目标架构与实际环境验收。移除旧格式前验证已发布版本的升级、迁移与恢复。

### 命令行与宿主

[命令行测试](../apps/patina-cli/tests/commands.rs)覆盖离线行为。[双进程验收](../apps/patina/tests/cli.rs)需要同目录的客户端和使用临时资料的真实宿主，见 [Windows 验收用例](../tools/xtask/src/ci/windows.rs)中的 `paired_cli_lifecycle`。

在[隔离桌面](../crates/updater/tests/installer/wizard.rs)核对英文首装五页、开始菜单选择和完成页三项默认勾选。点击「Finish」前不运行主程序、不创建桌面快捷方式、不登记登录启动项。分别取消三项，再全部取消，核对点击后的结果与选择一致。保留资料重装和升级沿用原偏好，升级不得重复执行首装的自启动设置。卸载后确认只移除本安装的快捷方式、登录命令和 PATH 项，保留其他安装与 Windows 禁用决定。用临时资料核对默认及静默卸载不删数据，勾选删除后无二次确认，只清理可确认归属的默认资料库，保留备份和外置数据。另查命令解析、命令行启用与关闭后的重启和双程序替换失败时的回滚。

开发目录下的双进程测试不覆盖真实安装登记。[命令行原生专项](../apps/patina/tests/cli/resources.rs)分别检查双终端解析和常驻资源。在临时安装目录使用非发行测试程序时，[安装交接测试](../crates/updater/tests/installer/handoff.rs)可通过进程变量 `PATINA_TEST_CLI_PROFILE_MARKER=1` 模拟已开启访问。发行程序的授权保存在注册表，不能用此变量替代实际设置操作。

## 性能与资源生命周期

性能优化须说明场景，提供前后可比的测量，证明收益值得引入的复杂度。

- 高频路径除平均值外，应尽量记录 `p50`、`p95`、`max`，避免平均值掩盖体感尖刺
- 默认先做无感优化，再做体验取舍；不得为了降低任务管理器数字牺牲启动、切页、mini 唤出与 tracking 可信度
- Windows 平台 owned resource 应优先使用 RAII guard 表达释放责任，包括 process handle、snapshot handle、GDI bitmap/DC、owned icon、COM 初始化和事件钩子
- 高频平台查询应优先考虑短 TTL 缓存、negative cache、in-flight 合并和退避，避免后台采样对同一资源重复开销
- 窗口资源策略变更时验证后台资源、重开延迟与状态恢复。须区分常驻录制进程和可释放的窗口进程，并复核可见性与窗口世代。

托盘与 Mini 的资源测量见[常驻场景](../apps/patina/tests/resources.rs)。[前台切页场景](../apps/patina/tests/pages/foreground_resources.rs)使用页面测试的侧栏和原生控件驱动。两者共用 [Windows 进程树采样器](../apps/patina/examples/windows-resource-sample.rs)。长期口径是固定场景后比较 average、p50、p95 与 max，以子进程失败、预算超限或不允许的 SQLite table scan 为失败；不得并发运行制造虚假吞吐，也不得把模拟数据路径描述成真实 SQLite I/O。生命周期测量必须等待可信 read model 与实际内容提交，以窗口内容实际提交为测量终点，保留同等加载工作。

测量显存时，为采样器设置进程环境变量 `PATINA_RESOURCE_GPU=1`。每条进程记录的 `gpuMemoryByAdapter` 按 Windows 适配器实例分别报告 `dedicatedBytes` 与 `sharedBytes`。用 PID 和创建时间核对进程身份；缺少实例或计数时保留空值。多个进程可引用同一共享表面，跨进程相加无法得出整机物理显存用量。[显存计数实现](../apps/patina/examples/windows-resource-sample/gpu.rs)

排查托盘久置后的首次切页时，可对已有隔离宿主做[两段短采](../apps/patina/tests/pages/tray_idle.rs)。准备英文合成资料、默认子页和已打开的主窗。通过进程环境指定隔离桌面名 `PATINA_MEASURE_DESKTOP`、宿主 PID `PATINA_MEASURE_HOST_PID` 和本次独立输出目录 `PATINA_MEASURE_OUTPUT`。将 `PATINA_MEASURE_TRAY_ACTION` 设为 `arm`，从仓库根运行以下具名用例。它关闭测试主窗并退出。下次需要重开该宿主时，沿用桌面、PID 和输出目录，将动作改为 `resume` 再运行同一命令。两次之间没有采样进程。

```powershell
cargo test --locked -p patina --features native-tests --test pages foreground_resources::tray_idle::tray_navigation -- --ignored --exact --test-threads=1
```

两圈从同一落地页出发、顺序一致。比较鼠标松开到标题、正文控件与代表操作可用的时间，将落地页的回访单列。图像呈现须另取帧证据。本机受拦截目标继续执行[验证范围](#验证范围)的约定。

## 外部 PR 的风险与证据

先判断改动是否降低维护者解决已接受问题的成本。按[贡献指南](../CONTRIBUTING.md#33-pull-request-intake-gate)和[可信基线检查](../tools/xtask/src/ci/)准入。未通过就停止完整评审。通过后按真实风险核验证据。

| 风险域 | 需要保护的事实 |
| --- | --- |
| tracking、SQLite、持久化、导出、备份/恢复、清理与 migration | 正确性、数据保留、失败及恢复路径 |
| 截屏采集、本机或网络接口 | 隐私、权限、鉴权、撤销和关闭行为 |
| UI | Quiet Pro、实际交互与可重复证据；截图按[贡献要求](../CONTRIBUTING.md#74-include-external-screenshots-for-ui-changes)提供 |

审查结果分为 `Mergeable`、`Needs Author Changes`、`Not Accepted` 或 `Declined`，由实际准入和审查结果决定。

核对断言能否识别真实故障。插件能力、窗口消息或安装授权改变时，覆盖允许和拒绝路径，包括过期实例、错版对端或无效安装凭据。

## 工程表述

公开说明交代谁在什么条件下执行什么操作、例外和失败后果。数据传输还应交代内容、接收方、默认状态、关闭方式和关闭后的残留影响。示例和日志用合成或可公开数据，遵守[署名与隐私要求](../AGENTS.md#public-identity)。

API 文档解释签名看不出的所有权、时序、副作用和兼容承诺。注释解释非局部约束与反直觉的选择。诊断指出失败对象、原因和下一步。编辑时保留义务强度与适用范围。

## 本地化验证

运行真实的 `cargo xtask i18n check` 和相关消费者测试。单份译文修订无需默认重跑工具自测。修改消息结构、生成、校验、语言工具或其依赖时追加对应自测。新语言还需验证注册、原生界面和导出。见[本地化](localization.md)和[发布规范](release.md)。
