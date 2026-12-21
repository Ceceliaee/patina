# 归档与早期提交中的缺陷

第一批从四份归档方案和 2026 年 4 月至 7 月的修复差异追到当前导出、导入、History、会话及版本工具。第二批核对签名插件、工作簿、公开状态和文档归档。编号供主登记按根因去重。表中注明实际运行的旧分支与当前用例。[导出合并记录](../../archive/pr-35-export-merge-hardening-plan.md) · [导入收尾记录](../../archive/external-import-integration-closeout-plan.md) · [原生优先于导入](../../archive/external-import-backup-precedence-execution-plan.md) · [发布流程退役记录](../../archive/release-workflow-no-actions-commit-plan.md)

| 编号 | 原始提交及位置 | 当前消费者、能区分的观测与执行结果 |
| --- | --- | --- |
| A01 | `5c13be12`。父版本的 SQLite 导出器将明确选择零字段解释为导出全部。 | 空数组报错，缺省才使用默认字段。32 个允许字段的全部 1,024 个有序对分别以五个带重复的选择输入，输出限于所选字段并保持首次出现的顺序。[字段解析](../../../crates/activity/src/data/export/common.rs) |
| A02 | `5c13be12`，原导出器。记录在所选范围开始前已开始，但在范围内仍有活动，旧判定会漏行。 | SQLite 导出入口对六个区间与四个范围逐行比较符合 `s < end && start < e` 的身份，覆盖与两端相接、跨入、跨出、包住查询和空结果。四轮通过。[文件库性质](../../../crates/activity/src/data/export/write.rs) |
| A03 | `5c13be12`、`7bb2aa8`，`src-tauri/src/engine/export/sqlite_exporter.rs`。重复导出到同一文件时可能混入旧行或表。 | 同一性质用例在每轮完成后创建同名哨兵表。下一轮必须可以再次建表，输出行数和身份必须等于本轮的期望。四轮通过。该用例验证正常替换，并未模拟替换期间断电。[SQLite 写入](../../../crates/activity/src/data/export/sqlite_exporter.rs) · [重复导出](../../../crates/activity/src/data/export/write.rs) |
| A04 | `89df6eb6`，`src-tauri/src/data/import/destructure/tai_csv.rs`。每行时长只要求正数，使 3,601 秒也能作为一小时事实。 | `each_tai_hour_bucket_accepts_only_one_to_3600_seconds` 已通过。检查负数、零、1、2、3,599、3,600、3,601、3,602 和 7,200 秒。整数上界之外须报告原始行号，不能截断后接受。[Tai 解析](../../../crates/activity/src/data/import/destructure/csv_source.rs) |
| A05 | `79e795e7`，规范 CSV。转换输出缺少 UTF-8 BOM，影响 Windows Excel 识别非 ASCII 内容。 | 普通文本、中文、逗号、换行的真实旧编码输出 0/4 带 BOM，修复版 4/4。现行再用 20 种文本核对开头字节、标题、应用名及分类的往返，还有真实文件和表头回归。Excel 的实际显示另需应用验收。[规范 CSV](../../../crates/activity/src/data/import/canonical_csv.rs) |
| A06 | `3b5074e0`，同一规范 CSV 模块。原输出校验允许小时汇总携带窗口标题，给无细分证据的统计量附上身份细节。 | 4 种非空标题 × 3 个有效时长。父版真实解析和编码各拒绝 0/12，修复后各拒绝 12/12。现行再加入空与全空格，共核对 18 组，合法空标题均可读写。[记录类型与双向校验](../../../crates/activity/src/data/import/canonical_csv.rs) |
| A07 | `7b3d4b7f`，`src-tauri/src/data/repositories/import_batches.rs`。合法的无标题精确记录以 NULL 绑定到必填列。 | `commit_is_idempotent_and_delete_only_removes_selected_batch` 已通过。省略标题的记录能导入，重读为空串。同批重复行只写一份，重放没有新增批次。[批次事务](../../../crates/activity/src/data/repositories/import_batches.rs) |
| A08 | `11d03409`，`src/platform/persistence/nativeSessionPrecedence.ts` 及 History 读模型。原生与外部精确记录重叠时可重复计时。 | `rebuild_matches_global_native_exact_and_bucket_precedence` 已通过。一小时里原生保留 900,000 毫秒，导入精确记录分得 2,700,000 毫秒，小时桶无剩余容量。部分小时查询及原生无标题的契约也通过。[小时投影](../../../crates/activity/src/data/activity_read_model/hourly.rs) · [实际查询](../../../crates/activity/tests/contracts/title_usage.rs) |
| A09 | `c9e3e514`，`src/features/history/services/historyReadModel.ts`。只有小时汇总的活动未进入日汇总。 | `history_exact_and_bucket_data` 已通过。2 分钟外部桶将日汇总从 70 分增至 72 分，精确时间线仍合计 70 分，没有该应用的伪造区间。[History 契约](../../../crates/activity/tests/contracts.rs) |
| A10 | `981b57ef`，`src-tauri/src/lib.rs`。提交标题是 AFK 修复，同一差异还处理旧库中多条未结束的具名会话。 | `legacy_schema_repair_dedupes_active_sessions` 在存储库测试中通过。三条记录、两个相同起点，穷举八种开放或已结束组合。旧版真实 SQL 在四组留下正确行，八组均允许再插入第二条开放会话；修复版分别为八组与零组。当前用同一规则检查两次修复后的每条记录、同起点时 ID 决胜、已结束时长不变及 SQLite 唯一约束。原始对照在本地 history/active_rows.py。AFK 本身已有发行说明记录。[迁移修复与验收](../../../crates/storage/src/sqlite_pool.rs) |
| A11 | `19a9baff`，`scripts/release.ts`。版本已经相同时，旧脚本把“替换后相同”误判成“找不到 Cargo 版本”。 | 当前 Rust 工具从清单和锁文件显式读版本。现有 `application_and_version_bound_crates_follow_the_product_version` 覆盖一次升版、校验和独立包保留，却没有连续两次同步到同一版本的断言。该旧行为的当前专门回归仍缺；本机按仓库质量规则将 xtask 目标留给 CI。[当前命令](../../../tools/xtask/src/release/version.rs) · [现有用例](../../../tools/xtask/src/release/tests.rs) |

### 已运行的旧分支

从 `5c13be12^` 编译原 SQLite 导出器的字段解析和查询生成函数。空数组实际选中了多个软件和网页字段。将生成的 SQL 交给 SQLite，查询 `[10,20)` 时，六个已知区间应返回 1、2、3、5 号，旧查询返回 2、3、4 号。从同一文件提取原建表和插入语句，按旧入口两次打开同一目标，第二次导出后同时留下第一批和第二批的行。这个对照执行了真实 SQL，未启动历史桌面宿主。从 `89df6eb6^` 编译完整 Tai 解析模块，上报 3,601 秒的单行被接受为 3,601,000 毫秒。当前对照分别验证相同范围、两次导出及小时阈值两侧。

### 三种文件发布约定

归档提交 `7b3d4b7f` 保护输入源和调用前已存在的转换结果。冻结的实现先检查目标，再生成暂存文件，最后通过普通改名发布。在 Windows 上把另一位写者安排在检查后、改名前，冻结函数返回成功，另一份完整文件被覆盖。两份输入可以是不同格式且同名主干的 `hours.csv` 与 `hours.db`，都输出 `hours.patina.csv`。这个并发反例单独登记为本轮新发现。

手动 SQLite 导出的归档要求失败时保留旧文件。冻结的共享替换函数先删旧文件，再改名。Windows 上用真实打开的只读句柄禁止暂存文件改名，两条原生 Rust 回归在修复前均失败，重新读取旧文件得到系统错误 2。单独从冻结快照提取原函数重放相同的共享冲突，也确认旧文件消失。候选改用同目录的一次替换。CSV、Markdown、Parquet 的手动写入同样调用该函数。[归档承诺](../../archive/pr-35-export-merge-hardening-plan.md) · [手动发布与回归](../../../crates/activity/src/data/export/common.rs)

| 发布入口 | 成功条件 | 失败与重试的可观察结果 |
| --- | --- | --- |
| 计划导出 | 一个已校验的账本暂存文件占有尚不存在的目标。Windows 使用不允许替换的单次写穿移动。 | 两个写者只有一个成功。冲突不覆盖赢家，原暂存可用新目标重试。若物理发布成功而账本尚未推进，重开核对长度与摘要后记成功，同长度异内容仍记冲突。[任务发布与账本恢复](../../../crates/activity/src/data/scheduled_export/runtime.rs) |
| Tai 或 TaiX 转换 | 在来源旁创建独立暂存，写完并刷新，再由 `persist_noclobber` 发布为 `*.patina.csv`。 | 两个已就绪的写者只有一个成功，败者丢弃自己的暂存。同名主干的两种来源按两种先后顺序转换，已有结果与原始文件字节不变。用只读文件句柄触发写失败时没有发布目标，另一个文件仍在。[转换与回归](../../../crates/activity/src/data/import/canonical_csv.rs) |
| 用户指定目标的手动导出 | 允许用完整的新结果替换已有文件，包括本次为空的结果。 | 暂存缺失或被 Windows 读者占用时，前一份输出保持原字节。释放读者后用同一暂存重试，目标换成新内容。同一目标四次执行真实 SQLite 导出，逐轮核对范围与行集合。[文件替换](../../../crates/activity/src/data/export/common.rs) · [实际导出](../../../crates/activity/src/data/export/write.rs) |

### 复验

当前活动库定向通过 29 项，活动服务契约通过 2 项。两个手动发布回归在同一写入入口先失败，去掉预删后均通过。

可在工作区执行 `python artifacts/repository-challenges-20261202/history/archived_regressions.py` 重跑活动库定向用例及两个公开契约。脚本逐一检查所列过滤器实际命中。A10 另由存储库 44 项测试中的具名用例验证。同一目录的 `archived_branch_controls.py` 重放 A01 至 A04 的旧分支。在 Windows 执行 `canonical_publish_control.py` 和 `manual_replace_control.py`，可分别从冻结快照提取两个原文件发布函数，在临时目录复核负向对照。转换对照只为编码器提供固定合成字节，原发布逻辑保持完整。

### 插件、工作簿与公开说明

| 编号 | 原始缺陷与判断条件 | 现行结果和证据边界 |
| --- | --- | --- |
| A12 | `3e24fd11` 前的 `crates/plugin-host/src/lib.rs` 在每次通过预览检查后激活包并生成新实例。即使文件字节相同，已打开面板持有的实例也会过期。 | 当前签名、发布者、预览和已安装目录有效时，同一个 Counter 包连续以英文、中文、英文预览并安装，三次保留最初实例，旧面板动作仍使计数从 0 变为 1。随后用内容不同的包更新，旧实例不能再卸载新包。两个真实签名包的生命周期与旧登记恢复用例均在临时 Windows 配置通过。[安装判断](../../../crates/plugin-host/src/lib.rs) · [签名包用例](../../../crates/plugin-host/tests/packages.rs) |
| A13 | `17b65a78` 修复 ExcelJS 4.4.0 的 `StreamBuf.pipe` 遗漏返回目标流。按历史锁文件的 SHA-512 核对缓存包，提取实际方法，在“暂停／运行”与“无待写／有待写”四种组合下均返回 `undefined`。应用该提交的一行补丁后，四种组合都返回原目标流，转发注册与结束次数一致。 | JavaScript 流所有者已经退役。现行工作簿写入用 Rust ZIP 暂存文件。当前用例对阿拉伯语六个复数类别、占位符交换及换行进行 XLSX 读写对照。本机未执行持有该用例的 xtask。历史提交另有完整流式工作簿写入并重读单元格的测试，本轮仅运行旧方法及补丁。[写入者](../../../tools/xtask/src/i18n/workbook.rs) · [现行工作簿用例](../../../tools/xtask/src/i18n/tests.rs) |
| A14 | `8ac6a5c0` 的父版本中，示例指南称 Worker 只使用内存，同一 Git 树的 JavaScript Worker 却会从 Durable Object 存储读取并保存机器状态。 | 现行指南说明断开后保留最后状态。Rust Worker 按机器集合读写持久存储。已运行的核心测试序列化后重开，再以同一图标摘要更新，验证距接收 180,000 毫秒仍为 AFK，180,001 毫秒仍保留记录并标为离线。Cloudflare 部署未实测。[使用指南](../../examples/remote-status-bridge.md) · [存储适配](../../../examples/remote-status-bridge-worker/src/cloudflare.rs) · [状态回读](../../../examples/remote-status-bridge-worker/src/lib.rs) |
| A15 | 同一提交的另一处缺陷。旧的中英文 README 都称所选应用会排除在统计之外，产品已经支持匿名计时。 | 两种 README 现均说明后续记录保留时间和时长。已通过的 `anonymous_sources_share_one_interval_without_retaining_identity` 检查实际匿名表及记录，区间枚举另验证时长。文字对照逐份核对旧版本与当前文案。[英文说明](../../../README.md) · [中文说明](../../../README.zh-CN.md) · [存储用例](../../../crates/activity/src/data/repositories/anonymous_activity.rs) |
| A16 | `f4fa6786` 修复归档中的已删除代码链接。如 `storage-location-registry-execution-plan.md` 中的旧挂件链接，Git 两侧均查无目标文件，提交前仍可点击。 | 修复后归档以历史路径保留该条，本轮从两个实际 Git 树及当前归档复核。现行文档工具有区分基线旧断链、增加相同断链及被引用目标变更的用例，本机未执行 xtask。归档记录中的 615 条、修复 12 个旧锚点及余下的 603 条是另一轮全库检查结果。[归档样例](../../archive/storage-location-registry-execution-plan.md) · [差量用例](../../../tools/xtask/src/docs.rs) · [历史检查范围](../../archive/2026-11-18-documentation-governance.md) |

从仓库根目录运行 `python artifacts/repository-challenges-20261202/history/plugin_replay_control.py` 可重放 A12。旧宿主两次安装同一份临时签名的 Counter 后生成新实例，最初实例的点击被拒，第二个实例的点击成功。修复前一提交的 SDK 已新增一个字段，与它所带的宿主暂不同步。重放选用 `600ea874^` 的完整宿主、SDK 和 Counter，先用 Git 树哈希核对宿主与 `3e24fd11^` 逐字节相同，再隔离编译运行。`invariants/plugin_control.py` 从两个独立的 Wasm 构建目录验证现行正常包与更新包，先核对两者实际 Wasm 字节不同。

`python artifacts/repository-challenges-20261202/history/workbook_stream_control.py` 使用本地 npm 缓存重放 A13。相同目录的 `archive_docs_controls.py` 核对 A13 的原补丁及 A14 至 A16 的历史文字、生产分支和链接目标。它另将当前建表语句交给内存 SQLite，核对匿名事实仅有 UUID、时间边界和网页标记，实时所有权表只有 UUID。

### 关联身份、图标刷新与历史图例

| 发行条目及子行为 | 可区分的旧结果 | 当前入口和结果 |
| --- | --- | --- |
| L213，重启后保持关联，拒绝陈旧设置 | 在 `f115c11b^` 执行原 `verifyProcessMapperRuntime`，启动后多出子项。修复提交的原测试通过启动、刷新、读取失败后的重试、解除关联与保存时旧读取仍在途的顺序。 | 调用 `Classification::save_classification_rules` 同时设置父项和两个子项，使用空旧值重新关联被拒。关闭数据库并从同一文件创建新查询服务，概览只有父项，三段计时合计 360,000 毫秒。[关联和重开](../../../crates/activity/tests/contracts/classification_linked_history.rs) |
| L213，父图标及子项详情 | 原 `dashboardIconRuntimeCache` 在 `f115c11b^` 报告迟到的子项替换了父图标。使用本轮冻结的现行详情查询，三个记录名全部为 `Root alias`。 | 用三张像素不同的 PNG 验证按身份读取。概览请求只返回父图，父图缺失返回空，子图仍可读。父项详情的记录依次显示父别名、子项自定义名、另一子项的采集名；整日概览仍按父名和父键汇总。修复只改变按父项筛选的记录名称。[详情查询](../../../crates/activity/src/recording/history.rs) · [窗口记录列表](../../../apps/patina-ui/src/features/history/records.rs) |
| L276，超过 30 天的缓存及等待、失败、重试 | `875a950d^` 的存储查询只检查同一程序是否有行；元数据入口查到行就返回。原 SQL 对 30 天、30 天加 1 毫秒和 90 天的图标都跳过提取。 | 已有缓存距 30 天还差 1 毫秒时保留，达到阈值时刷新。真实会话入口不会等待被维护锁挡住的图标工作；在真实 SQLite 正在等待提取结果时仍能读到旧内容。提取失败、确认写入失败及退避的测试均保留旧图，成功重试能更新确认时刻并跨数据库重开。实际操作系统图标像素随安装状态变化，提取的结果在定向回归里由固定输入提供。[录制入口](../../../crates/activity/src/engine/tracking/active_session.rs) · [缓存用例](../../../crates/activity/src/data/tracking_runtime/icon_refresh_tests.rs) · [维护期间会话启动](../../../crates/activity/src/data/tracking_runtime/pool_lifecycle_tests.rs) |
| L276，应用与分类图例的名称和颜色 | `3e0b6674^` 原测试在分类模式返回应用名 `Cursor`，原修复提交通过。另在本轮冻结实现中保存名为 `design.exe`、颜色为 `#123456` 的合法类别。另一个同名程序的颜色盖过类别色，实际返回整数 3,516,062，预期 1,193,046。 | 一个 SQLite 案例核对程序和同名类别，另一个核对网站和同名类别。无冲突时窗口 JSON 维持旧格式；有冲突才携带对应类别颜色。旧格式可按原字段回读。GPUI 正常打开历史页，点击应用 → 分类 → 应用，核对每次交给真实图例组件的名称和颜色，并检查图例所在位置绘出的圆点。现行数据模型通过桌面进程的 JSON 消息传递，历史页内存缓存持有同一对象，备份和 Web Sync 数据库均无此字段。[颜色读取](../../../crates/activity-model/src/views/history.rs) · [网页写入](../../../crates/activity/src/recording/history/web.rs) · [真实图例切换](../../../apps/patina-ui/src/features/history/tests/mod.rs) · [窗口协议](../../../crates/desktop-protocol/src/lib.rs) |

从仓库根运行 `python artifacts/repository-challenges-20261202/history/linked_legend_controls.py` 重放两对原提交的 Node 用例及旧图标查询。`selected_visual_contracts.py` 命中 9 项缓存、2 项时间与录制边界、3 项关联与同名颜色用例及 1 项 GPUI 用例。原有网站历史契约和桌面协议另通过 1 项与 4 项。

## 本轮新发现的 CSV 往返损失

实际编码一个以单引号紧接等号开头的标题再解析，原实现会丢掉用户输入的单引号。因为防止表格软件执行公式也使用单引号，旧文件里这两种意图可能已有相同字节。现在写出这类原始文本时在保护字符前加一个空格。读取器先处理公式保护，再去掉字段外围空白，从而恢复原单引号。四个公式前缀在 v1.10.0 原读取器中均能读回。现行编码与解析对 20 种文本和三个字段逐项核对，包含中文、逗号、引号、换行以及单个或连续单引号。输入反例和正例分别见本地 validation-csv-prefix-before.log、validation-csv-prefix-final.log；旧版读写对照见 history/canonical_controls.py。本例单列为冻结基线后发现的缺陷。[CSV 写入、解析与回归](../../../crates/activity/src/data/import/canonical_csv.rs)
