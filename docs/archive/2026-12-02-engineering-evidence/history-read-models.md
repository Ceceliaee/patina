# 网页统计、分类与历史视图的回归核对

本页追查 24 条发行说明，涉及数据库写入、查询结果、分类草稿和窗口行为。历史提交与现行样例指向同一修复时，在中央登记表合并计数。[发行说明](../../../CHANGELOG.md) · [中央登记](history-defects.tsv)

## 离开后回来的两个时间边界

L1887 的原提交 `4b8f3519` 引入持久化的连续组起点。两次各一分钟的相同应用之间穿插另一个应用，间隔取 1、2、5 分钟，超过同次试验的普通合并阈值。用两版生产 TypeScript 的编译和时间线入口读取，父版本三组均不能按已存起点还原两分钟有效活动，修复版三组均可。现行文件库验收将间隔变为 4、12、30 分钟。每种分别写入相同和不同的组起点，六次从历史详情读回；相同起点的两段共计两分钟，不同起点各计一分钟。原发行说明另提及启动及刷新，单列这些消费入口。[当前历史分组契约](../../../crates/activity/tests/contracts/title_usage.rs) · [原连续跟踪专项](../../archive/tracking-continuity-and-effective-time-plan.md)

L2027 的 AFK 部分追到 `981b57ef`。取两个已知末次输入时刻，分别经过 300 秒、300.001 秒、一小时和一天再观察到 AFK。父版生产钩子一律从恢复时刻减去配置的五分钟，八组仅两组还原了真实末次输入；修复版用系统空闲时长回溯，八组全部还原。现行录制器另测五秒的较短边界，共十组。这个对照覆盖已收到系统空闲时长的决策，真实系统睡眠、锁屏通知及健康线程另有各自的证据。两组旧实现与数据在本地 `history/continuity_controls.py` 和 `continuity-controls.json`。[当前 AFK 转换契约](../../../crates/activity/src/engine/tracking/transition.rs)

## 真正重现的重复计时

第 332 行对应 `017dc0a8` 与 `dafd983a`。在真实文件库生成 64 种组合，包括同一浏览器来源的交叠、完全相同的重复记录、中间有空档的两段，以及第二个独立来源与第一个同时活动。期望值用每个来源各自占用的一秒格计算，同一格同一来源最多计一次。每组分别调用正式历史总览、选定网站详情和趋势，核对小时合计、网站汇总、详情记录时长及趋势共 256 个输出。[生成用例](../../../crates/activity/src/data/web_range/property_tests.rs)

现行实现通过全部组合。在冻结源码的隔离副本里，仅换回 `017dc0a8^` 原有的 `aggregate_segments`，两个同来源的区间 [0,2)、[1,3) 就让趋势返回 4,000 ms；小时、网站及详情仍为 3,000 ms。把冻结实现放回同一个隔离工程后全数通过。两个 Release 对照及本轮开发构建使用相同生成器。该性质覆盖有效时长，像素位置和触控状态另有各自的验收。

## 逐项结论

| 原行 | 现行证据与适用范围 |
| --- | --- |
| 254 | 两个文件库分别经历普通重开及正式 v28→29 升级。删除有历史和残留设置的域组后立即重读并重开，卡片始终消失，独立兄弟域的排除配置保留。按应用和域分别拒绝新写入后仍无记录；只有获准的新访问重建卡片，唯一具名记录包含新时间及标题。[删除与重访用例](../../../crates/activity/src/data/classification_deletion.rs) · [当前规则](../../product.md) |
| 255 | 在真实文件库对根域、一个组内域和一个独立兄弟域分别取有/无历史，共八种。正式分类接口预览被独立选中的完整根域，确认再删除并重开；根域没有历史时也始终保全所有兄弟域。旧故障 `cbddd4f8` 修复了 React 卡片把无历史主项回退到第一个成员的路径。此处归为有现行复现；当前界面的组删除另用组身份。[正式分类入口](../../../crates/activity/src/recording/classification.rs) · [组与独立域用例](../../../crates/activity/src/data/classification_deletion.rs) |
| 256、307 | 本轮补回分类删除成功时缺少的历史清理提示。无头 GPUI 操作真实网站卡片，检查全局标题关闭时控件禁用，快速确认两次只发一次写入，失败后保留重试按钮，成功时只发一条本地化反馈且搜索框获得焦点。再注入刷新失败并重试，旧卡消失。另一个用例拒绝保存应用草稿，保留焦点和相同修改直至重试成功。[窗口用例](../../../apps/patina-ui/src/features/classification/tests/mod.rs) · [提示实现](../../../apps/patina-ui/src/features/classification/mod.rs) · [标题契约](../../../crates/activity/tests/contracts/title_usage.rs) |
| 332 | 64 个生成组合及旧函数反例通过本页上节所述对照，登记为性质。 |
| 333 | GPUI 样例分别验证同一组的有效时长、跨组穿插、按分类截断轨道，以及分钟主要活动只占真实参与区间。另有精确断言验证缩放区间内的空档。归为有现行固定复现。[活动组](../../../apps/patina-ui/src/features/history/records.rs) · [时间轴轨道](../../../apps/patina-ui/src/features/history/timeline.rs) |
| 418 | 真实 GPUI 分类页先取得完整规则，再取得图标。两张卡都在图标就绪后才出现；改名、确认保存、回读逆序规则、图标再就绪四个阶段，保留新名称、已解码图标、分类色以及两张卡的位置。原 JS 测试在修复前因依赖接口不同退出，未计为旧版本行为反例。[分类页与用例](../../../apps/patina-ui/src/features/classification/tests/mod.rs) · [原版本对照](history-controls.tsv) |
| 548 | 从 Web Sync 请求完成鉴权后调用的正式摄取函数，向四个真实 SQLite 文件分别送入同一网页。应用或域名单独排除、两者都排除时，新增事实只有一条匿名网页记录；均允许时只有一条具名记录，保存指定域、URL 和标题。另有原生排除立即生效及重新启用用例。匿名活动仍纳入合计属于现行政策。[摄取用例](../../../crates/activity/src/engine/web_activity/mod.rs) · [原生开关](../../../crates/activity/src/engine/tracking/runtime/loop_state.rs) · [现行政策](../../product.md) |
| 549，分类分项 | 直接重跑原修复 `3a383953` 的 SQLite 用例，沿用旧 schema、八类设置筛选、原始种子和断言，仅替换测试运行时与存储模块路径。两次通过正式 `prepare_pool_schema` 后分类设置仍逐项相等。这是原有内存库的反复启动准备；UI 首次读取与磁盘断电仍超出该样例。归入现行固定复现。[开库准备](../../../crates/storage/src/sqlite_pool.rs) · [当前分类载入](../../../crates/activity/src/data/repositories/category_management.rs) |
| 577 | 原始 JS 用例在无修复的 `524787ad^` 失败，在 `524787ad` 通过。现行文件库生成 16 种 70–240 ms 的不同标题、重复标题、空档、无标题记录组合，各查询总览和选定网站详情，逐条比对时段、标题明细和外层合计；32 次正式查询全部通过。[现行性质](../../../crates/activity/src/data/web_range/property_tests.rs) · [原版本对照](history-controls.tsv) |
| 611 | 无头 GPUI 在正式存储资料回复前读取安装和数据目录按钮，均为禁用；回复后按钮均可用，尺寸相同，悬停显示打开目录。Web Sync 帮助的数据契约覆盖四个语言的安装步骤、商店标记和动作链接。[存储页用例](../../../apps/patina-ui/src/features/settings/storage/feedback_tests.rs) · [指南数据契约](../../../crates/activity/tests/contracts/services.rs) |
| 639 | 网页功能关闭时返回已保存的两种分类模式，历史数据就绪后两者均保持选中；也检查网页可用、失败和显式选中的分支。主窗口相隔两秒再次发出同一提示后仍只显示一条，新的到期时间生效，随后消失。[历史页用例](../../../apps/patina-ui/src/features/history/tests/mod.rs) · [主窗提示用例](../../../apps/patina-ui/src/windows/main/tests/mod.rs) |
| 670 | 时间轴用例验证按窗口截断和跨空档合并后的首末时刻与实际时长，分钟概括保留真实参与区间，并检查 15:42、23:59 和日末 24:00。当前轨道保留 12 秒活动。旧版固定隐藏不足 30 秒的规则、采用尖角的悬浮层已由可见短活动和锚定的圆角文字提示替换。[时间轴与样例](../../../apps/patina-ui/src/features/history/timeline.rs) · [现行提示](../../../crates/quietpro/src/controls/tooltip.rs) · [显示规范](../../ui.md) |
| 671 | 旧版亚秒显示 `0m` 已由现行界面规范替换为 `0s`；现有边界用例逐项覆盖 0、999、1,000、59,999 及 60,000 ms。历史时间轴继续采用 24 小时的 `%H:%M`。旧精度约定归入退役，时间格式分项仍有现行消费者。[显示规范](../../ui.md) · [时长样例](../../../apps/patina-ui/src/features/format.rs) · [时间标签](../../../apps/patina-ui/src/features/history/timeline.rs) |
| 706 | 无头数据页先选中两个应用，再输入无匹配文本及大小写不同的单项匹配，两次清空后列表完整恢复，两项仍选中。各步骤验证真实列表尺寸及位置不变；两个首屏回复独立控制呈现，部分回复不能替换原页面。[数据页用例](../../../apps/patina-ui/src/features/data/tests/mod.rs) |
| 707 | 在 860×600 的历史窗口，08:00 的分类提示高 68 px，顶部比图表上沿高 37.5 px。本轮将可滚动提示的高度限制为绘图区可用高度，宽度最多占未指向的半幅。修复后在 1080×720 和 860×600 分别悬停 08、11、12、18 点，八次均位于图内、避开当前柱、底部保持 4 px。今天页另一次正午悬停也通过。[共享小时图](../../../crates/quietpro/src/controls/hourly_chart.rs) · [历史页](../../../apps/patina-ui/src/features/history/tests/mod.rs) · [今天页](../../../apps/patina-ui/src/features/today/tests/mod.rs) |
| 1081 | 在相同 v1.1 真实 schema 上分别运行 v1.0.1 与 v1.1.0 用户清理 SQL，打开或关闭外键，执行两次并重开。旧实现四组仅一组通过，修复后四组全部通过。现行正式 Cleanup 对六个支持天数各运行两次，重开核对会话、标题样本及标题报告，只保留 60,000 ms 的目标标题。`d81cfe7e` 已删除独立的一键清标题入口。关闭采集继续保留已有标题。旧、新原值存于本地 `history/cleanup-title-controls.json`。[现行用例](../../../crates/activity/tests/contracts/storage/title_evidence.rs) · [清理事务](../../../crates/activity/src/data/user_data_maintenance/history.rs) |
| 1280 | 文件库中两条大小写不同的程序名合并为 120,000 ms 的一条趋势；预览并确认删除后，原查询服务及重开所得服务均只返回无关应用的 60,000 ms。在无头数据页先打开目标趋势，再通过正式客户端完成应用删除并回访，旧卡不会从缓存出现，取得新回复后只显示另一个应用。[实库用例](../../../crates/activity/src/data/classification_deletion.rs) · [数据页用例](../../../apps/patina-ui/src/features/data/tests/mod.rs) |
| 1340 | 用两个发行标签的原始单应用重置回调测试正在编辑目标或兄弟应用两种情况。v0.6.8 两组均残留草稿或编辑快照，v0.7.0 两组均清除目标的名称草稿、快照和编辑标记，同时保留其他应用。v1.2.0 的 `482c5948` 一并移除按钮和回调。现行 GPUI 提供单字段编辑和页面取消。原值见本地 `history/reset-override-controls.json`。[现行草稿](../../../apps/patina-ui/src/features/classification/mod.rs) |
| 2025 | 在活动的主窗修改应用卡片，分别发送三次普通录制变化与暂停变化。窗口期间没有重新取分类或写草稿。离开时仍弹出未保存提示，拒绝第一次保存后仍保留原卡焦点和同一份修改，第二次保存成功才切页。现行录制通知按事件类型路由，与触发活动的截屏软件名称无关。[窗口路由](../../../apps/patina-ui/src/windows/mod.rs) · [交互用例](../../../apps/patina-ui/src/features/classification/tests/mod.rs) |

从仓库根运行 `cargo test --locked -p patina-activity --lib generated_web_intervals_agree_across_overview_history_and_trends` 可复验现行性质。本地 `artifacts/repository-challenges-20261202/history/` 保留 `read_model_controls.py`、`classification_replays.py`、`deletion_fixture.rs` 及具名正例的逐项结果。旧 React 用例与现行 GPUI 测试分别登记。[原版本验证](history-legacy.tsv)

## v1.10.0 分类资料接管

用例从已留存的 v1.10.0 ZIP 取出 27 版 SQLite 数据库，写入合成的旧分类设置和七条大写进程名的 60 秒会话，正常接管并两次冷开。每次都从分类目录和「今日」查询核对名称、归类、时长，并通过正式服务保存。可在仓库根运行 `cargo test --locked --offline -p patina-activity --test contracts released_category_references_survive_adoption`。修前与修后输出见本地 `history/category-handoff-before.txt`、`history/category-handoff-after.txt`。[发布库夹具](../../../crates/test-support/fixtures/patina-1.10.0.zip) · [接管与交互用例](../../../crates/activity/tests/contracts/classification_handoff.rs)

| 发行行 | 验收结果 |
| --- | --- |
| 334 | 旧版 `afee5227` 的断言可区分父提交与修复。现行「今日」把观察到的 `ONE.EXE` 与小写规则键合为一项。以返回的键改名后，原中文分类保留；再改分类后，新名称仍在。分类目录的颜色字段均保留。现行快捷改名成功后关闭弹层并刷新，「分类规则已更新」是已退役 React 提示。[今日快捷操作](../../../apps/patina-ui/src/features/today/apps.rs) · [历史对照](history-controls.tsv) |
| 576 | 原树在接管后仍给出截短的现代 ID，只有一个完整定义时亦然。修复后可用全长 ID 保存、重开；完整引用保持原值。两个同前缀或无匹配时，保留原引用，报表显示未分类，保存无效草稿被拒。合并完整类别时，另一条从未改过的截短引用也跟随迁移，其禁止采集标题的设置保留。[历史修复](../../archive/issue-32-custom-category-id-repair-plan-2026-07-05.md) · [分类读取](../../../crates/activity-model/src/classification.rs) · [合并事务](../../../crates/activity/src/data/repositories/category_management.rs) |
| 1052 | 原树把中文的双层和四层转义原样作为分类引用，与库中已定义的单层 ID 不相等。修复后，这三种输入都指向同一已定义的「中文」分类，重复保存和再次打开仍只有一项，SQLite 中的应用引用均为同一个单层 ID。旧设置里无效的百分号后跟原生汉字仍能显示。[分类读取](../../../crates/activity-model/src/classification.rs) · [分类保存](../../../crates/activity/src/recording/classification_rules.rs) |
| 1339 | 从当前分类目录清空名称覆盖，保存后关闭并重开文件库，显示名恢复为会话原有的 `Observed name`，单独设置的办公室分类和颜色仍在。接着把分类恢复到默认，名称保持，分类为未分类。旧映射器的有覆盖、无覆盖两条读法另在 v1.10.0 原测试通过。[现行规则读写](../../../crates/activity/src/recording/classification_rules.rs) · [原测试登记](history-legacy.tsv) |
