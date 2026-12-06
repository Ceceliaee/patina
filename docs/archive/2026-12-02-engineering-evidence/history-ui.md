# 设置菜单、主题和浮层的历史核对

这十一条发行记录涉及旧 React 控件和 Windows 标题栏。主窗现在使用 GPUI。原实现的提交固定故障条件，现行检查从设置页、分类卡、历史详情、真实 SQLite 偏好接口和原生标题栏进入。[发行说明](../../../CHANGELOG.md) · [中央登记](history-defects.tsv)

| 发行行 | 原故障与现行结果 |
| --- | --- |
| 335 | `155d311c` 的浏览器样例在相同内容的选项数组重建后，用 Enter 提交先前键盘高亮的选项。本轮从设置页已保存的英语打开语言菜单，按 Home 移到中文，刷新整个窗口让下拉选项重新生成，再按 Enter。窗口语言与设置导航按钮名称均变为中文。这个样例固定了相同顺序、相同内容的刷新条件。[原生下拉](../../../crates/quietpro/src/controls/dropdown.rs) · [主窗交互](../../../apps/patina-ui/src/windows/main/tests/mod.rs) |
| 1510 | `28205a28` 为保存配色增加独立回调，原先共用的设置保存回调也清除了语言预览。本轮从待保存的中文草稿开始，在深色库选择 Nord 并确认。收到的一次正式写请求前后语言均为已保存的英语；回复成功后窗口继续显示中文。随后取消整页草稿，英语恢复，已确认的 Nord 仍在。[配色保存](../../../apps/patina-ui/src/features/settings/schemes.rs) · [主窗交互](../../../apps/patina-ui/src/windows/main/tests/mod.rs) |
| 1605 | `96d8ffed` 将旧弹窗关闭接回撤销配色预览。本轮实际点击取消，选色时预览为 Nord，已保存的配色始终保持原值。取消后预览清空、零次写请求，中文语言草稿仍生效。原生 Windows 场景另有 Dracula 预览后 Escape、Nord 确认写库、浅色保存失败与重试的脚本；2026-11-18 归档记录了真实主题预览验收。[主窗交互](../../../apps/patina-ui/src/windows/main/tests/mod.rs) · [Windows 场景](../../../apps/patina/tests/pages/schemes.rs) · [实屏归档](../../archive/2026-11-18-rust-gpui-architecture.md) |
| 1579 | `db31df35` 修正启用本地化时多处沿用旧语言。设置切换时已实际观察导航标题更新。现行历史日历、数据范围日历和热力图在渲染时从当前语言读取同一组星期，28 个期望标签覆盖四种语言各七日。正式偏好写入后，用同一连接池和重新打开的文件库分别核对内置分类 `Game → Игры → Juegos → 游戏`，自定义显示名称四次均保留。旧 Widget 于 `b852b382` 删除。现行 Mini 按当前语言读取折叠状态和加载反馈。归档的 Windows 测试在两种尺寸、四种语言下预览或保存语言并重复切换七页。[星期生成](../../../apps/patina-ui/src/features/page_controls/mod.rs) · [星期样例](../../../apps/patina-ui/src/features/data/range_picker.rs) · [分类读取](../../../crates/activity/src/recording/classification_rules.rs) · [Mini](../../../apps/patina-ui/src/windows/mini/mod.rs) · [Windows 归档](../../archive/2026-11-18-rust-gpui-architecture.md) |
| 1964 | `32ea8609` 移除了确认弹窗和保存提示的旧 React 纵向位移与缩放。现行主窗口用待保存设置触发确认框，比较两端按钮在连续绘制帧中的位置。保存提示的首帧、16、80、160 毫秒和再次触发后的尺寸与位置一致。[主窗交互](../../../apps/patina-ui/src/windows/main/tests/mod.rs) · [确认框](../../../crates/quietpro/src/controls/dialog.rs) · [保存提示](../../../apps/patina-ui/src/windows/main/save_toast.rs) |
| 1965 | `32ea8609` 在显示旧颜色浮层之前确定锚点，减少打开后的第二次定位。本轮用分类目录里的真实颜色按钮打开当前编辑器，在鼠标松开后的第一帧和 16、80、160 毫秒采样整个面板，位置和尺寸完全相等。[分类交互](../../../apps/patina-ui/src/features/classification/tests/mod.rs) · [颜色编辑器](../../../apps/patina-ui/src/features/classification/color_picker.rs) |

本轮定向运行通过五个 GPUI 用例和一个真实 SQLite 用例。菜单刷新、主题确认和主题取消共用一条窗口轨迹；发行记录的数量与测试用例数分别统计。Windows 历史实屏记录使用其原归档日期。本机受隔离的 `pages` 验收由 CI 执行。[质量边界](../../quality.md)

12 月 2 日在独立 Windows 桌面打开真实主窗，依次点击分类卡颜色、未保存草稿的导航按钮、保存按钮。成功回复后才读取保存提示。三个控件各采集首个已绘制帧及约 16、80、160 毫秒后的 DirectX 图像。下表坐标为逻辑像素，同一控件四次的位置、尺寸及四个设备像素宽的边缘 RGBA 指纹均相同。测试对合成记录运行，采样的是应用提交的渲染场景。[原生采样与断言](../../../apps/patina-ui/src/features/classification/tests/transient_frames.rs)

| 控件 | 首帧左上角 | 首帧宽 × 高 | 边缘指纹 |
| --- | --- | --- | --- |
| 颜色编辑器 | (467.2, 323.2) | 280 × 311.2 | `2fad9c1acdea281c` |
| 未保存确认 | (324.8, 291.2) | 429.6 × 137.6 | `98b296c50e353af4` |
| 保存提示 | (1012.8, 44) | 59.2 × 32 | `d17be4ae36920164` |

在 Windows 仓库根执行 `cargo test --locked --offline -p patina-ui --features test-support,native-tests --lib opening_a_color_editor_confirmation -- --ignored --nocapture --test-threads=1` 可复验该用例。原始输出保存在 `artifacts/repository-challenges-20261202/history/ui-transient-frames.txt`。

在仓库根执行 `python artifacts/repository-challenges-20261202/history/menu_theme_controls.py`，可重放三组旧代码对照。语言菜单直接执行原依赖数组和 effect，重建相同内容的数组，并模拟 React 的依赖相等判定。主题取消直接执行原有打开、点选、取消处理器；主题确认从 JSX 确认入口追到实际设置回调，给前后版本传入同一份已保存值与独立语言草稿。两种起始选择、浅深两个主题库及两种语言预览分别得到旧版 0/2、修后 2/2。原回调对照使用合成状态，现行入口另有上表的真实 GPUI 交互。结果在同目录的 `menu-theme-controls.json`。

## 长列表与上下展开

以下三条引用同一批合成资料。现行应用详情包含 32 组活动，每组 12 个不同的长文档标题与网址。测试从真实记录卡、详情按钮、滚轮、指针划过和浮层进入，覆盖旧 `f115c11b` 原用例的三个窗口组合。尺寸分别为 1280×820、1100×736、900×600，缩放分别为 100%、125%、150%。[现行交互](../../../apps/patina-ui/src/features/history/tests/scrolled_details.rs)

| 发行行 | 已观察的行为 |
| --- | --- |
| 214 | 滚到外层第 32 组后，指针在最后几张卡上反复移动，最后一张始终完整可见且位置不动。标题浮层的滚动区域与外框左右和下边各有至少 8 个逻辑像素的间距，滚到底能读到完整的第 12 项。三个尺寸各通过一次。[历史记录卡和标题列表](../../../apps/patina-ui/src/features/history/records.rs) |
| 1366 | `c1d0a1c8` 区分旧窗口滚动与浮层内部滚动。现行标题列表滚到第 12 项后，连续划过第 10、11、12 项，浮层仍在原位置。经过提示延时，实际 Tooltip 含最后一条网址，四条边均在窗口内。原有窗口测试另验证时间线弹层打开后背景提示被遮挡。[浮层交互](../../../apps/patina-ui/src/features/history/tests/scrolled_details.rs) · [背景提示用例](../../../apps/patina-ui/src/features/history/tests/mod.rs) |
| 1367 | QuietPro 下拉在下方空间充足时向下展开，靠近底边时向上展开，两次点选分别切到另一项、再切回原项。历史详情第一组在大窗口向下打开，最后一组在小窗口向上打开。旧 `c1d0a1c8` 还规定历史详情按钮展开时指向面板。现行历史与数据标题详情曾一律用向下箭头，原分支在两个上开位置本应画 `chevron-up.svg`，实际给出 `chevron-down.svg`。修复后两个消费者依据同一面板锚点选图标，左右对齐、向上或向下、开或关的八种组合全部通过；关闭时均向右。[共享方向与反例](../../../apps/patina-ui/src/features/page_controls/title_details.rs) · [下拉控件验收](../../../crates/quietpro/tests/headless.rs) · [历史详情](../../../apps/patina-ui/src/features/history/records.rs) · [数据标题详情](../../../apps/patina-ui/src/features/data/titles.rs) |

## Windows 标题栏和窗口边角

在独立 Windows 桌面打开真实主窗，点击同一标题栏的最大化和恢复按钮。原 v0.4.3 React 标题栏的图片来自应用图标。旧透明窗口只在外层使用 8 px 圆角，最大化时外层改为 0。现行主窗自己绘制客户区，操作系统管理窗口外框。[主窗布局](../../../apps/patina-ui/src/windows/main/mod.rs) · [原生采样用例](../../../apps/patina-ui/src/windows/caption/tests/native_edges.rs)

| 发行行 | 实测与边界 |
| --- | --- |
| 1722 | 标题栏左端的 18 个逻辑像素在本机 125% 缩放下覆盖 23×23 个设备像素。逐点比较这一区域与 256 像素品牌 ICO 图层按面积缩小、叠到同色背景的结果，三种窗口状态的 RGB 通道平均绝对误差均为 3.37（0–255）。旋转 180° 的错位对照为 20.01，空白为 28.81。另从同轮 2.1.0 桌面候选程序以只读资源映射提取品牌组 1，16–256 像素共 16 个图层逐字节等于仓库 ICO。该结果覆盖应用标题栏的品牌图像；测试宿主的任务栏图标独立设置。[品牌 ICO](../../../apps/patina/assets/icons/icon.ico) · [PE 资源定义](../../../packaging/windows/executable.rc) |
| 1721 | 实际 Win32 最大化标志按「否、是、否」变化。DWM 报告启用合成、窗口未隐藏，三个状态均采用系统默认圆角。扩展外框从 `(604,236)–(1956,1137)` 扩至 `(0,0)–(2560,1380)`，再回到初始坐标。三个客户区各取四角的 8×8 设备像素，十二块全部为不透明 `#F4F4F4`。正常与恢复客户区均为 1350×900，最大化为 2560×1380。应用客户区和系统属性已有测量，桌面最终合成后的框外像素、阴影与圆弧轮廓仍待实屏核对。 |

在 Windows 仓库根执行 `cargo test --locked --offline -p patina-ui --features test-support,native-tests --lib native_main_caption_matches_packaged_icon -- --ignored --nocapture --test-threads=1` 可重复三态采样。本地 `history/windows-caption-states.txt` 保留读数，`history/check_caption_icon.py` 与 `history/caption-icon-pe.json` 分别提供 PE 资源对照和各层 SHA-256。
