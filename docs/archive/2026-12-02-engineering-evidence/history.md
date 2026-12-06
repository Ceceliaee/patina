# 历史缺陷与回归性质

截至 2026-12-02，冻结输入包括提交 `51ba0746` 和其上未提交的工作区。原始故障、修复提交、回归测试和发行说明往往是同一事件的不同记录。登记表使用原始出处定位；其中仍有复合说明和未判明的提交，整个项目的独立缺陷总数尚未确定。

## 来源与口径

- [提交与标签](history-commits.tsv)含主线祖先 1,423 项，起点为 2026-04-01 的 `7635199b`，终点为 2026-12-01 的 `51ba0746`。另有三个本地工作区快照、一个未合入的贡献分支头、一个仅在分支外的发行标签 `v0.2.0`，合计 1,428 项、74 个标签。快照仅登记对象标识。
- 主线中有 249 条 `fix` 标题，另有 26 条其他故障关键词命中、243 条仅由新增测试声明命中、266 条仅由测试路径变化命中。其余 639 条保留提交标识，仍可检查差异。通过逐提交差异识别 3,173 个新增测试名称实例，其中 953 个在冻结树同一路径仍有同名 Rust 函数。部分声明来自移动或重命名文件。该数字不能作为通过用例数或独立缺陷数。
- [发行说明与归档索引](history-discovery.tsv)记录 297 份归档 Markdown 的文件、复现相关行号和公开 Issue 引用，以及 Fixed 标题以外的六条修复字样命中。`CHANGELOG.md` 行号均取冻结版本。[缺陷登记](history-defects.tsv)覆盖 149 条非空 Fixed 说明。将重复的旧版登录偏好记录合并，另拆分了跨显示器挂件、图标、热力图及网页、备份等独立修复。由 `test:` 提交引入的图标测试隔离修复另行登记。
- [公开 Issue 索引](history-issues.tsv)含 65 条，其中 57 条关闭、8 条开放。来源为仓库公开查询 `repo:Ceceliaee/patina is:issue is:open` 与 `is:closed`。按标题分出 21 条 Bug 报告、3 条混合报告。#22 与 #25 回溯至同次产品改名和历史恢复工具；#17 的当事人确认恢复跨过午夜；#19 缺原触发条件；#80 在清理后重新生成了 WebView 缓存。逐项说明保留在公开索引，检索结果未返回标签。
- [275 条修复候选](history-fix-intake.tsv)逐条列出有信号的提交、一个相关改动路径、原断言位置与当前同名测试数。[新增测试](history-regressions.tsv)含 97 个修复相关提交中的 507 个声明实例。另从 210 个提交识别到 514 个增加断言的文件差异，包括自行封装 `runTest` 的旧测试。[断言差异](history-assertions.tsv)

提交登记中的 `example_at_baseline` 是同路径函数查找线索。复核时用 `git show <提交> -- <路径>` 读断言和生产变更，再从当前 Cargo 入口实际运行。缺陷登记里的关联提交可用于定位；直接对照过的旧实现见下表。

旧 React/Tauri 前端、原浏览器验收和旧侧边挂件分别由 `d7c3213c`、`99586d19`、`60cf0b4b` 删除。退役项写清原有的消费者。自定义资料位置、v1.10.0 升级、系统登录和原生窗口仍有当前消费者，以各自的现行行为记账。[存储与兼容](history-storage.md) · [登录与交接](history-login.md) · [长时资源报告](history-resources.md) · [桌面更新](history-update.md) · [网页、分类和统计](history-read-models.md) · [设置菜单与浮层](history-ui.md) · [从归档补出的缺陷](history-archives.md) · [候选提交逐组判读](history-intake.md)

## 登记结果

<!-- inventory-summary -->
登记 189 条来源记录，其中 56 条有性质和能区分缺陷的旧行为或受控反例，77 条有固定样例或可直接复核的修复事实，1 条只在旧发行实现通过，20 条仍有明确未决条件。另有 31 条原消费者退役、3 条上游依赖记录、1 条维护记录。[逐条登记](history-defects.tsv)

按全部来源计算，性质覆盖为 **56/189**。只看仍有产品、文档或发布契约的 154 条，性质覆盖为 **56/154**。这个分母保留旧版样例和未决项，排除退役、上游和纯维护。固定样例只证明其断言中的具体输入；文档链接等可直接查验的事实没有计入性质。[范围与判据](history-defects.tsv)

275 条修复候选逐条判读原代码，其中 121 条已关联登记事件，52 条的差异未建立独立应用缺陷，47 条定位到已退役的原实现，55 条保留了具体行为变化，仍需证明当前等价性、负向观测或独立事件身份。这些提交可与发行记录重叠，两种分母分别统计。[源码处置](history-fix-intake.tsv)
<!-- end-inventory-summary -->

未决项的 `validation_owner` 标明当前代码或运行环境，`remaining_verification` 给出能判定原问题的输入、操作和观测。固定样例和仅在旧版通过的条目另列 `evidence_limit`，说明现场系统、选定输入、缺少可比旧版本或未执行部署端等限制。部分历史说明同时包含多个问题，一条提交也可能参与多次修复，登记比例无法外推到历来所有独立缺陷。新发现的快照搬迁、图标、WebDAV、工具发布和窗口表现问题，在对应分表中注明首次观察的版本。

20 项未决中，4 项缺原事件的运行样本，3 项需要允许执行指定工具或更新器测试的 CI，3 项混合公告仍缺独立的触发条件。其余 10 项各有具体系统观测，其中有真实系统登录/升级、输入法选词、不同 DPI 的图标、Explorer 托盘和 Win+D、物理屏幕边缘像素、开发版与实际安装版并存。主窗崩溃重建、64 次 GDI 资源计数、原生标题栏和三态 DWM 客户区等相邻能力已实际验证。唯一的 `released-example` 是 L549 的站点跨域读取，旧 Worker 的两个 Origin 各测 GET / OPTIONS，当前部署端没有对应回读。[逐条条件](history-defects.tsv) · [原生像素和窗口状态](history-ui.md)

### 已发布代码的原始用例

从标签 `v1.10.0` 取出原始源码和测试。37 个独立 TypeScript 模型入口均以 Node 的实际入口运行并通过。范围包括分类草稿、图标缓存、网页、历史、趋势、导出时间范围、Mini 和更新状态。依赖按对应锁文件的 SHA-512 核对，临时工作区只允许读入模型资料。[旧版入口、退出码和断言行号](history-legacy.tsv)

另外对 20 个具体修复提交建立父版本与修复版本两份生产树，两侧都使用修复提交的同一套测试。30 组执行中，16 组在父版本出现断言失败且修复版本通过，5 组两侧均通过。8 组父版本缺少测试需要的接口或返回其他异常，另有 1 组修复版本本身引用了该树没有的模块。后九组保留原始诊断。可区分的例子包括 `e1ee2215` 截断分类标识、`a6234a73` 将活跃天数 3 算成 2、`f115c11b` 用迟到的子项图标覆盖父项、`cbddd4f8` 在删除网站记录后继续显示旧卡片，以及 `28205a28` 的父版本将底层请求及完整网址添加到更新错误中。[逐组运行](history-controls.tsv)

`b8dd1799` 的完整测试因父版缺少历史页偏好接口而提前结束。另从同一套测试单独取出应用和类别两条短空档断言，在各自原始生产树上执行，父版两条都失败，修复版两条都通过。当前时间线按三种合并阈值和八种空档，分别校验应用和类别的分段数、起止和有效时长。另对原提醒录入回调提交五种输入，父版接受了未知和被排除的程序，修复版只接受实际已有程序的两种拼写。这些定向对照单列，均不占上述 30 组完整入口的分母。[现行时间线](../../../apps/patina-ui/src/features/history/timeline.rs) · [现行提醒选择](../../../apps/patina-ui/src/features/tools/target_picker/tests.rs)

## 正反对照

| 原始缺陷与消费者 | 生成输入和独立期望 | 可区分的旧行为 |
| --- | --- | --- |
| [尾标题被算作整段会话](../../archive/2026-12-01-data-integrity-and-engineering-quality.md#让尾标题只证明它实际能证明的内容)，影响历史、标题排行、展开明细 | 三个连续一分钟单元，穷举 8 种原生采样掩码和一种有明确边界的精确导入；起点取当地午夜前 3、2、1 分钟及午夜。36 个独立日期实例分别查午夜前后两天。在插入后、正常重开后、正式预览并覆盖恢复后核对，共 216 个日观测。期望只枚举属于所选日的已观察单元，逐项比较应用用时、标题名、区间首尾、有效时长、来源和次数。[生成用例](../../../crates/activity/tests/contracts/storage/title_property.rs) | 在冻结工作区的独立副本恢复 `51ba0746` 的旧开库函数，缩为一条三分钟会话、零个样本。首读通过，普通重开凭空出现 180,000 ms 的具名标题。旧 v1.10.0 快照及十分钟固定样例另行通过。[固定样例](../../../crates/activity/tests/contracts/storage/title_evidence.rs) |
| `5cc2ab4a`，分类与统计误给显式进程后缀追加 `.exe` | 穷举四个文件主名、三种显式后缀和三种大小写、引号及空格拼写，逐项要求还原原身份，重复解析保持相同结果。[进程身份](../../../crates/activity-model/src/tracking/session_identity.rs) | 将 `resolve_app_override_executable` 换回修复提交父版本函数，首个 `reader.game` 被错误归为 `reader.game.exe`。 |
| `1e3e898c`，系统快照与快捷方式对同一程序使用等价路径时标题别名无法合并 | 两个目录、两个文件名、两种目录写法和两种文件名大小写；检查同一现存文件的匹配键以及删除后查找结果。[Windows 路径测试](../../../crates/windows-integration/src/windows/app_metadata/title_aliases/tests.rs) | 换回父提交的 `local_path`，普通路径与带 `support/..` 的路径得到不同匹配键。 |
| `77de0d96`，资源管理器、壁纸和桌面窗口的活动身份 | 七种真实窗口角色，组合进程名及窗口类大小写、空闲状态。按角色独立标记可追踪性，检查文件夹仍记录、桌面和空闲不记录。[前台规则](../../../crates/activity-model/src/tracking/process_filters.rs) | 分别恢复拒绝所有 Explorer 和去掉桌面过滤，前者漏掉文件夹，后者将无标题壁纸窗口计入活动。 |
| 系统“打开方式”、后台更新程序和临时安装进程被计入追踪；独立卸载软件应继续记录 | 给六种已知角色的每个字节位置生成大小写分界，校验归类不变及真实应用仍可跟踪。[进程过滤](../../../crates/activity-model/src/tracking/process_filters.rs) | 分别去掉 Open With、更新程序、临时进程的原过滤条件，三个对照分别错误接受 `OPENWITH.EXE`、`HRUPDATE.EXE`、`PACKAGE-3.4.TMP`。 |
| 同名标题隔着其他窗口活动时曾合并成单段 | 四个时间单元的每个位置取空白、A 或 B，逆序写入 81 种输入，按顺序逐段核对起止及实际占用。[标题时间线](../../../crates/activity-model/src/window_titles.rs) | 临时按标题跨段合并后，A、B、A 错误成为一个覆盖中间时刻的 A 段。 |
| 不同语言的更新说明同时显示或取错语言 | 四种语言、两段可空说明、两种行尾和两种留白共 64 组，另加 16 组没有标记的旧说明和缺省输入。逐项核对首选及缺少首选时的回退。[更新说明测试](../../../apps/patina-ui/src/features/about/dialogs.rs) | 始终展示整段输入或始终选择中文，都会在有明确首选或应为空的样本失败。`6bd1bb81` 之前由旧视图直接展示原说明。 |
| Web Sync 的公开网页地址在进入持久化模型前丢失 | 两种协议、两个主机、四种路径/查询/锚点及两种隐私状态共 32 组，校验保留的完整地址与规范域名。隐身情况下没有可记录输入。[网页输入](../../../crates/activity-model/src/web_activity.rs) | 单独编译同一模块，恢复 `502c6f17^` 的原始 `url: None` 分支，首个普通标签页就丢失了完整地址；恢复当前分支通过。 |
| 首页或历史首次读取时使用上次的分类、名字、颜色 | 实际文件库写入两个名字、两个类别和两种颜色。四组热读及四组正常重开逐次核对 Today、History、Data 返回的身份、颜色及 45 分钟用量。[跨页面契约](../../../crates/activity/tests/contracts/classification_color.rs) | 旧 `1a98f7a9^` 的实际首页读取入口和旧分类器返回 Previous、other、灰色。`1a98f7a9` 的首页及历史入口各通过 8 组。旧运行仅替换 SQLite 的读取依赖，保留当时实际快照与映射代码。 |
| 图标缓存以大小写敏感的程序名查找，测试中的失败缓存也曾跨资料生效 | 同一文件名的 14 个大小写分界应返回同一图标与时间戳。另在两个独立内存数据库中，以同名程序、两种包身份和三种延迟验证一方失败时另一方仍可取得图标。[缓存读取](../../../crates/activity/src/data/repositories/icon_cache.rs) · [刷新隔离](../../../crates/activity/src/data/tracking_runtime/icon_refresh_tests.rs) | `c0bd22ca^` 的原 SQLite 查询只命中 1/14，修复后为 14/14。编译 `db96614f^` 的原静态缓存函数，首个资料记下失败后第二个资料立即被跳过。 |
| 品牌名直接拼接更新、安装或卸载字样的后台程序进入活动记录 | 三种品牌、三种后缀、两种大小写，并改变名称与标题是否确证维护角色，共 54 组。缺少身份确证的正常窗口继续记录。[已保存事实的筛选](../../../crates/activity-model/src/activity_read_model.rs) | 运行 `c1d0a1c8^` 的实际 JS 过滤器时，名为 EditorUpdate 的 editorupdate.exe 被当作普通活动。修复版本通过同组断言。 |
| 常用设置一部分写入后下一项失败，重读混合了新旧值 | 正式设置请求修改缩放、暂停与标题采集，分别在三个写入点注入 SQLite 错误，检查原值、重试结果和重开后的值。[设置服务契约](../../../crates/activity/tests/contracts/services.rs) | `883ae6e7^` 的实际顺序写入器接入 SQLite。第二及第三项触发错误时分别留下 1、2 个已提交的新值。 |

前两组 SQLite 资料和 Windows 路径均使用临时合成内容。文件路径对照在本机默认的大小写不敏感临时目录验证。所有原始活动均已关闭，历史日、范围和末次采样时间固定。生成标题的午夜以当地历法计算。仅在存储函数的独立副本替换历史实现；后续对照使用独立临时编译目录。首次交错使用 Cargo 目标目录时命中过期对象，该次正例结果作废，重新编译涉及的当前 owner 后再次通过。

## 复验

### 分析页面布局

v0.4.4 的原修复 `b2a5f452` 同时更改旧首页、历史、数据组件。当前数据页把四项指标排在趋势上方。GPUI 用 810×540、1080×720、1600×900 三种逻辑视口配合 125%、100%、150% 缩放，核对两端指标对齐图表、四个纵轴标签不重叠且高度至少 12 个逻辑像素。年度热力图中相隔 50 周的两格跨度至少达图宽的 65%，每周有七行。切换范围尚在读取时，指标、曲线和热力图基准格保留原位；拒绝后可重试，新结果替换旧行。预读完整、仅收到周数据、预读已失效和年数据失败四种首访都会呈现同一批周/年事实。[数据页](../../../apps/patina-ui/src/features/data/tests/mod.rs) · [首访用例](../../../apps/patina-ui/src/features/data/tests/first_visit.rs)

首页和历史页另从各自入口在三档尺寸和缩放下测量全部 24 个小时列。四段轴标签留在柱图下方，覆盖各自六列，标签之间无明显重叠。这些检查在 GPUI 布局完成后读取几何，Windows 系统 DPI、多显示器和合成后像素分别在相应条目登记。[首页用例](../../../apps/patina-ui/src/features/today/tests/mod.rs) · [历史用例](../../../apps/patina-ui/src/features/history/tests/mod.rs)

旧应用趋势、累计趋势和热力图的标题共用面板内边距。v0.7.2 的三个面板在 830 与 1280 像素宽时由实际 CSS 类取出 24、20、24 像素，v0.7.3 均为 24 像素；680 像素宽时两版都为 20 像素。现行三个标题跨两个页面，在上述三个宽度逐项测得相同的相对缩进。冷热力图两次拒绝后，页面保留可点击的重试；第三次读取成功才显示周和年资料。另在范围读取中检查旧日期、四项数值及图表位置，并滚到热力图底端确认切换年份不会制造额外空白。[现行布局和重试](../../../apps/patina-ui/src/features/data/tests/first_visit.rs) · [范围和指标](../../../apps/patina-ui/src/features/data/tests/mod.rs)

修复前的历史记录弹窗，从十条应用记录切到空网页时由 511 逻辑像素缩至 153。修复后保留可收缩的列表区域。在同一窗口三次切换应用和网页、转到上一天并等待回复后，弹窗高度都保持不变。历史窗口七项无头测试全部通过。对应发行说明另提到设置快照滞留；在已打开的存储设置连续刷新两次，第一次数据目录消失、第二次返回另一目录，路径、占用字节及按钮状态均与当前回复一致。[记录弹窗](../../../apps/patina-ui/src/features/history/tests/scrolled_details.rs) · [目录刷新](../../../apps/patina-ui/src/features/settings/storage/feedback_tests.rs)

### Windows 图标与子进程证据

`6610db44` 的父版在单色图标缺颜色位图时提前返回，遗失已经取得的掩码位图。将原修复前后两个句柄初始化片段分别编译，并对 Windows 原生单色图标重复 64 次，旧程序的 GDI 对象增加 64，修复后增加 0。当前用例迁移模块后仍以旧的完全限定名启动子测试，曾在运行零项时返回成功。现已根据实际测试名重新进入，并要求子进程输出检查完成标记。音频通知生命周期也修正了旧模块名，重新确认缓冲溢出、通知重建及断开释放。[图标原生用例](../../../crates/windows-integration/src/windows/icon.rs) · [音频设备用例](../../../crates/windows-integration/src/windows/audio/native/tests.rs)

### 定向命令

从仓库根运行下列用例组。Rust 会将首个过滤器作为子串；成功摘要须包含实际运行的用例。

```sh
cargo test --locked -p patina-activity --test contracts storage::title_
cargo test --locked -p patina-activity-model dotted_process_identity_survives_wrapping_case_and_repeated_resolution
cargo test --locked -p patina-windows-integration --lib windows::app_metadata::title_aliases::tests::
cargo test --locked -p patina-activity-model --lib tracking::process_filters::tests::
cargo test --locked -p patina-activity-model --lib repeated_titles_do_not_span_intervening_foreground_activity
cargo test --locked -p patina-activity-model --lib active_tab_sanitizer_preserves_full_url_for_export
cargo test --locked -p patina-activity --test contracts saved_app_appearance_reaches_today_history_and_data_after_each_edit
cargo test --locked -p patina-ui --lib --features test-support tagged_release_notes_select_one_available_language
```

上述八个过滤器分别通过 2、1、3、3、1、1、1、1 项。Web Sync 临时占用端口后恢复监听的具名用例通过 1 项。活动模型随后整库通过 91 项，存储库通过 48 项。活动库早先通过 465 项、7 项忽略，活动契约通过 29 项、3 项忽略，UI 无头库通过 92 项、3 项忽略；后续新增性质由具名入口覆盖。各独立资料均为合成输入。
