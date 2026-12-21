# 全仓代码减半核算

全仓手写维护代码从 **151,638 行增至 157,587 行，净增 5,949 行（3.923%）**。其中测试净增 5,431 行，占总增量的 91.3%。减半目标为 75,819 行，当前相差 81,768 行。单独核对三项删减可净减 244 行（0.161%），其中生产 125 行、测试 119 行。这三个改动已包含在整仓结果内。

## 基线与计数

以 `51ba0746874777bfa349515e7f83a346806447d5` 加冻结时的工作区改动为基线。计数工具逐项校验 ZIP 与清单的 SHA-256 和字节数，再分别枚举基线、仅应用本专项 12 个文件的候选和当前整树。当前清单来自 Git 跟踪及未忽略的新文件，已经消失的路径不计入。各文件的哈希、字节和分类行数可逐项对账。

| 类别 | 冻结基线 | 仅应用三项删减 | 整仓候选 | 整仓较基线 |
| --- | ---: | ---: | ---: | ---: |
| 手写生产代码 | 86,621 | 86,496 | 87,086 | +465 |
| 测试、基准及夹具代码 | 57,474 | 57,355 | 62,905 | +5,431 |
| 构建、检查与交付脚本 | 7,335 | 7,335 | 7,342 | +7 |
| 本地 vendor 代码增量 | 208 | 208 | 254 | +46 |
| **手写维护代码合计** | **151,638** | **151,394** | **157,587** | **+5,949** |
| 第三方原始代码 | 17,997 | 17,997 | 17,988 | −9 |
| 生成的 Rust 与锁文件 | 16,073 | 16,073 | 16,074 | +1 |
| 文档、证据表与许可证 | 101,041 | 101,041 | 105,024 | +3,983 |
| 配置、消息与文本素材 | 9,943 | 9,943 | 9,945 | +2 |
| 纯数据夹具 | 111 | 111 | 111 | 0 |
| **全部非空文本行** | **296,803** | **296,559** | **306,729** | **+9,926** |
| 清单文件数 | 1,120 | 1,122 | 1,162 | +42 |

计数单位是去除空行后的物理行，含注释。二进制按字节登记，基线共有 58 个。Cargo 清单和翻译 JSON 归配置，GitHub 工作流、PowerShell、NSIS 和 Windows 资源编译脚本归交付。Rust 按文件角色和 `cfg(test)` 等测试专属项拆分；极少数混合配置项按所在文件的主责归类。生产与测试之间的划分不改变手写合计。外部代码按四个固定版本的 Cargo 源码包逐文件比对，仅计本地保留的新增及替换行。上游删除行另有 Git 历史，不计当前树内行数。

在仓库根目录运行 `python artifacts/repository-challenges-20261202/reduction/count_sources.py` 可刷新三个结果。该本机证据目录另存上游包摘要、脚本、每个版本的逐文件账本及 `counts.json`。根目录 `artifacts/` 是被忽略的一次性实验资料；这些脚本及副本不随产品交付。全仓最终净减按 `(baseline.maintained - worktree.maintained) / baseline.maintained` 重算，所有工作流的新代码都进入候选分母一致的整树比较。

## 三项已执行的删减

1. **Markdown 导出，净减 94 行生产代码。** 两个行类型和两个 SQL 读取器与 CSV、Parquet 的读取器选择相同字段、使用相同范围条件。Markdown 本来就在汇集原生、网页和匿名记录后按开始时刻作稳定排序。同一来源的相同时刻原本按 ID 升序，改用 ID 升序读取后再稳定排序仍保留该次序。正式导出入口经过四种格式的往返测试；另用冻结版和当前 SQL 在相同 SQLite 输入上对照 55 个范围，逐项核对列值与行序，包含乱序 ID、相同开始时刻、开放区间和匿名行。[Markdown 写入器](../../../crates/activity/src/data/export/markdown_exporter.rs) · [共享读取器](../../../crates/activity/src/data/export/common.rs) · [存储往返用例](../../../crates/activity/tests/contracts/storage.rs)
2. **前台观察与数据库测试准备，净减 119 行测试代码。** 四份相同的窗口构造器以及四份相同的内存库、数据存储构造器移到 tracking 的测试专属模块。连续性、空闲超时、启动恢复和参与状态各自保留原事件序列及断言。改动前后分别执行 tracking 用例，各通过 116 项，均有同一项预先忽略。[共享夹具](../../../crates/activity/src/engine/tracking/test_fixtures.rs) · [超时场景](../../../crates/activity/src/engine/tracking/session_timeout.rs) · [恢复场景](../../../crates/activity/src/engine/tracking/startup.rs)
3. **自动备份与自动导出的本地日历，净减 31 行生产代码。** 两套领域配置共用最近到期日及下次执行日计算，保留各自的槽位类型、日期范围、运行键和产物发布。原版与当前模型测试各通过 23 项；将冻结与当前 Rust 函数编入同一验证程序，对照 776,160 个返回值，覆盖禁用、非法星期与时刻、所有星期、执行时刻前后、闰日、跨年及可表示日期两端。[日历计算](../../../crates/activity-model/src/schedule_calendar.rs) · [备份槽位](../../../crates/activity-model/src/backup_schedule.rs) · [导出周期](../../../crates/activity-model/src/export_schedule.rs)

## 全仓候选与保留依据

以连续 12 行完全相同的非空内容扫描冻结版全部 511 个自维护 Rust 源文件，去除首尾空白，涵盖同文件及跨文件重复。共有 58 个文件命中，所有命中区间含每一份副本合计 2,624 行，占扫描的 149,983 行的 1.75%。同一行只计一次。扫描可复核机械复制的规模，无法识别异形实现，也不能据此判断命中行可以删除。重复区间清单为本机 `reduction/clone-sections.json`，由同目录 `scan_clones.py` 生成。

| 范围 | 核查的调用者与处置 |
| --- | --- |
| Windows 探测与录制 | 合并四处测试窗口准备。前台探测、音频和 Shell helper 各有失败隔离和回收职责，共享测试输入仍覆盖各自的结果。[跟踪模块](../../../crates/activity/src/engine/tracking/mod.rs) · [探测进程职责](../../architecture.md#原生探测的隔离与回收) |
| 领域模型、查询、分类 | 标题排行和展开明细消费裁剪后的标题片段。读取会话、取样本、按显示归属分组分别承担事实、证据与展示职责；抹去样本读取会把尾标题当成整段证据。[标题查询](../../../crates/activity/src/recording/titles.rs) · [尾标题数据契约](../../../crates/activity/tests/contracts/storage/title_evidence.rs) |
| SQLite、搬迁、恢复 | 已退役的结构化备份读取器已在基线前移除。当前准备副本绑定预览文件摘要，搬迁回滚识别目标卷暂存目录。两者的输入、失败后的责任和对用户资料的影响不同。[恢复源](../../../crates/activity/src/data/backup/prepared_source.rs) · [搬迁](../../../crates/storage/src/location/migration.rs) |
| 导出与定时任务 | 合并 Markdown 的读取器与两种任务的日历计算。保留 CSV、Markdown、Parquet、SQLite 的内容检查，以及 WebDAV 备份的远端所有权与轮换条件。[格式校验](../../../crates/activity/src/data/scheduled_export/runtime.rs) · [备份轮换](../../../crates/activity/src/data/scheduled_backup/runtime.rs) |
| 桌面宿主、协议与测试支持 | 宿主窗口连接与客户端在途请求表分别保护连接生命周期和等待者。关窗后录制继续、连接断开后等待者获知失败，两端各自观测不同事件。[宿主连接](../../../apps/patina/src/window_process.rs) · [客户端回复分派](../../../apps/patina-ui/src/client/mod.rs) |
| UI、QuietPro 与 Windows 补丁 | 两页的日期、语言及活动修订允许相似的预读检查；各自持有的结果与恢复状态仍由页面消费。Windows 缩放与已销毁窗口的 UIA 坐标有明确使用者。保留本地补丁，四份上游源包另行计数。[数据页预读](../../../apps/patina-ui/src/features/data/snapshot.rs) · [窗口缩放](../../../apps/patina/tests/pages/window_scale.rs) · [UIA 补丁](../../../vendor/accesskit_windows/README.md) |
| Web Sync 与远程状态桥 | 网页观察写入和到期封口影响本机活动；示例 Worker 解析快照、鉴权和合并机器状态。移除任一入口会分别中断计时或远程展示。[网页存储](../../../crates/activity/src/data/repositories/web_activity.rs) · [Worker](../../../examples/remote-status-bridge-worker/src/lib.rs) |
| 插件、SDK、预装包与示例 | 安装器校验签名和 Wasm，运行时按代次处理卸载。已签名二进制和源码服务安装与重建两条路径；计数器示例另有安装、更新和卸载消费者。[验签](../../../crates/plugin-host/src/package.rs) · [安装与卸载](../../../crates/plugin-host/src/lib.rs) · [原生用例](../../../apps/patina/tests/pages/tools.rs) |
| 更新、Windows 安装、发布 | 更新器验证所下载字节，宿主收尾后写退出凭据，发布工具检查最终资产。这三项各能独立失败，消除任一检查会改变已发布安装包的交接条件。[验签](../../../crates/updater/src/manifest.rs) · [退出凭据](../../../crates/updater/src/service.rs) · [交付验证](../../../tools/xtask/src/release/workflow_tests.rs) |
| 本地化与翻译工具 | 四套消息与 Rust 生成物由同一生成器检查。工作簿往返保留参数及复数语义；直接删除生成物不会免去运行时的消息查找责任。[生成器](../../../tools/xtask/src/i18n/generate.rs) · [工作簿用例](../../../tools/xtask/src/i18n/tests.rs) |
| 仓库、构建、CI | 主工作区缺省只构建 xtask，Worker 与两个插件工作区另有 Wasm 编译路径。保留各个锁文件和独立构建入口，锁文件按生成物单列。[工作区边界](../../../Cargo.toml) · [卫星工程构建](../../../tools/xtask/src/check.rs) |
| 文档、示例、素材、许可证 | 文档检查区分当前入口、历史归档和基线已存在的坏链接。许可证和原图保留归属及使用入口。这些文件逐项进全树清单，编辑它们不会产生手写代码减量。[文档检查](../../../tools/xtask/src/docs.rs) · [历史差量](../../../tools/xtask/src/docs/baseline.rs) · [公开入口](../../../README.zh-CN.md) |

单凭精确复制区间无法产生 75,819 行减量。当前规模最大的手写部分是活动数据与录制（52,266 行）、窗口 UI（33,906 行）和桌面宿主（19,237 行），均含各自测试。进一步的整仓减量必须识别仍能履行现有承诺的替代实现，并在正常、恢复与旧资料路径实测。本轮保留 50% 为未达标，尚无依据证明它在所有架构方案下不可达。

## 复核入口

定向运行还确认 9 项导出库用例、1 项四格式存储往返、14 项定时任务运行时用例和 8 项调度决策用例通过，两个受影响库的 Clippy 拒绝警告检查通过。共享 tracking 测试组原有的策略缓存容量测量仍按配置忽略。

```powershell
cargo test --offline --locked -p patina-activity --lib engine::tracking
cargo test --offline --locked -p patina-activity --lib data::export::
cargo test --offline --locked -p patina-activity --test contracts storage::storage_round_trip_and_migration -- --exact
cargo test --offline --locked -p patina-activity-model --lib schedule
cargo test --offline --locked -p patina-activity --lib data::scheduled_
cargo test --offline --locked -p patina-activity --lib scheduler
cargo clippy --offline --locked -p patina-activity-model -p patina-activity --lib -- -D warnings
python artifacts/repository-challenges-20261202/reduction/check_export_order.py
python artifacts/repository-challenges-20261202/reduction/check_calendar.py
```
