# Patina 责任域不变量与反例

2026-12-02，以 `51ba0746874777bfa349515e7f83a346806447d5` 加冻结工作树为起点。下列证明只对写明的状态、操作与外部假设成立。“已反驳”给出能观察到不同结果的输入。“未决”列出具体缺口。测试结果单独登记。[全仓执行方案](../2026-12-02-repository-wide-engineering-challenges.md)

## 1. Windows 探测与录制

**已证明，启动恢复不会仅凭心跳延长具名会话。** 设未关闭会话始于 `s`，开库时刻为 `n`。无活动会话时直接返回。有活动会话时只读取最后成功采样 `a`，当且仅当 `s ≤ a ≤ n` 取 `a`，其余取 `s`。因此单独改变心跳不能改变截止。写侧即使心跳落库，也须成功采样且保存成功才推进独立的采样标记。最小反例针对“心跳就是活动”这一推断，设 `s=10`、心跳为 18、重开为 20 且无采样，实际截止为 10。前提是戳属于该资料、写入者遵守上述约定。探测到的窗口是否确实代表人的参与仍取决于 Windows 观测和活动策略。[采样写入](../../../crates/activity/src/engine/tracking/runtime/loop_state.rs) · [启动恢复](../../../crates/activity/src/engine/tracking/startup.rs) · [截止函数](../../../crates/activity-model/src/tracking/contracts.rs)

**已证明，名称或图标探测因空闲退出时，不会丢弃已经递交给通道的请求。** 调用方在同一通道锁内提交请求，等待答复、超时或断开后才释放锁。通信线程等待 60 秒没有收到请求，必须取得该锁、确认当前仍是自己持有子进程句柄对应的 PID，才能标记 `idle_closing`。如果调用方先持锁，空闲分支继续接收。如果通信线程先标记，下一次调用先确认旧子进程及通信线程均已退出，再创建替换进程并发送请求。未确认退出时停用通道并返回错误。已经发送而未获得有效答复的请求按失败处理，不自动重发。前提是 Windows 进程句柄在持有期间稳定、锁与消息通道遵守互斥和交付约定。两轮真实 60 秒空闲后均能再次读取名称与图标；另一次同负载的三角色进程树采样少 4 个线程、283 个句柄、4.85 MiB 私有提交。[请求及替换顺序](../../../crates/windows-integration/src/windows/native_probe.rs) · [空闲、退出与线程回收](../../../crates/windows-integration/src/windows/native_probe/process.rs) · [实际验收](../../../crates/windows-integration/src/windows/native_probe/acceptance/metadata.rs) · [读数和冷启动代价](performance.md#名称和图标在长期空闲后的资源与响应)

## 2. 领域模型、查询与分类

**基线反例，时钟回拨和设置读取失败都能延长旧的标题许可。** 在 90,000 ms 缓存空闲阈值 120 秒、允许标题，随后在 SQLite 改为 240 秒、禁用标题，再按 40,000 ms 读取同一代设置。基线回读 `(120, true)`，修复后为 `(240, false)`。另以成功读取的禁用规则开始，等缓存到期、让设置表暂不可读、恢复表并立即重试。旧结果为 `(true, true)`。现行路径只在 `0 ≤ 当前时间 − 读入时间 < 5 秒` 时复用值；读取出错时本次禁用标题，下次从库重读。两种持久许可分别验证恢复后得到自己的决定。这里的观测值为实际采样器的许可判断。[判断与反例](../../../crates/activity/src/engine/tracking/runtime/loop_state.rs)

**已证明，提交删除时不能悄悄扩大用户确认的对象集合。** 在同一 SQLite 事务中重新计算影响对象、成员、关联和提醒。预览不执行删除。提交时结构不相等即返回冲突，相等才把该集合交给删除分支。后续语句失败时事务未提交。因此在支持 SQLite 快照隔离和原子提交的存储上，预览后新加入一个成员会导致重新确认。该命题涉及对象身份，已确认域名在同一期间新增了一条记录仍属于该域名。主动恢复旧备份、新活动重新产生历史分别遵循恢复和采样契约。[删除事务与反例](../../../crates/activity/src/data/classification_deletion.rs) · [产品边界](../../product.md)

**已证明，在相同快照和截止下，排行时长等于该行展开区间的时长之和。** 固定资料、时区、活动截止、归属与标题别名，并假设时长可用现行整数表示。一般路径为每个分组的 `TitleRun` 调用一次回调。排行按归属与标题求和、计数；展开取同键的各段。下列条件说明原生快速查询也满足此命题。跨两次读取有新数据，或系统名称别名在此期间改变时，两个结果可以不同。[两种查询](../../../crates/activity/src/recording/titles.rs)

1. 展示标题只去除首尾留白和已识别的应用名后缀，结果是原字符串中的连续子串。SQLite 用同一个原始标题和时间范围做字面子串匹配，故能产生该标题的原生样本与精确导入会话均入选。超过 128 个候选时，额外取得的第 129 行触发完整查询，不使用截断结果。之后两条路径检查相同的追踪资格、实际来源与统计所有者。[候选 SQL](../../../crates/activity/src/data/repositories/sessions/read.rs) · [标题规则](../../../crates/activity-model/src/window_titles.rs)
2. 只要有一个符合归属的精确导入标题能够匹配，就回到完整查询，让原生及匿名事实裁剪导入段。其余情况下，能贡献该标题的都是原生样本。优先级函数原样保留每个正长原生区间；其他来源不能把它截短。两条路径在同一会话上取相同的样本、别名及时间交集，切至相同的本地日界。[来源优先级](../../../crates/activity-model/src/activity_read_model.rs) · [日期和会话分组](../../../crates/activity/src/recording/timeline.rs)
3. 普通分组只会在同一天、同一原始程序的同一个会话组内合并同标题段。快速路径若在同日同程序得到第二个匹配段，即返回普通分组；因此直接返回时每组至多一个该标题段，其时长就是两端之差。相同首尾的排序冲突也走完整路径。文件库测试以 151、129、128、127、1 个候选保留最后一条真匹配，分别核对 1 次、5,000 ms 和展开的起点；另有相邻采样、来源归属、别名及匿名时间压过精确导入的用例。[文件库用例](../../../crates/activity/tests/contracts/title_usage.rs)

## 3. SQLite、资料搬迁与备份恢复

**已证明，资料搬迁中的程序级失败不能使唯一原库先被删除。** 前提为原库可读且无外部写者，正常文件系统遵守硬链接、刷新和替换语义。准备时以只读连接复制，检查候选库完整性并刷新，然后建立目标路径。目标冲突或复制失败返回旧库或错误。成功分支先保存新位置，随后才尝试移除旧库。删除失败最多留下副本。新版本迁移账本在修复前被拒绝。整盘损坏、两块介质同时失效，以及断电时硬件未兑现刷新不在该证明中。[搬迁顺序与位置指针](../../../crates/storage/src/location.rs) · [schema 守卫](../../../crates/storage/src/sqlite_pool.rs) · [搬迁与旧库契约](../../../crates/activity/tests/contracts/storage/migration.rs)

**已证明，快照合并发生提交前错误时，目标业务表不会部分更新。** 准备阶段在解出的候选库按其自身证据封口。读取各数据域完成后，目标侧的导入、匿名、专注及提醒等写入都借用同一事务，任何中途错误跳过唯一的 `commit`。对匿名事实，重复同一 UUID 执行 `ON CONFLICT(id) DO NOTHING`，有冲突时保留目标值。这项身份规则不能推广到不同旧快照里无持久身份的提醒。前提是正常 SQLite 原子提交、快照格式受支持。[合并事务](../../../crates/activity/src/data/backup/snapshot/restore.rs) · [匿名 UUID](../../../crates/activity/src/data/repositories/anonymous_activity.rs) · [晚失败与旧提醒用例](../../../crates/activity/src/data/backup/snapshot/merge_tests.rs)

## 4. 自动导出与自动备份

计划导出、Tai/TaiX 转换和用户指定目标的手动导出对已有文件有不同约定。三者的成功、失败、并发和重试证据见[文件发布对照](history-archives.md#三种文件发布约定)。

**基线已反驳，候选已证明，同名导出只能由一个写者发布。** 基线 Windows 分支分两步操作。A 检查目标不存在，B 在目标写入自己的字节，A 随后调用 `std::fs::rename`。在 Windows 临时目录按此顺序调用冻结函数，A 返回成功，最终内容是 A，B 的内容消失。两位写者、一个目标、一次交错即可推翻原命题。候选由一次不带替换标志的 `MoveFileExW` 完成，源与目标在同目录。对任意两个不同暂存文件，在 Windows 文件系统兑现同卷移动语义的前提下，先成功者占有目标，后一调用无法替换它。调用前的目标检查仅选择任务流程。恢复 `validated` 时核对已发布文件的大小与摘要。匹配才能补记成功，异内容构成冲突，任务不会自动重试该冲突。其他程序在成功后主动删除或改写目标不属于本承诺。[发布、恢复与并发回归](../../../crates/activity/src/data/scheduled_export/runtime.rs) · [账本转换](../../../crates/activity/src/data/repositories/scheduled_export.rs)

**已证明，从正常创建的 WebDAV 任务记成功，曾发生完整回读校验及索引发布。** 在 `execute_webdav_run` 中，成功只从 `indexed` 写入，前一阶段须等索引发布成功。`remote_verified` 来自 `uploaded` 的回读大小和摘要校验。失败在记下一阶段前返回。崩溃后从持久阶段恢复。同一远端对象在未来仍存在、远端永久可用以及第三方同时修改索引后的服务端一致性，依赖存储服务。[WebDAV 阶段转移](../../../crates/activity/src/data/scheduled_backup/runtime.rs) · [备份承诺](../../architecture.md#备份与恢复)

## 5. 桌面宿主与窗口协议

**已证明，旧窗口的迟到消息或查询回复不能投递进新窗口的通道。** 每次启动子进程分配新代次，读取线程将代次附在消息和断开事件上。宿主仅处理当前代次，旧消息落入忽略分支。派发时捕获当时窗口的发送端，完成后写回同一发送端。即使新窗口复用了请求编号，也有另一条管道。前提为进程管道隔离、宿主代次未回绕。已受理的旧写请求可能产生真实业务效果，此处只证明消息投递。[窗口代次与分派](../../../apps/patina/src/window_process.rs) · [按编号唤醒等待者](../../../apps/patina-ui/src/client/mod.rs)

**已反驳，“关主窗始终续录”。** 在关闭后退出的设置下，单个 `MainClosed` 即退出宿主循环。启用后台运行时，相同事件清除主窗句柄后继续循环。匹配的 `Idle` 可释放窗口进程，所持的录制器由宿主退出流程关闭。是否获得新的有效活动样本还依赖外部前台状态。[关闭路径](../../../apps/patina/src/window_process.rs) · [录制器生命周期](../../../apps/patina/src/lib.rs)

## 6. 界面、QuietPro 和 Windows 补丁

**已证明，带草稿时取消离开会保留草稿，并尝试还原原焦点。** 设置或分类页有未保存编辑时，`request_leave` 记录目标和原焦点后提前返回。重复离开沿用现有提示。继续编辑取走提示并在句柄存在时恢复焦点。这条路径没有切页、关闭、重置或放弃草稿的调用。前提是期间未另行提交、原焦点仍存活。原来没有焦点时无法还原一个具体控件。[主窗离开状态机](../../../apps/patina-ui/src/windows/main/mod.rs)

**已证明，给定同一可用 HWND 和同一屏幕原点，辅助功能的窗口偏移可逆。** 辅助功能矩形把客户区原点加到节点坐标，屏幕命中点减去同一原点。相加相减还原同一点。窗口已销毁时，原点查询将无效句柄转换为“元素不可用”。这不能推出所有缩放、取整和跨屏 DPI 变更下的绘制与输入都相同。后者未决，界面维护者须在同一帧实际采集节点、指针和物理像素，并覆盖缩放切换。[边界与命中](../../../vendor/accesskit_windows/src/node.rs) · [客户区原点](../../../vendor/accesskit_windows/src/util.rs) · [窗口缩放](../../../apps/patina-ui/src/windows/main/scale.rs)

## 7. Web Sync 接收与远程状态桥

**已证明，在单一有效原生区间、时间顺序正常、无中途回溯的匿名写入序列中，网页是桌面时间的子集。** 接收端先检查追踪代次、来源、前台活动和新鲜度。匿名写入只携带时刻和网页标志。持久行只有独立 UUID、起止、观察截止和网页标志。归纳基为空集或一条起始行。相同标志的观察只推进末次观察。重复同刻不变。切换在同一事务中于同刻截断前一行、创建后一行。停止结束开放行。唯一开放行索引防止同时存在两个开放区间。每次操作后所有正长区间保持相邻或分离，网页行是这些区间的一部分。采用 SQLite 正常事务、单一录制链，以及浏览器扩展正确报告同进程内的聚焦标签。任意多个不同来源的旧记录可以重叠，不能推广为全库每小时至多 60 分钟。[接收资格](../../../crates/activity/src/engine/web_activity/mod.rs) · [事实及性质测试](../../../crates/activity/src/data/repositories/anonymous_activity.rs) · [唯一索引](../../../crates/storage/src/schema.rs) · [协议边界](../../web-sync-protocol.md#活动资格与有效截止)

**有限穷举。** 从 `[0,1)` 的匿名桌面开始，在时刻 1、2、3 各选择无上报、桌面、网页、同刻重复网页、同刻网页再桌面、停止之一，最后在 4 封口。实际仓储方法逐条落入临时 SQLite。独立期望为四个单位区间分别记录空、桌面或网页，对每一格检查正好有预期种类和数量的生产行。覆盖全部 216 条序列、864 个格子，含零长分段、停后重新观察和重复停止。它验证持久行占用，不模拟 Windows、HTTP 或快照恢复。[有限模型与现有截止用例](../../../crates/activity/src/data/repositories/anonymous_activity.rs)

**基线已反驳，原生空闲截止可以早于最后一次网页切换。** 最小反例是在 0 开始统计桌面、5 切换为网页、随后从最后输入得知应在 3 截止。冻结的 SQL 留下桌面 `[0,5)` 和网页 `[5,5)`，多计 2。真实写入路径同样可达。测试先恢复一条时间重叠的独立匿名事实，再让被排除的浏览器通过 Web Sync 正常上报一个页面。上报本身没有键鼠输入。2.5 秒后 Windows 样本报告已空闲 180.5 秒，原生转换计算的截止早于上报 178 秒。旧实现恰好多计 178 秒。测试调用接收、落库、原生转换和区间读取入口，Windows 样本为合成输入。[网页接收](../../../crates/activity/src/engine/web_activity/mod.rs) · [回归用例及 45 秒网页授权到期分支](../../../crates/activity/src/engine/tracking/runtime/anonymous_cutoff_tests.rs) · [原生转换](../../../crates/activity/src/engine/tracking/transition.rs)

**候选已证明，每个本次录制产生的匿名分段都受原生截止约束。** 迁移 29 以空的 UUID 主键表起步。新建本地段和登记 UUID 在同一事务内，心跳沿用已有段，网页报告结束或授权到期保留登记。给定有效原生截止 `c`，每个已关闭的登记段 `[s,e)` 取 `[s,max(s,min(e,c)))`，开放段按对应截止封口。事务成功时清除登记，任何 SQL 失败都回滚。具名会话开始也在同一写事务结束匿名录制。小时投影按原有更新触发器同时使旧、新范围失效。查找逐个使用匿名事实的 UUID 索引。100 次同类观察只有一个登记，再切换 100 次共有 101 个，进入具名会话归零。单次录制期间的空间随实际分段数增长。[写入与截止](../../../crates/activity/src/data/repositories/anonymous_activity.rs) · [迁移与具名边界](../../../crates/storage/src/schema.rs) · [回滚、索引与登记数量](../../../crates/activity/src/data/repositories/anonymous_activity/live_tests.rs) · [投影前后结果](../../../crates/activity/src/data/activity_read_model/hourly_contract_tests.rs)

**旧记录的归属不能从区间推断。** 同样的 `[0,5)` 桌面事实既可能是本次本地切段，也可能是另一个来源合并进来的事实。迁移对原库已关闭记录保留原值，备份合并只导入事实。重启、替换与合并候选按来源观察封口并清除旧登记。新录制即使遇到更早的截止，也只修正自己的登记段。第二个有限模型在 3 个切换时刻穷举 8 种网页标记与 6 种最终截止，逐格核对共 240 格，含网页结束后重新进入和零长区间。证明依赖原生截止与同一录制期对应、唯一开放段约束和 SQLite 事务，不覆盖第三方直接更改数据库。[旧库迁移验收](../../../crates/storage/src/sqlite_pool/bootstrap.rs) · [两种恢复方式](../../../crates/activity/src/data/backup/snapshot/merge_tests.rs) · [文件库重开与有限模型](../../../crates/activity/src/data/repositories/anonymous_activity/live_tests.rs)

**已证明，示例 Worker 的离线判断使用收件时间。** 接收快照时保存 Worker 时钟 `r`。展示时用饱和减法，差值大于 180,000 毫秒才置离线。因此 `r+180000` 与 `r+180001` 分处两侧，改变发送方采样时间本身不会改变该判定。假设同一机器状态能在 Worker 存储中读回，实际部署时钟与网络是外部条件。示例对无图标输入可保留旧图标。[示例状态机](../../../examples/remote-status-bridge-worker/src/lib.rs) · [桥接协议](../../examples/remote-status-protocol.md)

## 8. 插件宿主、SDK 与预装工具

**已证明，旧安装实例的通知动作无法修改重装后的计划。** 安装激活分配新的 UUID 代次，将其写入通知与记录。说明或执行动作前，`current` 同时比较插件 ID、代次、待移除标志和清单身份。过期通知在进入任务派发前失败。卸载先标记待移除并清掉通知和时钟，再按清单 ID 和能力清理所属数据库。重试使用同一待移除记录。依赖 UUID 无碰撞、宿主独占记录与默认数据提供者按插件 ID 隔离。第三方提供者的任意实现不在范围内。[宿主安装与卸载](../../../crates/plugin-host/src/lib.rs) · [通知门槛](../../../crates/plugin-host/src/notification.rs) · [桌面数据绑定](../../../apps/patina/src/bundled_tools.rs)

## 9. 更新器、安装与发布工具

**已证明，经应用内更新入口启动安装时，候选经过再次验证。正常替换以本次干净退出凭据为条件。** 下载并验证后才进入 Ready。调用安装时再次检查状态，持只读且限制写入与删除共享的文件句柄复验，随后启动同一安装路径并传本次暂存目录的退出凭据。只有启动成功才转入 Installing。宿主先停止工具、维护与录制，错误会提前返回。正常退出才写 `clean`。带更新 PID 的 NSIS 分支在能取得进程句柄时等待退出，并且必须读到值为 `clean` 的凭据。前提为可信发布配置、操作系统文件共享与暂存目录完整。手动安装路径有单独条件。真实升级后的首次登录和用户资料就绪仍须 Windows 生命周期验收。[安装前复验](../../../crates/updater/src/service.rs) · [宿主退出](../../../apps/patina/src/lib.rs) · [安装条件](../../../packaging/windows/patina.nsi)

## 10. 本地化与翻译

**已证明，能成功导入的消息分支保留每个占位符的出现次数，可改变顺序。** 工作簿读取拒绝缺行、重复 ID、未知 ID、指纹及不可编辑列变化。`materialize` 按原消息树逐分支读取译文，`pattern` 比较排序后的占位符序列。因此两个相同参数只保留一个会失败，重排则不影响计数。该结论涵盖译文和参数，不涵盖将译者疑问列写入运行时资源，亦不能证明词义翻译正确。单元 ID 唯一且使用对应版本的翻译契约是前提。[工作簿解析](../../../tools/xtask/src/i18n/workbook.rs) · [消息重建](../../../tools/xtask/src/i18n/kit.rs)

**已证明，桌面和插件有各自的回退顺序。** 桌面消息先计算选中语言，缺失或求值错误时再计算源语言，仍失败返回键名。插件在英语表上依次覆盖语言及逐级更具体的标签，某键由最后命中的表提供。插件 SDK 对剩余缺键返回键名。依赖有效的 catalog 以及已编译入二进制的 ICU 复数规则。[桌面格式化](../../../crates/i18n/src/lib.rs) · [插件选词](../../../crates/plugin-host/src/locales.rs) · [SDK](../../../crates/plugin-sdk/src/lib.rs)

## 11. 仓库工具、GitHub 配置与构建

**已证明，具名 Windows 验收在当前单目标、真实 libtest 摘要的调用方式下不能因零命中而通过。** 脚本先检查 Cargo 退出码，再检查成功摘要中的通过数。`--exact` 要求等于 1，组过滤要求至少 1。没有摘要也抛错。前提是执行单一测试目标和可信的标准输出。汇总数量不能单独保证测试断言有效。[PowerShell 验收入口](https://github.com/Ceceliaee/patina/blob/bf41da2fe3a68b6f390fd6aef069f10f47ee3c9a/.github/scripts/native-test.ps1) · [CI 调用](https://github.com/Ceceliaee/patina/blob/bf41da2fe3a68b6f390fd6aef069f10f47ee3c9a/.github/workflows/verify.yml)

**已证明，接受的发布候选绑定精确提交。** 校验源码要求同仓、main、push、对应 Verify 工作流、完整 SHA、完成且成功，同时检查该次尝试的全部作业及六个具名作业。任一条件不符则返回错误。发布构建依赖该作业输出的提交并据此 checkout。前提为可信 CI、GitHub API 和底层 Git 内容寻址，无法据此证明一台用户机器的安装结果。[提交与作业门槛](../../../tools/xtask/src/release/gate.rs) · [发布工作流](../../../.github/workflows/desktop-release.yml)

## 12. 公开文档、示例和许可证

**已证明，文档差量检查不会以“旧文档原有错误”为由豁免新增的同文同目标断链。** 检查器对本文件内相同原始引用按出现次数累计。只有基准树文件已存在、原次数不少于当前次数、目标在基准中也坏才可豁免。因此把同一个坏引用从一次增为两次，第二次必报。基准中本来有效的入站引用也不能豁免。前提是 Git 基准可读，文件和语法在检查器能枚举、解析的范围内。外部网址直接跳过。[检查器](../../../tools/xtask/src/docs.rs) · [基准树判定](../../../tools/xtask/src/docs/baseline.rs)

**已核对源码与署名入口。** 中文 README 的源码运行入口指向贡献指南，Cargo 别名交给 xtask，开发命令向子进程传开发资料父目录。默认使用开发目录。显式传入父目录可改变目的地。因此“任何环境均与正式资料隔离”不成立。仓库 MIT、QuietPro 使用的 Lucide 许可与 Windows 补丁自带许可有独立文件。公开商店可用性、新机依赖安装、第三方代码逐行的归属仍不能由内部链接检查证明。[公开指南](../../../README.zh-CN.md) · [开发入口](../../../tools/xtask/src/dev/mod.rs) · [仓库许可](../../../LICENSE) · [Lucide](../../../crates/quietpro/assets/LICENSE-Lucide) · [Windows 补丁许可](../../../vendor/accesskit_windows/LICENSE-APACHE)

## 复核与适用范围

从仓库根执行下面的命令可单独检查本次改动。另以工作区 `artifacts/repository-challenges-20261202/invariants/` 下的 `verify.py` 记录具名通过结果，`export_control.py` 与 `cutoff_control.py` 从冻结的工作树 ZIP 读取原函数或 SQL，在临时文件和内存 SQLite 上重放两个反例。并发导出对照在原有存在性检查与改名之间写入另一位发布者的数据，随后调用原有改名操作，没有修改原仓库。

| 当前 Windows x64 的实跑 | 结果 |
| --- | --- |
| 活动库定向单测 | 44 项通过，覆盖两种匿名穷举、真实接收与空闲转换、恢复和投影、导出并发碰撞、发布后的账本恢复、重复槽位及事务回滚。导出文件长度相同而内容变化时，保留现有文件并记为冲突。 |
| 存储与未来格式 | 存储库 44 项通过，其中定向脚本复核 11 项。版本 28 的具名迁移用例保留旧匿名事实，生成的归属表为空。两个独立文件库契约均通过，对版本 30 的库在打开和迁移前拒绝写入，对版本 30 的备份允许预览并拒绝替换。 |
| 桌面本地化与独立 Worker | 分别 6 项、3 项通过。Worker 使用本机单元入口。 |
| 独立 Counter 的安装、更新、重启、卸载和旧注册记录 | `plugin_control.py` 实际编译两个 Wasm，使用同一临时测试密钥分别打包，执行两个原有具名验收，2 项通过。 |
| Windows 具名测试脚本 | 同一真实 Cargo 入口选中一个发布测试，脚本通过。拼错名字，Cargo 退出成功而脚本拒绝。另以 5 组进程退出码与摘要输入核对单项、组及失败分支。 |

```sh
cargo test --locked --offline -p patina-activity --lib data::scheduled_export::tests::
cargo test --locked --offline -p patina-activity --lib data::repositories::anonymous_activity::tests::anonymous_observation_sequences_preserve_each_occupied_tick -- --exact
cargo test --locked --offline -p patina-activity --lib native_afk_retracts_anonymous_desktop_time_split_by_web_sync
cargo test --locked --offline -p patina-activity --lib data::repositories::anonymous_activity::live_tests::
cargo test --locked --offline -p patina-storage --lib migration_29_never_assigns_live_ownership_to_existing_anonymous_facts
cargo test --locked --offline -p patina-i18n --lib
cargo test --locked --offline --manifest-path examples/remote-status-bridge-worker/Cargo.toml --lib
```

外部依赖的实屏 DPI、旧正式版实际升级及登录、远端部署和 CI 状态单独验收。本轮不改日常资料，不执行真实升级。[验收范围](../../quality.md#验证范围)
