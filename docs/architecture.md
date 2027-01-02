# 系统架构

Patina 的活动事实由常驻宿主提交。窗口、操作系统探测和浏览器扩展各有独立的生命周期。改动现有功能时，可从相关数据流找到负责模块；添加能力时查[代码落点](#代码落点)。

## 桌面进程

Patina 是使用 Rust、GPUI 和 SQLite 的 Windows 桌面应用。宿主、窗口和探测进程运行同一个 `patina.exe`，[桌面入口](../apps/patina/src/main.rs)在打开资料前分派角色。命令行客户端使用同目录的 `patina.com`。

| 角色 | 职责与生命周期 |
| --- | --- |
| 常驻宿主 Patina | 每份资料由一个宿主持有写锁，管理 Recorder、托盘、插件和更新服务。宿主正常退出时停止后台任务、结算录制并关闭数据库 |
| 窗口进程 Patina UI | 按需启动并初始化 GPUI。主窗口、迷你窗 Patina Mini 和插件通知共享此进程，经桌面协议访问宿主 |
| 探测进程 Patina Probe | 执行有时限的原生观察。宿主按[探测类型](#原生探测的隔离与回收)独立管理各工作进程 |

Windows 前台观察经过 tracking 决策，在同一事务中提交活动事实和派生状态的修订。窗口通过宿主读取数据并发出操作请求。浏览器扩展经本机协议提供网页观察，有效活动区间由 Recorder 决定。

### 窗口与常驻进程

[关闭主窗口](../apps/patina/tests/pages/resident.rs)默认保留宿主，停用后台驻留才随窗口退出。托盘显隐独立。为避免旧的空闲通知关闭刚重开的窗口，[宿主](../apps/patina/src/window_process.rs)只在进程代次与最后打开序号都吻合时回收窗口进程。此时可以释放空闲页缓存，保留录制连接池。

[请求分派](../apps/patina/src/requests.rs)按操作验证调用方。移动数据库或恢复备份须等待在途请求，成功后才重启。业务冲突与普通拒绝在[桌面协议](../crates/desktop-protocol/src/lib.rs)中保持可区分。

### 主窗口与 Mini

[主窗](../apps/patina-ui/src/windows/main/mod.rs)管理导航和未保存编辑。选择、草稿、焦点与预读结果随窗口释放。预读复用前核对日期、语言和活动修订。点击未成立或失焦时撤销按下阶段的准备。[客户端](../apps/patina-ui/src/client/mod.rs)按编号交付响应，断连时通知等待者。

#### Mini 生命周期

Mini 指定的插件优先于主窗上次选择。主窗负责导航，宿主按资料保存停靠、固定与外观。跨显示器松手时按指针所在工作区和缩放决定停靠。窗口重开须兼容旧位置。见[几何计算](../apps/patina-ui/src/windows/mini/geometry.rs)和[原生测试](../apps/patina/tests/today/mini.rs)。

### 运行身份与持久化隔离

[登录项](../apps/patina/src/login.rs)按当前用户、安装和资料区分。未保存偏好时默认关闭自启动。[首次安装](release.md#windows-安装与更新)勾选自启动后，宿主在资料锁内确认是新资料，复用[常驻设置](../apps/patina/src/requests/settings.rs)的保存和失败回滚逻辑。普通启动只为已开启自启动的资料补登缺项。登录启动保留 Windows 正在枚举的清单。迁移先核对归属和禁用决定，不能覆盖别的命令或绕过系统禁用。Explorer 暂不可用时，[托盘](../apps/patina/src/tray.rs)可重试注册，宿主保持资料锁与采样。

新资料默认位于 `%APPDATA%/Patina/`。旧版 Local 配置和自定义数据库继续原地使用，见[升级政策](release.md#windows-安装与更新)。开发与测试使用独立资料，按最终规范化路径确定单实例身份。

### Windows 探测

[Windows 适配](../crates/windows-integration/src/lib.rs)提供前台观察、图标、系统凭据、Job 和平台时钟。窗口输入与焦点留在窗口进程，活动规则接收时钟和采样事实。

#### 原生探测的隔离与回收

不可可靠取消的探测按类型隔离在[独立工作进程](../crates/windows-integration/src/windows/native_probe.rs)中。[启动器](../crates/windows-integration/src/windows/native_probe/process/launch.rs)只传递指定管道句柄，并关闭一次性启动光标反馈。其他进程须经[统一创建入口](../crates/windows-integration/src/windows/process.rs)避开句柄可继承的时段，否则会阻止探测进程退出。

每条通道独立校验版本、帧与序号。超时按 Job 回收，名称与图标通道可在空闲时退出。确认旧进程和通信线程全部结束后才能替换。已发送的失败请求不重放。存活观察不争用请求锁，迟到的旧代退出不能清除当前进程的缓存或计数。

#### 原生异常证据

[异常记录](../crates/windows-integration/src/windows/native_probe/fault.rs)在预分配内存中完成，退出后读取。最近异常与最近退出分别保留，超时回收不能抹去先前异常。未知耗时不能计为零，退出码本身无法证明故障 API 或终止来源。

#### 名称、图标与音频资源

Shell 缓存未命中时，等待一次性子进程与通信线程正常结束后交付结果。回收不确定时停止创建替代进程。音频回调只入队或标记失效。通知溢出、设备切换或读取失败时重建整个会话集合，不能把部分结果当作成功。

#### 诊断边界

[录制运行快照](../crates/activity/src/engine/tracking/runtime_snapshot.rs)保存采样和提交进度，探测子进程另行记录退出和原生异常。用快照定位停顿阶段，判断具体系统调用的故障仍需要相应的原生证据。

## 活动与持久化

### 录制与活动资格

[前台采样](../crates/windows-integration/src/windows/foreground.rs)从可见的前台窗口读取进程和标题。仅同进程的可见根所有者可参与窗口归组。系统托管窗口仍需解析被托管应用。[进程过滤](../crates/activity-model/src/tracking/process_filters.rs)按完整文件名识别仅在实时采样时跳过的系统组件，不改变历史和导入记录的可见性。

[追踪引擎](../crates/activity/src/engine/tracking)统一决定应用的有效活动区间，协调转换、暂停、排除、电源、watchdog 和恢复边界。转换失败不得推进已提交状态；失效资格必须先反映到快照，旧采样、请求和持续参与状态不得跨停止边界复用。中断恢复使用最后成功采样，普通心跳不证明活动；证据缺失或无效时以会话起点结束，不补记停机时间。

会话事实提交后才调度名称和图标补全，采样与转换不等待可选元数据。名称结果绑定原连接池、会话 ID、exe、开始时间和恢复世代，只回填仍为空的名称；已删除记录不复活，已取得名称不覆盖。未知名称可用 exe 生成展示标签，正式名称过滤不消费该回退值。过载或探测失败可以留下未知名称，不能因此延迟记录、改写应用身份或绕过隐私规则。

具名和匿名记录共用[持续参与的截止判断](../crates/activity/src/engine/tracking/session_timeout.rs)。录制器保留已提交的最后一次匹配时间，防止随后进入空闲时撤回已确认的播放时长。停播或宽限到期后，只有新的匹配信号才能重新延长计时。窗口切换到其他应用时，原应用的宽限随之结束。

采样、提交和展示进度分别观察；普通心跳与旧前台回退不计为成功采样。tracker panic 后保持停止并报告，不能在尚未对账已交给 SQLite 工作线程的操作时启动另一个写侧。

[网页活动引擎](../crates/activity/src/engine/web_activity)根据原生追踪资格处理网页观察，跨端契约见 [Web Sync 本机协议](web-sync-protocol.md)。活动详情只读取有效事实。各插件自行决定计时规则。

[匿名段](../crates/activity/src/data/repositories/anonymous_activity.rs)不保存具名身份，和上一具名段的结束同事务提交。`activity:anonymous` 仅用于展示，不可据此配置应用或查询图标。合并按 UUID 去重，按身份删除保留匿名时长，按时间清理和全量清理覆盖匿名记录。

[标题开关](../crates/activity/src/engine/tracking/title_state.rs)沿用宿主已读到的偏好。无法确认时继续计时、暂缓采集标题并重读。重读结果只能填入未知状态，不能覆盖用户已保存的选择。

匿名段结束写入失败时，[采样循环](../crates/activity/src/engine/tracking/runtime.rs)保留首次确认的截止点。重试前核对开放段，期间不启动具名会话，也不将后续等待时间算入原段。更早的有效截止证据仍可缩短区间。

只允许本次录制的空闲截止截短刚关闭的匿名段。重启或恢复按末次有效观察封口，不修改旧库或合并历史。迁移不回填过去的排除空白。回退使用升级前备份与对应版本的正式恢复流程，旧程序不能续写新结构。

### 本地数据读取通道

[宿主](../apps/patina/src/lib.rs)持有连接池与资料写锁。托盘读取录制控制句柄，耗时的[活动查询](../crates/activity/src/recording/queries.rs)和[分类](../crates/activity/src/recording/classification.rs)由工作线程处理，避免阻塞 Windows 消息。

#### 活动派生状态与应用关联

跨启动复用的[派生状态](../crates/activity/src/data/activity_read_model/)均可从事实重建。

- [应用目录](../crates/activity/src/data/activity_read_model/catalog.rs)按应用键维护 `recorded_app_catalog`。与分类共用[应用身份索引](../crates/activity/src/data/activity_read_model/identities.rs)，覆盖本机及两类导入记录。目录按最近的有效事实选名，分类保留原有的名称排序规则
- 事实与修订、脏区在同一事务中提交。恢复后先失效再重建。状态不可信、范围脏或存在活动会话时，同一快照内回退到事实。精确时间线不能从小时汇总还原。

小时投影在来源优先级确定后按小时和应用归并原生片段，导入仍保留必要的批次身份。原生重叠时长可以累计超过一小时，存储分行不能钳制总量。非整小时边界先读取完整小时的占用事实、完成来源分配，再精确裁剪；不能由汇总时长按比例推算局部分布。

[网页分类](../crates/activity/src/data/activity_read_model/web_categories.rs)在同一快照核对原生会话与原始程序，取查询范围、会话和[网页有效期](web-sync-protocol.md#活动资格与有效截止)的交集。先判断原域名可见性，再归组。同网站重复覆盖只分配一次，不同网站冲突的部分沿用应用分类。匿名和无明确关联的记录不推断归属。[小时查询](../crates/activity/src/data/activity_read_model/hourly.rs)只对受影响的小时改读精确事实，应用和标题明细保留原边界。

窗口标题片段分别保存会话、起止时间及对原文的引用。不同片段可以共享同一条标题原文。清空标题保留时间边界，最后一个引用消失时才删除原文。

应用关联使用独立的成员到主程序设置，不修改 canonical executable 或原始会话。活动查询在分类统计中解析归属。配置 repository 在同一事务中检查预期旧归属与最终完整关系，拒绝自身关联、嵌套和循环。来源优先级、时间裁剪与原程序排除先于归属聚合，精确明细保留原程序边界。备份恢复验证合并后的完整关系。

存储页按时间清理活动记录，保留应用和网站的用户配置。记录删除事务只检查本次涉及的对象。仍有活动记录、已保存的关联、分类配置或使用提醒引用时保留图标，否则一并移除数据库中的图标缓存。

#### 网页图标

[图标缓存](../crates/activity/src/data/repositories/web_activity.rs)按规范化的完整域名保存。录制和 CSV 导入按观察时间更新图片。缺少图片、只有地址或图片损坏时保留已有的可用图片。合并备份时保留目标库已有图标，补齐缺失域名。展示和导入都不下载图标。

仅当实时具名同步已提交，[录制服务](../crates/activity/src/recording/services/firefox_icons.rs)才可用 [Firefox 图标地址](web-sync-protocol.md#request-body)补齐缺图。请求前和写入前均核对记录规则、活动会话、浏览器进程、域名和已有图片。网络等待不占用数据库连接。每个接收服务最多同时处理两个任务，最近 128 个域名用内存摘要限频，同一域名一小时内不重复尝试。更换连接设置或关闭服务时取消任务并清空摘要。

[下载器](../crates/activity/src/platform/firefox_favicon.rs)在解析域名前和发送请求前，按环境变量和 [Windows 设置](../crates/windows-integration/src/windows/proxy.rs)两次[选择连接方式](../crates/activity/src/platform/firefox_favicon/route.rs)。仅当两次均确认没有代理时允许直连。代理不一致、目标域名匹配绕过规则、需要代理凭据、配置了 PAC 或仅有自动检测时跳过。代理失败不转直连。

[图标请求](../crates/activity/src/platform/firefox_favicon/transport.rs)仅访问原网站的 HTTPS 443 端口。系统解析域名，所有结果均须为公网地址。通过 HTTP(S) CONNECT 或 SOCKS5 建立隧道时，代理收到已核验的目标 IP。TLS 证书校验、SNI 和 Host 仍使用原网站域名。请求不跟随重定向，不带 Cookie、来源页或同步凭据。总时限 5 秒，响应最多 256 KiB。解码尺寸不超过 512 × 512，只保存最长边不超过 32 像素的 PNG。

#### 存储位置与启动控制状态

[存储定位](../crates/storage/src/location.rs)将数据库位置与待执行的迁移写入资料目录的 `database-location.json`。没有定位文件时使用资料目录，默认位置在文件中以 `.` 表示，便于漫游后按新路径解析。选择目标、校验、分阶段迁移及中断恢复见[原生设置与存储](#原生设置与存储)。备份恢复沿用当前机器的存储位置。

新版首次打开旧库时，桌面端取得 SQLite 独占锁，在数据库同目录生成并校验升级快照，核对图标和标题去重前后的历史明细。释放独占连接后，宿主继续持有资料目录锁，在启动录制、后台任务和界面查询前压实主库并完成 SQLite 检查点。随后用独立只读连接重新打开主库，检查完整性、外键及压实前后的活动历史。升级完成后，后续开库只检查是否有待办，不重复压实或全量核对历史。退出时不再整理数据库。

全部通过后，只删除本次升级登记的快照及其本机凭据。清理核对数据库与快照的文件身份和快照内容摘要，不扫描备份目录。用户备份、旧版本留下的未登记快照以及被替换的同名文件均保留。迁移前空间不足时保留旧库。若迁移后空间不足以压实，先使用已迁移的库并保留快照，下次开库再重试。中断后仅续办已登记的任务。压实后历史内容不一致时阻止开库和自动清理。若需要回退，先将快照恢复到独立目录，保留升级后新增的记录。

#### 网页关联与历史清理

[网页域名规则](../crates/activity-model/src/web_links.rs)使用锁定的公共后缀数据解析可注册主域名，包含私有托管后缀。缺省自动归组，完整域名例外优先；IP、本地主机及未知后缀不猜测归属。组目标带独立类型和无前缀域名，在字符串索引中序列化为对象，与实际根域名互不覆盖。版本 2 规则仅保存独立例外及组展示设置；分类事务保留预期旧值检查、幂等重放及冲突拒绝。后缀数据随依赖升级，升级需复测租户边界，不在运行时联网获取规则。

[网站查询](../crates/activity/src/data/repositories/web_links.rs)在同一快照解析原域名设置与归属，匿名策略先于展示分组。精确明细和导出保留原始身份，图标只取允许记录的具名成员。

启动及备份恢复共用事务迁移：旧手动关系和组展示设置存入 `__web_grouping_backup_v2` 恢复副本后移除，原始域名设置及事实不变；更早自动格式中的明确例外转换为版本 2。分类承接使用一次性事务标记：尚无新版规则的组继承组内累计使用时长最长域名的分类，时长相同按完整域名排序，最长域名未分类时不猜测分类；既有新版规则与独立例外优先。分类迁移与关系转换共用入口及事务，不依赖安装版本号；后续用户清除分类不会在重启时恢复。合并恢复优先保留目标库已有新规则，未知格式拒绝并回滚。恢复副本保留原规则 JSON，可用于人工恢复旧配置；新版本不双写旧格式，也不承诺旧版本可读取新配置。

分类页的垃圾桶删除所选对象的历史、专属配置和图标。确认框列出受影响的程序或域名、需要解除的关联、要删除的专属提醒，以及因其他应用共用而保留的同名提醒。删除主程序会解除与成员的关联，保留成员自身的数据。删除网站组会保留独立例外及其数据，删除单个独立域名只移除它自己的例外设置。提交时在同一事务内重新核对确认范围，范围改变需重新确认。匿名活动独立存储。刷新、重启与升级不能恢复已删记录。允许记录的域名再次产生真实活动时可以重新显示；主动恢复含历史的备份仍按恢复契约处理。

#### 读取与备份边界

精确会话和标题取自同一快照。[趋势](../crates/activity/src/recording/analysis.rs)与[标题排行](../crates/activity/src/recording/titles.rs)按每日当地时钟分别裁剪，缓存键包含时段。归组前按原程序清理标题，只用可确认的[本机别名](../crates/windows-integration/src/windows/app_metadata/title_aliases.rs)。原生标题按样本计时，进行中截至末次有效采样。时钟回拨时重新检查采集许可，设置读取失败时停止采集标题。

开库时保留没有样本的尾标题。旧版曾用尾标题补出覆盖整段会话的样本，这些行没有来源标记，与真实整段样本可能完全相同。升级保留现存样本；对这部分历史，仅凭当前数据库无法还原真实的标题切换时刻。

标题排行返回所选范围内的全部分组、用时和区间数。展开一行时再读取该应用及标题的区间。已结束的范围可复用查询结果，导入、删除、分类归属、匿名显示或语言变化后须重新读取；含今天的范围继续随录制刷新。旧请求返回时要核对当前查询，隐私设置变更后立即撤下旧内容。

### 数据库与恢复

窗口消费具名协议结果。SQL、绑定与事务由数据层管理。[依赖检查](../tools/xtask/src/check.rs)约束界面、存储与宿主的边界。

[网页活动存储](../crates/activity/src/data/repositories/web_activity.rs)维护网页事实及其原生会话关联 `web_activity_native_sessions`，不推测关联旧历史。原生结束与关联网页裁剪、网页停用与当前网页结束，均须原子提交并更新修订。删除原生记录只清除关联，网页历史仍由其清理入口管理。

#### 备份与恢复

[存储服务](../crates/activity/src/recording/storage.rs)协调备份、恢复及运行中的作业。[备份模块](../crates/activity/src/data/backup)负责快照容器、清单、摘要、格式识别与恢复编排。恢复只接受 SQLite 数据快照，旧结构化 JSON ZIP 读取器已退役。

执行恢复时，先核对预览身份与[源文件副本的摘要](../crates/activity/src/data/backup/prepared_source.rs)，文件已变更则停止并要求重新预览。随后从同一副本提取候选库，按支持的迁移路径升级历史结构。容器和候选库通过校验后，才在[候选库](../crates/activity/src/data/backup/snapshot/restore.rs)按归档自身的采样和观察证据结束开放活动。不得用目标库心跳延长归档记录，也不得复用恢复前的活动资格。

| 恢复方式 | 提交边界 | 提交前失败或中断 |
| --- | --- | --- |
| 覆盖 | [存储层](../crates/storage/src/location.rs)通过 SQLite 在线备份接口在一个事务内原地替换目标库 | 回滚后重开仍可读取原数据，允许重新恢复。[中断与重试用例](../crates/storage/src/location/restore_tests.rs) |
| 合并 | 从候选库逐行读取会话与标题样本，在目标库的同一事务内[映射会话身份并合并关联记录](../crates/activity/src/data/backup/merge.rs)，保留目标库已经存在的事实 | 即使最后一批记录写入失败，也要回滚本次全部插入。重试同一备份不能重复导入。[回滚与幂等用例](../crates/activity/src/data/backup/snapshot/merge_tests.rs) |

[完整快照](../crates/activity/src/data/backup/snapshot.rs)通过 `VACUUM INTO` 复制 SQLite 数据库，再将副本写入 ZIP。[服务设置](../crates/activity/src/recording/preferences.rs)中保存的网页同步和远程推送 Token 会随库复制。[WebDAV 密码](#webdav-凭据与跨资源保存)保存在库外。

覆盖前在候选库中停用[自动备份](../crates/activity/src/data/repositories/scheduled_backup.rs)和[自动导出](../crates/activity/src/data/repositories/scheduled_export.rs)，解除 WebDAV 凭据绑定。恢复成功后，归档中的计划不会自行向原目标写入数据。该重置仅针对计划和 WebDAV 绑定，恢复后应另行核对网页同步和远程推送设置。

合并时按快照导出时刻结算运行中的自由专注和番茄时钟，截止时间不晚于当前时间。导入的专注任务保持暂停，目标库的活动任务继续运行。定时提醒以持久化身份判重，已推进、改名或暂停的目标提醒保留当前状态。缺少该身份的旧快照按源数据库摘要和源行号识别重复导入。不同旧快照里的提醒可能重复，优先保留无法确认同源的记录。

本地和 WebDAV 共用[快照容量上限](../crates/activity-model/src/backup.rs)，按[整理后的数据库](../crates/activity/src/data/backup/snapshot.rs)计算。若紧凑数据库为 D、ZIP 为 A，制作快照时目标卷需容纳 D+A，自检另需临时空间 D。本地恢复临时空间按 A+D 预留，WebDAV 下载并恢复按 2A+D 预留。目标数据库增长和 SQLite 日志还会占用目标卷。

#### WebDAV 归档与索引

- WebDAV 下载先校验归档；索引含归档摘要时，下载文件还须匹配该摘要才能进入恢复确认。旧条目和手动备份可沿用无摘要的预览校验。
- WebDAV 仅将明确声明当前格式的有效索引条目提供给恢复操作；未知条目及额外字段原样保留。上传与轮换不能用过滤后的列表覆盖完整索引，也不能删除被其他条目引用的对象
- WebDAV 自动备份只有在本地快照校验、不可覆盖上传、远端全量回读校验和索引发布全部完成后才可记为成功；旧自动对象必须在新备份成立后，凭精确路径、来源、目标身份与 ETag 等所有权证据清理，证据不足时保留对象并记录警告

#### WebDAV 凭据与跨资源保存

- WebDAV 地址、用户名和远端目录可作为非秘密配置持久化。密码不得进入 SQLite、事件载荷、远端索引或日志。只有用户在主窗口点击「显示密码」才能触发 `DavReveal`。[宿主](../apps/patina/src/requests.rs)核对已登记的主窗口句柄、所属窗口进程和系统当前前台窗口，任一不符即拒绝。Mini 和其他窗口不得获得该命令。打开弹窗时不得预取密码，隐藏密码或关闭弹窗时必须清除明文预览。
- WebDAV 配置保存由 [远程备份配置](../crates/activity/src/data/remote_backup_config/core.rs) 协调。完整校验后先创建不可变候选凭据，SQLite 事务原子提交配置、凭据引用和保存标识，再清理旧凭据。[Windows 凭据存储](../crates/windows-integration/src/credentials/store.rs) 在 profile 私有目录记录不含秘密的归属凭证；凭据只按本机归属和配置身份读取。保存、删除和网络快照取得共用锁，网络请求持有已取得的完整配对；清理失败不改变已提交结果，可在后续读取中重试。备份不授予本机凭据访问权：覆盖恢复解绑，合并保留已有配对或将新增配置标为待配置。旧凭据只为无引用的现存配置读取，首次保存转换后退役；回退到不支持引用协议的旧程序需要重新配置密码

#### 追踪快照一致性

- main、mini 的 tracking 快照同时携带暂停标志、窗口与运行状态，读取与暂停 / 恢复共用 transition 锁。每个窗口在其快照更新中共用请求序号，只接受最新请求；失败保留最后有效值。订阅先于首次读取，卸载使未完成请求失效；其他设置更新不能覆盖已接受的暂停状态

#### 自动任务的共享边界

[存储服务](../crates/activity/src/recording/storage.rs)定期唤醒已配置的备份和导出任务。两者的重试条件与中断恢复依据不同，不得合并为通用任务框架。

只停用已有计划时沿用已保存的时间和目标，允许在磁盘离线或凭据不可读时保存。启用或切换目标时仍须校验目标。配置、受影响的运行账本和返回界面所需的回读在同一事务内完成，失败时一起回滚。

### 原生设置与存储

常驻设置失败时补偿已变更的登录项与托盘状态，保留补偿失败的诊断。取消设置或离开页面时还原未保存的语言与主题预览。

原生数据目录迁移在所选目录下使用 `Patina` 子目录，所选目录本身已名为 `Patina` 时直接使用它。数据库和本地备份在重启时一起迁移；[迁移实现](../crates/storage/src/location/migration.rs) 拒绝覆盖已有目标，用暂存目录确认发布归属，持久保存新位置后才清理已确认复制的源文件。共享的数据库、导入导出和备份模块仍由活动数据及存储模块维护。

迁移期间须先关闭其他打开源数据库进行写入的程序。源目录留有 SQLite 回滚日志或 WAL 时，Patina 在临时副本上恢复已提交数据，并在原处保留数据库及日志。原位置仍有这组文件时，不能将它直接选为迁回目标。[源库保护](../crates/storage/src/location/source.rs)

## 协议与外部能力

### 命令行接口

[命令行客户端](../apps/patina-cli/src/main.rs)通过[独立协议](../crates/cli-protocol/src/lib.rs)连接宿主。管道限本机同一用户，按安装与最终资料路径隔离。授权不随备份恢复。关闭、换资料或退出时阻止新请求并等待在途操作，旧监听请求不得跨代。协议 1 允许响应追加字段，改变请求或返回语义须升版并拒绝不兼容调用。

[开发入口](../tools/xtask/src/dev/cli.rs)只连接当前工作树中唯一运行的预览及其配套客户端。用法见[连接开发版](cli.md#连接开发版)。

[批量分类](../crates/activity/src/recording/classification/batch.rs)用资料标识和具体变更计算预览摘要，按对象复核原归属与版本。预览释放读事务。提交在同一事务内读规则、跳过冲突、创建必要分类并保存有效归属。已打开的窗口会收到独立通知，有未保存编辑时保留草稿。用户授权由调用方取得，摘要只校验方案一致性。

### 浏览器扩展伴生边界

[扩展](../extensions/web-sync/README.zh-CN.md)独立构建和[发布](../extensions/web-sync/docs/release.md)。桌面构建不依赖扩展工具链。[本机协议](web-sync-protocol.md)划定两端边界。鉴权、写入、查询和清理由桌面负责。

### 远程状态推送

[录制服务](../crates/activity/src/recording/services.rs)分别应用本机网页接收和远程推送设置。网页观察由扩展发往本机。启用远程推送后，[推送任务](../crates/activity/src/engine/remote_status_bridge/mod.rs)主动连接配置的 WebSocket 服务，鉴权后从运行快照与图标缓存组织状态消息。设置变化时取消原任务，仍启用时才按新配置连接。消息字段见[接收协议](examples/remote-status-protocol.md)，示例服务的读取权限与留存见[公开展示与留存](examples/remote-status-bridge.md#公开展示与留存)。

### 命名与跨层协议

数据库、备份、窗口消息、CLI 和 Web Sync 分别维护兼容性。内部重命名不能改变既有序列化字段。一次采样是观察，录制器把连续使用归入会话。「插件」页上的提醒和专注等功能由各自的插件包提供。

<a id="工具插件"></a>

### 插件

窗口渲染插件声明并收集输入。[常驻插件服务](../apps/patina/src/tool_service.rs)在关窗后继续调度任务，切换成功时先返回面板，再按请求顺序保存选择。[插件宿主](../crates/plugin-host/src/lib.rs)执行 Wasm，复用已加载的实例。

Windows 宿主只在安装、启用或实际需要运行插件时加载 Wasm。已安装的包仍须通过签名、内容摘要与权限检查。[编译缓存](../crates/plugin-host/src/cache.rs)在每份资料的 `tools/wasm-cache/` 下按插件保存，跨进程复用。宿主用当前用户本机目录 `Patina.Wasm` 下的独立密钥验证缓存和源 Wasm 的对应关系。Wasmtime 只读取宿主在该目录中为本次加载准备的临时文件，并按引擎版本、目标 CPU 和编译配置判断能否复用。缓存缺失、损坏或不兼容时重新编译，无法写入缓存不影响插件运行。

单个缓存文件最多 16 MiB。每次写入后按修改时间从旧到新清理，目标为每份资料最多 128 个文件、合计 64 MiB。卸载成功后清除该插件的缓存。临时编译线程随编译结束而退出，启用缓存的 Wasmtime 引擎在实例存活期间保留一个等待事件的维护线程。

#### 安装与授权

每个插件 ID 只有一个安装目录。[包校验](../crates/plugin-host/src/package.rs)限制 ZIP 内的资源范围，检查 API 版本和 Ed25519 签名。清单、Wasm、签名和可选语言资源须在包根目录或同一插件文件夹中。更新须通过原公钥校验。宿主用[内置公钥和合法 ID](../crates/plugin-host/src/official.rs)识别官方插件，卸载后仍保留版本和内容摘要，拒绝降级或同版本异包。旧版未签名插件无法运行，原有的提醒和专注可用官方签名包修复。

桌面正式版不随附插件包。升级 Patina 不补装或替换插件。[市场](../apps/patina-ui/src/features/tools/store/market.rs)按 ID 合并安装信息与可用版本。内置的[提醒](../plugins/official/reminders/manifest.json)和[专注](../plugins/official/focus/manifest.json)清单用于识别旧任务和首次无缓存时展示插件。[仓库候选清单](../plugins/catalog.json)只供[官方插件独立发布](release.md#官方插件独立发布)校验。客户端从固定的 R2 地址读取[公开目录](../apps/patina/src/tool_service/catalog.rs) `plugins/catalog.json`，空目录和下架记录同样生效。

第 2 版目录用修订号、在架版本和下架记录约束后续更新。客户端拒绝修订号或版本倒退、同一修订号内容冲突、同版本条目变更及下架范围缩小或丢失。收到下架记录即拒绝相关版本的旧预览和待安装包，保留已安装实例及数据。离线期间无法获知新的下架决定。

启动时核对 `tools/` 下的 `official-catalog.json` 和 `official-catalog.recovery.json`，单份损坏时使用另一份。两份冲突或已有缓存全部损坏时，仍可管理已安装插件，重新检查成功前不展示内置候选。`official-catalog.checked` 按修订号记录上次成功检查时间，供[市场界面](../apps/patina-ui/src/features/tools/store.rs)判断[何时自动刷新](../plugins/README.zh-CN.md#检查更新)。刷新只查询目录，失败可继续浏览缓存。旧版设置不再触发定时检查。

[常驻服务](../apps/patina/src/tool_service/official.rs)每次准备安装、重装或更新都要联网核对所选版本仍在架。服务按受限 ID 和稳定版本号构造固定的 R2 下载地址，核对 ZIP 的 SHA-256、官方签名及清单中的 ID、名称、版本、API 和购买要求。安装确认的有效期独立于市场的 5 分钟自动刷新间隔。计时从本进程最近一次成功查询目录的请求发出时开始，包含下载和排队时间，满 15 分钟须重新核验。磁盘缓存不能授权安装。

[确认弹窗](../apps/patina-ui/src/features/tools/consent.rs)依据验签后的[预览](../crates/plugin-sdk/src/installation.rs)展示权限。与当前安装实例匹配的官方更新只列权限增减，其他安装列出全部所需权限。用户确认后，宿主重新验签并核对包摘要、清单、发布者及待替换实例，任一变化都会使原确认失效。见[安装与管理](../plugins/README.zh-CN.md#安装与管理)及[开发版本地安装](../plugins/examples/counter/README.md#构建与安装)。

同一发布者更新时保留任务、状态和启用偏好。内容相同且原安装仍有效时沿用原实例。专注运行中或有待处理的定时、用量提醒时，常规升级返回忙碌。停用会释放 Wasm 实例，停止计时和通知，暂停专注并保留提醒安排。重新启用须先验包、初始化实例再恢复调度。卸载只清理该插件的任务、历史、计时、通知和私有状态。

[后台绑定](../apps/patina/src/bundled_tools.rs)按插件身份隔离[任务存储](../crates/activity/src/recording/tools.rs)。相同能力的插件可并存，只能通过声明的能力访问自己的任务。旧版提醒和专注沿用原有的数据库记录与备份身份。[通知](../apps/patina/src/tool_events.rs)和快捷入口还绑定安装实例，防止旧操作落到同 ID 的新安装上。

#### 插件账户与服务

只有开启调试断言且未启用 `distribution` 的桌面端默认连接[账户沙箱](../services/plugin-api/README.md#在本机试用)。发行版保留[账户分组](../apps/patina-ui/src/features/tools/account.rs)，禁用登录和注册，忽略测试地址且不读取测试凭据。

[常驻进程](../apps/patina/src/plugin_account.rs)管理桌面会话，账户请求独立于计时和下载任务。注册时，[回环监听器](../apps/patina/src/plugin_account/registration.rs)接收网页的一次性授权，发起进程凭授权和本机随机凭据兑换会话。桌面令牌按服务域名和资料目录隔离在 Windows 凭据管理器中，不传给窗口或浏览器。浏览器凭[短时票据](../services/plugin-api/src/handoff.ts)建立独立会话。

[签名清单](../crates/plugin-sdk/src/lib.rs)的 `requires_service` 默认为 `false`，免费插件不检查账户。声明为 `true` 时，宿主仅在桌面会话有效且已购列表包含该插件 ID 时允许安装、启用、运行面板和后台任务。失去授权仍可卸载，安装、数据和启用偏好均保留。

桌面端启动时从凭据恢复会话截止时间和已购插件 ID。超出凭据容量时仅保留身份和会话信息。登录后打开「插件设置」或在设置打开时切回窗口会联网刷新。远程退款和退出在成功刷新后生效，离线缓存最多使用至会话结束。会话过期不改变购买记录。

[测试服务](../services/plugin-api/README.md#支付宝沙箱)使用独立的 Worker 和 D1，网页与接口同源。服务端按账户、环境和商品确认[订单与权益](../services/plugin-api/README.md#下单和退款)。[注销账户](../services/plugin-api/README.md#注销与数据保留)会删除关联的测试订单和权益，保留本机活动记录。邮件服务商、支付平台和数据库恢复点仍可能保留记录。

#### 页面与通知兼容

窗口按插件声明绘制 Quiet Pro 组件。字段定义见 [SDK 页面契约](../crates/plugin-sdk/src/layout.rs)和[通知契约](../crates/plugin-sdk/src/notification.rs)，能力限制见[宿主布局校验](../crates/plugin-host/src/layout.rs)，开发示例见[插件作者指南](../plugins/examples/counter/README.md)。

旧布局按对应 API 解释。窗口负责候选搜索、通知投递与交互，插件管理选中的标签和任务状态。只有获准能力可以接收选定目标。通知操作交付前核对实例与操作 ID，防止旧通知驱动新实例。

### 桌面更新

[日常检查](../crates/updater/src/service/daily.rs)与[手动检查](../apps/patina-ui/src/features/about/mod.rs)共享下载和验签状态。自动更新默认关闭。开启后手动发现的更新在前台等待用户操作，转入后台可由宿主接手。安装版静默安装须等窗口空闲，未完成编辑、保存、插件提醒和 Mini 拖动都会推迟安装。手动重启前处理未保存编辑，保存一次性返回页面。

手动安装请求由[桌面用例](../apps/patina/src/requests.rs)串行处理。自动安装由[常驻宿主](../apps/patina/src/window_process.rs)核对窗口状态。两种方式都只能执行服务持有并再次验签的安装包。启动安装器后，宿主关闭窗口进程、等待在途请求、停止插件和后台作业、结算录制，再关闭数据库。宿主确认收尾成功后写入退出凭据。[NSIS 安装器](../packaging/windows/patina.nsi)等待宿主退出并检查该凭据，之后替换程序文件。静默更新后，原先打开的主窗口以最小化状态恢复，迷你窗保留展开或折叠状态、位置和固定设置。仅驻留托盘时继续驻留托盘。包格式、签名与分发规则见[发布规范](release.md#windows-安装与更新)。

## 代码落点

[工作区清单](../Cargo.toml)列出应用与库，[检查入口](../tools/xtask/src/check.rs)验证两个桌面可执行目标和两种 Windows 架构上的依赖关系。

- [宿主请求](../apps/patina/src/requests/)编排业务操作，[窗口进程](../apps/patina-ui/src/)负责输入和展示。跨页面复用见[共享组件](ui.md#共享组件的归属)。
- [活动服务](../crates/activity/src/recording/)管理采样、查询和分类事务。[活动模型](../crates/activity-model/src/)负责共享领域类型，[存储](../crates/storage/src/)管理 SQLite 和迁移，[Windows 适配](../crates/windows-integration/src/)提供外部观察。
- 独立发布的能力按各自协议维护，验证见[工程质量](quality.md#验证范围)。

### 共享与兼容边界

同一能力保留一个现行实现。真实共存的行为按来源、策略或格式命名。只有版本化的外部协议、持久化格式和仍需支持的调用方可以要求兼容层。为每个例外明确负责人、退出条件与删除时机，避免串联转发或向旧路径增加功能。

### 本地化

显示与缓存显式接收语言设置，跨语言共用的读取模型不存放译文。人工维护的源文件与生成流程见[本地化](localization.md)。
