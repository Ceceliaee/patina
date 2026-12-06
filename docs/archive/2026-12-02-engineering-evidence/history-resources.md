# 六条 Windows 资源报告的复验边界

## 成功读取进程路径时跳过进程枚举

[#2](https://github.com/Ceceliaee/patina/issues/2) 对应 v1.1.1 的每秒进程枚举。基线修复的父版本 `c4dabc54` 中，给成功打开的当前进程执行原 `get_process_details`，保留真实的 Windows 进程映像查询，只在进程列表入口计数。九次都取到有效映像，仍然触发九次枚举。当前实现只在路径无法给出文件名时求回退值。三个目录与三种文件名的组合均能取到正确名称，即使回退闭包一经调用便失败也全部通过；另有路径缺失时的回退用例。前台模块具名入口通过 17 项。此性质约束成功路径上的枚举次数，未量化报告设备的 CPU 百分比。[前台实现与回归](../../../crates/windows-integration/src/windows/foreground.rs) · [发行说明](../../../CHANGELOG.md)

## 探测超时、后台增长和窗口释放

| 报告 | 可追溯的故障及现有证据 | 尚不能从当前证据推出的结论 |
| --- | --- | --- |
| [#13](https://github.com/Ceceliaee/patina/issues/13) | v1.4.1 限制旧 Data 页缓存，v1.4.2 修复原生探测卡住后的恢复。对应两个责任路径；旧前端已退役，当前探测器可单独观察请求超时、回收和后续正常请求。[发行说明](../../../CHANGELOG.md) · [原生验收](../../../crates/windows-integration/src/windows/native_probe/acceptance.rs) | 无法把报告的全部线程、句柄与内存增长归因于其中一处。 |
| [#15](https://github.com/Ceceliaee/patina/issues/15) | v1.4.2 直接关联探测超时仍会创建后台任务；当前探测由独立进程持有，超时回收、冷却及不同通道继续服务均有具名入口。[探测生命周期](../../../apps/patina/tests/native_probe.rs) | 有界故障注入无法复原报告机器积累到 9.8 GB 的过程。 |
| [#19](https://github.com/Ceceliaee/patina/issues/19) | 可查报告给出 CPU 飙升和卡顿；已有前台资源专项记录应用窗口、渲染和宿主的采样边界。[专项记录](../../archive/foreground-resource-stability-execution-plan.md) | 缺少能重放原触发条件的输入。短时 CPU 下降和旧 WebView 退役都不足以关闭该行为命题。 |
| [#82](https://github.com/Ceceliaee/patina/issues/82) | 当前宿主每组反复打开 Today、等待合成条目的可操作按钮、关窗、等待对应渲染子进程退出，再等同一录制继续推进。独立桌面两版各 27 次，关闭后整树私有提交中位 20,353,024 / 20,297,728 B。[关窗及录制断言](../../../apps/patina/tests/resources.rs) | 已验证当前窗口进程的持有期与释放条件。退出后的宿主仍有必要的录制成本。没有旧 WebView 报告的等价负向样本。 |
| [#84](https://github.com/Ceceliaee/patina/issues/84) | 报告约 109 小时后出现 Patina 与 Explorer 同时增长。原生验收可注入卡死、CPU 忙等、宿主崩溃，在回收后继续发新请求；长期可靠性档案另留 Explorer 身份和指标。[探测验收](../../../crates/windows-integration/src/windows/native_probe/acceptance.rs) · [长期证据](../../archive/2026-10-17-background-runtime-reliability-plan.md) | 缺故障时两个进程的原始配对转储、等待链及准确构建身份。自有进程树短测无法证明 Explorer 在该时间尺度的行为。 |

当前宿主的 `cargo test --offline --locked -p patina --test native_probe -- --test-threads=1 --nocapture` 两项通过。进程故障注入结束后 CPU 增量为 0，独立通道能恢复请求；专门的超时线程对照仍累计 156.25 ms CPU。媒体子进程在第 1,000 次查询前后均为 178 个句柄、8 个线程、3,198,976 B 私有提交，工作集从 18,661,376 到 18,767,872 B。证据覆盖这次受控序列和自有进程，不足以判断 #84 原报告的全系统等待链。

两份桌面测量使用独立合成资料。原始 PID、进程创建时间、逐样本计数及程序摘要在本地 `artifacts/repository-challenges-20261202/desktop-ab.json` 和它引用的运行目录。旧实现的枚举反例与本轮原生验收记录分别为同目录的 `issue-2-negative.json`、`validation-native-probe.log`。Issue 编号按报告计，发行记录按可辨别的独立缺陷去重；两个来源的数字不能直接相加。

## 失败的 Explorer 图标提取

发行说明第 996 行涉及两次成本。一次文件图标失败后，旧版本会向所属窗口和当前窗口各取一次图标；下次采样还会从头尝试。对 `1b69089f^` 和 `1b69089f` 的完整取图决策运行同一协议输入，仅替换数据库和图标提取器为可计数的失败源。12 种进程与窗口角色各连续请求四次。旧版合计查文件 48 次、查窗口 96 次；修复版查文件 12 次、查窗口 16 次。Explorer 桌面和任务栏等四种非文件夹角色的窗口查找全部降到零，两个文件夹窗口类以及其他应用仍允许回退。

现行 Windows 用例检查同样六种窗口角色、两种程序以及进程名和窗口类各自的大小写，共 48 组。活动库另外通过三项失败缓存性质，覆盖身份规范化、失败期间抑制重复请求、期限与容量。上述调用计数仅属于受控输入，不能换算成任务管理器的整机资源降幅。逐项原值保存在本地 `artifacts/repository-challenges-20261202/history/icon-fallback-controls.json`。[Windows 取图决策](../../../crates/windows-integration/src/windows/app_metadata.rs) · [缓存与到期行为](../../../crates/activity/src/engine/tracking/metadata.rs)

## 采样会产生多少设置读写

发行说明第 997 行涉及三个偏好读取与两个采样戳写入。分别取 `1b69089f^`、`1b69089f` 和本轮实现的实际缓存及写入判断。让同一应用连续获得 60、120、240 次有效样本，分别间隔 1,000、500、250 毫秒。每次对账间隔设置、空闲设置和标题许可三项，在实际 SQLite 的单语句适配器执行并计数；单列心跳与有效采样戳，最后从库中读回二者。暂停设置和系统前台探测在这份独立对照之外。[采样决策](../../../crates/activity/src/engine/tracking/runtime/loop_state.rs) · [设置读写](../../../crates/activity/src/data/repositories/tracker_settings.rs)

| 一分钟内有效样本数 | 原始设置读取 → 修后及现行 | 原始采样戳写入 → 修后及现行 |
| ---: | ---: | ---: |
| 60 | 180 → 36 | 120 → 40 |
| 120 | 360 → 36 | 240 → 40 |
| 240 | 720 → 36 | 480 → 40 |

这项节省有明确的代价。三份同长输入最后一个实际样本分别是 59,000、59,500、59,750 ms；按三秒写入间隔，最后一次持久化均为 57,000 ms。崩溃恢复只能依赖真实持久化的证据。现行库的 19 项定向用例通过，另外 1 项是单独调用的容量测量。逐项读数在本地 `artifacts/repository-challenges-20261202/history/sample-cost-controls.json`。

## 迟到的录制状态与工具刷新

第 182 行涉及主窗和 Mini 共用的活动与暂停状态。现行宿主发布带版本号的变更。将暂停、前台 Editor、暂时无法取得活动三帧按六种次序各投递两遍，在每次投递后核对活动、暂停位和订阅者是否应收到暂停变化。允许旧帧覆盖时用例失败，恢复版本比较后通过。宿主另有两个针对时钟回拨、排队期间取得新样本及封口重试的看门狗用例。旧版网页界面中“首个健康读取挂起后显示过期”依赖已经退役的主动轮询，可查原版测试及提交；现行窗口接收宿主推送。[窗口客户端](../../../apps/patina-ui/src/client/mod.rs) · [采样看门狗](../../../crates/activity/src/engine/tracking/watchdog.rs) · [旧版对照](history-controls.tsv)

第 419 行同时涉及设置和工具。在真实 GPUI 控件树打开工具，在首读未返回时触发三次刷新。第一份回复到达后只发起一次补读，再重复投递首份回复。界面仍显示补读返回的输入框，输入草稿、打开商店并返回后，草稿与焦点都能恢复。临时删除待刷新标记，用例在应当补读的位置失败。设置页另从读取失败进入重试，并检查离开页面后迟到的答复和带草稿的设置冲突。两组负对照分别只改变一处判断，实际各执行一项，均为原实现通过、撤去判断失败。本轮 UI 库共 98 项通过，另有 3 项单独运行的用例。[工具页交互](../../../apps/patina-ui/src/features/tools/tests.rs) · [设置窗口交互](../../../apps/patina-ui/src/windows/main/tests/mod.rs) · [工具设置失败与重试](../../../apps/patina-ui/src/features/tools/settings.rs)

第 277 行的工具修复在 `7ea7de28^` 实际运行时抛出普通错误，引导用户重试已经保存的操作。用修复提交自己的 Node 套件运行原生产代码，父版本断言失败，修复版本通过。现行插件将写入结果与面板随同一次请求返回。在 GPUI 表单测试中编辑两页草稿、提交其中一份，确认保存后令下一次面板读取失败。已保存字段仍显示服务端返回的文本，另一页仍保留未提交的草稿。点击重试只产生一个查询，没有第二次提交。Today、History 与 Data 另有实际页面的保留、重试和过期回复用例。两种计划的清理遇到错误时均由实际 SQLite 事务回滚。`f0da7c4d` 的旧首页套件在修复两侧都缺少 SQL 模块导出；这对运行没有给出可比较的旧首页断言。[工具的提交与重读](../../../apps/patina-ui/src/features/tools/tests.rs) · [今日](../../../apps/patina-ui/src/features/today/tests/mod.rs) · [历史](../../../apps/patina-ui/src/features/history/tests/mod.rs) · [数据](../../../apps/patina-ui/src/features/data/tests/first_visit.rs) · [两种计划的回滚](../../../crates/activity/src/data/backup/snapshot.rs)

## 分类名称与已有成员

第 27 号报告中的“两字”可以重现。从 `fcd7abd9^` 与 `fcd7abd9` 取当时真实的名称标准化函数和限制，对照五个长度为二至六字的中文名。旧版只完整保留 1/5，修复版保留 5/5。修复也给既有分类增加了改名入口。现行 GPUI 的长度边界是 80 个 UTF-16 码元。用键盘输入 40 个双码元字符时可以应用，再加一个汉字按钮会禁用；六字中文改名请求只修改原分类的标签。另经三次真实 SQLite 保存并关闭重开，依次核对三种新名字、同一成员的分类标识及已有颜色。这里的 GPUI 验证使用测试窗口；旧报告者的输入法环境没有复现。逐组原值在本地 `history/retained-controls.json`。[分类编辑操作](../../../apps/patina-ui/src/features/classification/tests/category_names.rs) · [数据库重开](../../../crates/activity/tests/contracts/classification_color.rs) · [原始报告](https://github.com/Ceceliaee/Patina/issues/27)
