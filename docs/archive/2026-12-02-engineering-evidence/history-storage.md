# 存储缺陷的历史口径

本页核对 [CHANGELOG](../../../CHANGELOG.md) 的 11 条备份、凭据、升级与搬迁线索，以及七个关联 Issue。一个报告、其修复和随后的发行说明共用同一个历史事件。合并条目只占一个来源位置；其中各项行为的证据强度可以不同。现行兼容入口包括已发布的 Tauri v1.10.0 SQLite 快照与资料接管；结构化 JSON 备份的转换期和早期产品标识的自动搬迁分别有自己的退役记录。[备份及安装兼容](../../release.md) · [当前 v1.10.0 恢复契约](../../../crates/activity/tests/contracts/storage.rs)

| 发行说明原行 | 本轮能核实的范围 |
| --- | --- |
| 154 | 独立子进程在正式原地覆盖已写页面、尚未删除回滚日志的文件同步边界退出。重开看到全部 32 条旧事实，正式重试再重开得到全部 32 条新事实。提醒合并先导入两个同名同刻的独立提醒，再推进一个、触发另一个，重复导入两次仍只有三条并保留全部状态。既有 ZIP 头名拒绝样例另行通过。定时备份回环在真实下载后，接受相同摘要的大写形式，对三个不同位置各改一位均拒绝。旧 `79aa929e^` 的实际预览分支接受五种摘要，修复分支接受两个正确摘要、拒绝三个错误摘要。[进程退出](../../../crates/storage/src/location/restore_tests.rs) · [归档头名](../../../crates/activity/src/data/backup/snapshot.rs) · [提醒重放](../../../crates/activity/src/data/backup/snapshot/merge_tests.rs) · [WebDAV 回环](../../../crates/activity/tests/contracts/storage.rs) |
| 184 | 从 `fba5b60b` 恢复三项事务用例，用 SQLite 和隔离凭据夹具核对写入失败、清理失败、跨提交边界恢复、同操作重放以及旧凭据引用的迁移和脱离。实际临时 Windows 凭据账本在成功保存后只向回环地址发送约定的带空格密码；三种保存、清除和读取操作的六种排队次序都返回配置与凭据一致的状态，稳定后还能核对确切用户名和秘密。旧 `ff32f75f^` 保存及测试连接的两行实际表达式面对前空格、后空格和两侧空格都改变了密码；修复树六次均逐字保留。旧版本降级后的操作环境仍依赖该版本的凭据实现。[事务与恢复](../../../crates/activity/src/data/remote_backup_config/tests.rs) · [凭据账本](../../../crates/windows-integration/src/credentials/store.rs) · [回环与交错](../../../crates/activity/tests/contracts/storage.rs) |
| 185 | `67cd6e83` 的历史缺陷是热回滚日志中断后的搬迁。本轮在当前只读预检路径复现 SQLite 扩展错误 776。修复与当前生成场景见下节。[迁移入口](../../../crates/storage/src/location.rs) · [合成崩溃及写者用例](../../../crates/storage/src/location/recovery_tests.rs) |
| 212 | 仍支持自定义位置重开。当前定位指针位于 profile，历史 Tauri 注册表实现已替换。现行正式存储请求的往返覆盖搬出、搬回和 profile 改址；另有安装交接用例覆盖已发布资料副本。用户主动删除定位信息后的原目录发现能力不能从这些用例推得。[定位文件](../../../crates/storage/src/location.rs) · [搬迁往返](../../../crates/activity/tests/contracts/storage.rs) · [安装交接](../../../crates/updater/tests/installer/handoff.rs) |
| 277，备份分项 | `222d3f7d` 包括覆盖恢复候选无法重置计划时保全已存配置。现存 `snapshot_replace_preparation_rejects_failed_schedule_reset` 分别向两张计划表注入写失败，检查覆盖候选拒绝及数据回滚。另有晚期合并失败的独立事务样例。页面、工具与其他计划任务分别归原 owner。[候选准备](../../../crates/activity/src/data/backup/snapshot.rs) · [合并](../../../crates/activity/src/data/backup/snapshot/merge_tests.rs) |
| 549，Deflated 分项 | `1db602ab` 对应 Issue 38 的旧 `PatinaBackup` 结构化 ZIP 读取器，已退役。当前 SQLite ZIP 的压缩读写往返另有样例。旧结构化资料经仍支持它的 v1.9.10 转换后可进入现行 SQLite 通道。[原始调查](../../archive/issue-38-current-backup-deflate-detailed-execution-plan-2026-07-10.md) · [迁移政策](../../release.md) |
| 744、745 | 早期 Time Tracker 命名空间的自动数据库搬迁、缓存清理及原凭据目标识别已退役，发行说明第 714 行记录了识别和自动搬迁退出。现行 v1.10.0 升级从 Patina 正式配置接管，并识别其 production/default WebDAV 目标；新 profile 的产品凭据范围独立。[接管](../../../crates/storage/src/location.rs) · [正式与独立 profile 的凭据](../../../crates/activity/src/recording/dav.rs) |
| 1082 | `snapshot_merge_preserves_all_record_domains_and_rolls_back_late_failure` 用不同可执行文件占用相同源、目标 ID，先注入晚期失败，再成功合并两次，直接 SQL JOIN 核实标题样本及网页关联归于 `source.exe`。归入有现行固定复现，不泛化为任意 ID 映射已穷尽。[合并样例](../../../crates/activity/src/data/backup/snapshot/merge_tests.rs) |
| 1369 | 当前旧库修复样例直接构造无连续组列的 schema，覆盖补列、保留会话、从起始时间回填、迁移历史和多个 active session 的归一化。归入有现行固定复现。[旧库修复样例](../../../crates/storage/src/sqlite_pool.rs) |
| 1764 | 正式设置服务分别在三个设置键写入时中止事务、由独立连接持有 SQLite 写锁，以及关闭连接池。五种中断都保留原值。前三种和解锁后由同一服务重试原草稿，关闭池后由重新开库的服务重试。五种均核对持久化后的设置。旧 JS 宿主自动重连的实现已退役，当前关闭池的用例显式重开。[设置用例](../../../crates/activity/tests/contracts/services.rs) · [设置保存](../../../crates/activity/src/recording/preferences.rs) |

| Issue | 原报告与当前归属 |
| --- | --- |
| [17](https://github.com/Ceceliaee/patina/issues/17) | 报告者后续说明恢复操作跨过午夜。新一天的“今天”为空，原讨论未确认记录丢失。 |
| [22](https://github.com/Ceceliaee/patina/issues/22)、[25](https://github.com/Ceceliaee/patina/issues/25) | 二者涉及旧命名空间迁移。22 的报告者确认关闭托盘后用独立修复脚本找回历史；25 还报告旧修复脚本的 SQL 语法错误，维护者提供修正版，讨论中未取得报告者恢复成功反馈。原产品自动迁移已退役。 |
| [38](https://github.com/Ceceliaee/patina/issues/38) | 对应第 549 行的旧 Deflated 结构化归档。 |
| [41](https://github.com/Ceceliaee/patina/issues/41) | 独立旧资料恢复工具的请求与分发，单独保留来源，不再另算当前产品缺陷。 |
| [80](https://github.com/Ceceliaee/patina/issues/80) | 讨论记录清理后 WebView 缓存重新增长的体积，未确认另一个数据库搬迁或记录丢失缺陷。 |
| [81](https://github.com/Ceceliaee/patina/issues/81) | 当事人删除原定位资料后无法找回自定义目录，对应第 212 行。当前重复开库和升级样例保证保有定位资料时仍使用正确数据库。 |

## 已复现的崩溃搬迁

冻结实现只读打开源库，读取迁移版本时 SQLite 需要撤销未提交的页更新，实际返回 `SQLITE_READONLY_ROLLBACK`（776），尚未进入搬迁。独立副本从冻结 ZIP 取出完整的 `location.rs`，仅接入相同测试模块；真实启动准备入口在第一个受支持的回滚日志样例即失败。原始日志为本地 `artifacts/repository-challenges-20261202/coverage/migration-baseline.log`。

候选在 Windows 上持有源数据库的共享读句柄，排除外部写者。存在回滚日志或 WAL 时，将主库与可用日志复制到临时目录，由 SQLite 在副本恢复并校验版本，之后生成目标库。WAL 索引由 SQLite 重建。原始数据库及其现有日志保留在原处。干净源库在位置指针持久保存后按 Windows 文件对象退役；同名路径被重新使用时也只处理已移交的文件。[源库保护](../../../crates/storage/src/location/source.rs) · [位置契约](../../architecture.md)

子进程创建 100 条每条 4 KiB 的已提交记录，分别留下热回滚日志、含未提交帧的 WAL、仅含已提交帧和 SHM 的 WAL，以及需重建 SHM 的 WAL。四种日志各搭配受支持和未来版本，共八份独立资料。所有受支持的迁移均读回完整的 100 条原提交内容。未来版本重复尝试两次，位置指针、目标目录和原库未变。八种情形均逐字节核对原主库及每个现存日志。另以真实 `BEGIN IMMEDIATE` 写者和 Windows 拒绝共享的句柄阻止迁移，释放后重试，刚提交的记录抵达目标。在常规存储契约中，干净资料仍可搬出再搬回，并可恢复正式 v1.10.0 快照。

未来迁移版本另从三个公开入口核对。对通常和大写的迁移表名，各写入四种状态：支持版本加一且成功、加一但未完成、加一百且成功、最大 64 位有符号整数且未完成。每种都两次普通重开并尝试待搬迁启动，随后让另一份资料尝试采用。八次均保留源库字节、迁移状态、未知表和位置指针，采用方没有留下新指针，目标资料目录仍为空。旧专项已用版本 28 的程序重现将未来账本 29 错写回 28。该性质的判定单位是数据库及位置文件，人工核对的绝对路径只在本地临时资料中。[旧版错写与哨兵](../../archive/2026-12-01-data-integrity-and-engineering-quality.md#拒绝写入更新版本的数据库) · [未来版本矩阵](../../../crates/activity/tests/contracts/storage/migration.rs)

在仓库根运行下列具名目标。崩溃写者运行在测试创建的临时子目录。

```sh
cargo test --offline --locked -p patina-storage --lib location::
cargo test --offline --locked -p patina-activity --test contracts storage::migration::
cargo test --offline --locked -p patina-activity --test contracts storage::storage_round_trip_and_migration -- --exact
```
