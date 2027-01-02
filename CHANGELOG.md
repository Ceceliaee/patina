# Changelog

[版本与发布](docs/release.md)

## [Unreleased]

Release: 待定。
App note: 待定。
App note en: TBD.

### Added

### Changed

### Fixed

### Removed

### Internal

## [2.2.6] - 2027-01-02

Release: 「历史」支持按浏览器查看当天的网站排行和用时占比。修复了部分应用用时漏记或归属错误的问题。音视频播放结束后，已确认的播放时长会保留。
App note: 「历史」支持按浏览器查看当天的网站排行和用时占比。修复了部分应用用时漏记或归属错误的问题。音视频播放结束后，已确认的播放时长会保留。
App note en: In History, you can now filter the daily website ranking by browser to see the time spent on each site and its share of the total. Fixed issues that could cause Patina to miss app usage or count it toward another app. Recorded playback time is now preserved when audio or video stops.

### Added

- 在「历史 → 当日分布 → 网页」中，若当天有多个浏览器的网页记录，点击堆叠的浏览器图标即可按浏览器查看网站排行和用时占比。选择「全部浏览器」或切换日期可恢复汇总。Refs [#96](https://github.com/Ceceliaee/patina/pull/96)

### Fixed

- 修复了操作浮动窗口时，部分应用的使用时长可能漏记或记到其他应用的问题。
- 修复了部分应用因进程名与 Windows 组件相似而被跳过的问题。
- 修复了视频或音频播放结束后，已记录的播放时长可能减少或归零的问题。

## [2.2.5] - 2026-12-29

Release: 首次安装 Patina 时，可以分别选择是否立即运行、创建桌面快捷方式和登录 Windows 时自动启动。三项默认勾选，升级会保留已保存的设置。卸载会清理这次安装的启动项，默认保留资料。若选择删除资料，点击卸载后会直接删除默认资料库中的记录和偏好，保留备份和自定义位置的数据库。
App note: 首次安装 Patina 时，可以分别选择是否立即运行、创建桌面快捷方式和登录 Windows 时自动启动。三项默认勾选，升级会保留已保存的设置。卸载会清理这次安装的启动项，默认保留资料。若选择删除资料，点击卸载后会直接删除默认资料库中的记录和偏好，保留备份和自定义位置的数据库。
App note en: When you first install Patina, you can choose whether to run it right away, create a desktop shortcut and start it when you sign in to Windows. All three options are selected by default. Upgrades keep your saved settings. Uninstalling Patina removes its startup entry and keeps your data by default. If you choose to delete your data, clicking Uninstall deletes records and preferences in the default data folder without further confirmation. Backups and databases in custom locations are kept.

### Changed

- 首次安装时，英文向导会让你选择安装目录和开始菜单文件夹。勾选「Do not create shortcuts」可跳过开始菜单快捷方式。
- 完成页的「Run Patina」「Create desktop shortcut」和「Run at startup」默认勾选，可分别取消。点击「Finish」后才会执行所选操作。升级和保留资料重装时沿用已保存的自启动设置。
- 卸载时默认保留资料。若勾选「Delete the application data」，点击「Uninstall」后会直接删除默认资料库中的记录和偏好，不再二次确认。备份和自定义位置的数据库会保留。

### Fixed

- 修复了卸载后 Windows 的「启动应用」中可能残留失效启动项的问题。卸载只清理指向本次安装的启动项。

## [2.2.4] - 2026-12-23

Release: 重启 Patina 后，首次打开已缓存的插件更快，切换插件也更流畅。Patina 会保留浏览器同步的网站图标，也能从原网站补取 Firefox 缺失的图标。桌面导出保留你选定的文件名，替换已有文件前会请你确认。Markdown 摘要只统计所选时段，浏览器和网页重叠的用时只计一次。更新包地址失效时，Patina 会重新检查更新，改用其他地址或版本前会请你确认。
App note: 重启 Patina 后，首次打开已缓存的插件更快，切换插件也更流畅。Patina 会保留浏览器同步的网站图标，也能从原网站补取 Firefox 缺失的图标。桌面导出保留你选定的文件名，替换已有文件前会请你确认。Markdown 摘要只统计所选时段，浏览器和网页重叠的用时只计一次。更新包地址失效时，Patina 会重新检查更新，改用其他地址或版本前会请你确认。
App note en: Cached plugins open faster after you restart Patina, and switching between plugins is smoother. Patina saves site icons from your browser. When you use Firefox, Patina can fetch missing icons from the original site. Desktop exports keep the file name you choose and ask before replacing an existing file. Markdown summaries count only time within the selected range and count overlapping browser and website activity once. If an update link no longer works, Patina checks again and asks before using a different link or version.

### Changed

- Patina 会把编译好的插件缓存在本机。重启后，只要缓存仍然有效，打开插件时就能省去重复编译，减少等待时间和内存占用。切换插件时，Patina 会在后台保存你的选择，让新页面更快显示。
- Patina 会保留浏览器同步的网站图标。Firefox 系浏览器同步 HTTPS 网页时，如果只提供了图标地址且本机缺图，Patina 可向原网站补取图标。只有确认系统和环境均未配置代理时才会直连，代理不可用时会跳过下载。匿名统计、查看历史和导入数据都不会触发下载。

### Fixed

- 桌面导出会保留保存窗口中选定的文件名。例如，选择 `report.v2` 导出 CSV 时，不会改写已有的 `report.csv`。替换文件前，Patina 会显示目标路径，请你确认。
- 导出 CSV 或 Markdown 时，正在进行的活动只计到最后一次有效采样。桌面端和命令行都会显示因缺少有效时长而跳过的记录数。Markdown 摘要只统计所选时段，跨日明细保留原始起止时间。如果使用浏览器 10 分钟，其中 7 分钟在浏览网页，摘要只计 10 分钟。
- 用桌面端默认的 CSV 格式迁移记录后，将另一台电脑的备份合并回原电脑时，Patina 会跳过完全匹配的应用记录。导入 CSV 时，Patina 不会为重复记录、已归类的应用或分类冲突的应用另建分类。恢复预览和确认窗口会用当前界面语言说明备份是否兼容。若备份使用了更新的数据库结构，会提示先升级 Patina。
- 「历史」暂时无法读取显示偏好时，仍可查看当天记录。重试成功后，切换「当日分布」的显示方式不会重置时间线的选择。
- 更新包下载地址失效时，Patina 会重新检查一次更新。即使已开启自动更新，改用其他地址或版本前也会请你确认。

### Internal

- 大批量导出按所选字段读取标题、网址和图标。Markdown 分段写入文件，Parquet 分批写入，减少同时保留的数据量。
- 仅在安装包地址返回 HTTP 404 或 410 时触发本次重查。已验证界面操作，更新器的下载与重启恢复用例尚未运行。

## [2.2.3] - 2026-12-22

Release: 更新官方插件前，可以查看新版说明和权限变化。窗口最大化或全屏时，页面和弹窗会自动调整布局，文字和图标最高可放大至 125%。「提醒」中的目标搜索框改用较小字号显示提示文字。「历史」「数据」等页面的选中项不再上下贴边。全屏时，过长的分类名不再挤占应用名称的空间。
App note: 更新官方插件前，可以查看新版说明和权限变化。窗口最大化或全屏时，页面和弹窗会自动调整布局，文字和图标最高可放大至 125%。「提醒」中的目标搜索框改用较小字号显示提示文字。「历史」「数据」等页面的选中项不再上下贴边。全屏时，过长的分类名不再挤占应用名称的空间。
App note en: You can review release notes and permission changes before updating an official plugin. When you maximize the window or enter full screen, pages and dialogs adapt to the available space. Text and icons scale up to 125%. The target search box in Reminder uses smaller placeholder text. Selected options in History, Data, and other views now have even spacing above and below. In full screen, long category names no longer crowd out app names.

### Added

- 更新官方插件时，可在确认窗口查看新版有哪些变化。没有可用的说明时，窗口会提示「此版本暂无更新说明」。

### Changed

- 最大化窗口或进入全屏后，「今天」「历史」「数据」中的图表会根据可用空间调整大小。标题栏、导航栏、弹窗和悬浮提示随页面一起缩放。还原窗口后仍使用原来的缩放设置。
- 更新官方插件时，确认窗口只列出新增和不再需要的权限。如果新版要求登录已购买该插件的账户，或取消了购买要求，窗口也会提示。首次安装时仍会列出全部权限。
- 「提醒 → 使用限制」中的目标搜索框与「定时提醒」中的内容输入框统一用小号字显示提示文字。搜索词和选中的目标仍使用原字号。

### Fixed

- 在「历史 → 当日分布」和「数据 → 活动热力图」等处切换选项时，选中项的高亮背景与外框之间留有均匀的间距。
- 全屏或最大化时，「分类」页会用省略号显示过长的分类名，给应用名称留出空间。将鼠标悬停在分类名上即可查看全名。

## [2.2.2] - 2026-12-20

Release: 在「插件市场」安装和更新免费插件无需登录。「工具」更名为「插件」。新安装的 Patina 不再预装「提醒」和「专注」，升级时保留已安装的插件、启用状态和数据。
App note: 在「插件市场」安装和更新免费插件无需登录。「工具」更名为「插件」。新安装的 Patina 不再预装「提醒」和「专注」，升级时保留已安装的插件、启用状态和数据。
App note en: You can install and update free plugins from the plugin market without signing in. The Tools page is now called Plugins. New installations no longer include Reminder or Focus. Upgrading keeps your installed plugins, their enabled or disabled status, and their data.

### Added

- 打开「插件市场」时，可以先浏览本机已有的插件信息，Patina 会在后台刷新官方目录。选择「安装」或「更新」后才会下载安装包，确认权限后才会安装。
- 在「插件管理」中可以手动检查更新，也可以点击插件旁的「更多操作」查看详情、打开所在目录或卸载插件。
- 停用插件会保留数据。停用「专注」会暂停当前计时，重新启用「提醒」后会沿用原来的提醒安排。

### Changed

- 「工具」更名为「插件」，打开时直接进入上次使用的插件。若该插件不可用，则打开第一个已启用的插件。启用多个插件后，可在页头的下拉菜单中切换。
- 全新安装 Patina 后，插件列表为空。在「插件」页点击「前往插件市场」，即可按需联网安装已上架的插件。
- 升级 Patina 时，已安装的插件、启用状态和数据都会保留。若使用的是早期未签名的「提醒」或「专注」，请直接从插件市场安装官方签名版，无需先卸载。

### Removed

- 正式版移除了从本地 ZIP 文件安装插件的入口。

## [2.2.1] - 2026-12-16

Release: 应用详情新增每日使用次数和累计时长。在「历史」和「数据」中可用键盘改名或设置分类。「已屏蔽标题」列表打开后即可解除屏蔽。目标目录不可用时，也能关闭定时备份或导出。
App note: 应用详情新增每日使用次数和累计时长。在「历史」和「数据」中可用键盘改名或设置分类。「已屏蔽标题」列表打开后即可解除屏蔽。目标目录不可用时，也能关闭定时备份或导出。
App note en: App details now show how many times you used an app on the selected day and for how long in total. In History and Data, you can use the keyboard to rename items or change categories. You can unblock titles as soon as the list opens. You can also turn off scheduled backups or exports even when the destination folder is unavailable.

### Added

- 在「今天」「历史」或「数据」中双击应用图标，即可查看所选日期的使用次数和累计时长。离开应用后，若切回时的间隔不超过设置中的「活动保持时间」，仍算同一次使用。当天的用时明细不完整时，次数显示为「—」。打开详情时的闪烁也有所减少。
- 在「历史」中选中应用或网站图标，或在「数据 → 详情」中选中对应行，按菜单键或 `Shift+F10` 即可打开菜单，选择「更改名称」或「设置分类」。在「今天」修改应用分类后若保存失败，可以重试或取消。重试时会保留较新的选择。
- 用命令行或 AI 助手批量整理分类时，可在保存前复核方案。将上次预览的原始输出保存为 `shown.json`，用同一方案运行 `patina classify preview --reviewed shown.json --json`。若目标分类已改名，或应用、网站已改归其他分类，复核会失败。这一步不会保存更改。

### Changed

- 打开「已屏蔽标题」后，无需等待历史记录查询完成就能查看列表或解除屏蔽。查到匹配记录后即可清理。

### Fixed

- 开始记录时，Patina 只有在确认「全局标题」已开启后才会记录窗口标题。匿名时段结束时若保存失败，Patina 会按原结束时间自动重试，不补算等待期间的用时。
- 目标目录不可用时也能关闭已保存的定时备份或定时导出，原有计划设置会保留。

### Removed

- 「时间线」、应用详情和网页详情中的记录行不再显示「活动」计数，仍可查看标题数量并展开标题详情。

### Internal

- 开发版改用 `cargo xtask cli` 调用当前工作树中唯一运行的预览及其配套客户端。热更新构建失败时仍可连接上一版，不会转连正式安装版。
- Windows 原生验收继续检查每个测试筛选条件的实际通过数。安装器测试和正式打包共用 NSIS 安装包哈希及编译器版本校验。

## [2.2.0] - 2026-12-14

Release: 现在可以在终端查询使用记录，也可以让 AI 助手按周、月或年回顾用时，整理应用和网站分类。修复了部分系统进程出现在应用分类列表中、切换窗口时鼠标指针旁偶尔闪现蓝圈的问题。
App note: 现在可以在终端查询使用记录，也可以让 AI 助手按周、月或年回顾用时，整理应用和网站分类。修复了部分系统进程出现在应用分类列表中、切换窗口时鼠标指针旁偶尔闪现蓝圈的问题。
App note en: You can now check your activity in the terminal or ask an AI assistant to review your usage by week, month, or year and organize apps and websites into categories. Fixed an issue that listed some system processes as apps on the Classification page. Also fixed a blue circle that could flash next to the pointer when switching windows.

### Added

- 命令行工具随 Windows 版 Patina 一起安装。在「设置 → 服务」中开启「命令行接口」并保存，保持 Patina 在后台运行，即可在新开的终端中查询和导出使用记录、暂停或恢复追踪。
- 在「Agent Skills」一行点击「复制给助手」，把提示词发给支持本机命令和 Agent Skills 的助手，让它安装或更新技能。
- 可以让 AI 助手生成周报、月报和年度回顾，对比不同时期的用时变化。Refs [#77](https://github.com/Ceceliaee/patina/issues/77)
- 让助手整理应用和网站分类时，可以在同一段对话中查看方案、提出修改，确认后由助手批量保存。Refs [#88](https://github.com/Ceceliaee/patina/issues/88#issuecomment-6959559388), [#89](https://github.com/Ceceliaee/patina/pull/89#issuecomment-7211269202)

### Changed

- 在「网页同步使用说明」中点击「打开发布页」，现在可直接下载 [Patina Web Sync 0.2.2](https://github.com/Ceceliaee/patina/releases/tag/web-sync-v0.2.2) 的 Chromium 和 Firefox 扩展包。

### Fixed

- 修复了 `csrss.exe` 等系统进程和 Windows 安装程序（`msiexec.exe`）出现在应用分类列表中的问题。已有的历史记录会保留。
- 修复了切换窗口时，Patina 在后台读取应用名称和图标导致鼠标指针旁短暂出现蓝圈的问题。

## [2.1.6] - 2026-12-13

Release: 修复了切换浏览器后网页计时可能提前结束的问题。Firefox 的新网页记录在导出时不再误标为 Chrome。
App note: 修复了切换浏览器后网页计时可能提前结束的问题。Firefox 的新网页记录在导出时不再误标为 Chrome。
App note en: Fixed issues that could stop page timing too early when switching browsers and label new Firefox page records as Chrome in exports.

### Fixed

- 切换浏览器或浏览器配置后，迟到的停止通知不会再提前结束其他来源的网页计时。使用 Firefox 扩展 0.2.1 且未提供可选技术信息时，刚切回 Firefox 的短暂访问仍可能漏记。保持网页在前台，稍等片刻后可在扩展弹窗中选择「同步当前页」。
- 在匿名统计与普通网页之间切换时，迟到的上报不会再中断当前网页的计时。
- Firefox 未提供可选技术信息时，Patina 会根据前台浏览器识别新记录的浏览器类型，导出时不再误写为 Chrome。已有记录保持原样。

## [2.1.5] - 2026-12-12

Release: Mini 可调整并记住窗口大小和透明度，网页同步新增对 ego lite 的支持。手动检查更新时可先查看更新说明，开启自动更新后切到后台会继续更新。修复了应用名过长导致整批分类修改无法保存、详情页切换日期时闪白的问题。
App note: Mini 可调整并记住窗口大小和透明度，网页同步新增对 ego lite 的支持。手动检查更新时可先查看更新说明，开启自动更新后切到后台会继续更新。修复了应用名过长导致整批分类修改无法保存、详情页切换日期时闪白的问题。
App note en: You can now resize Mini and adjust its transparency. Mini remembers both settings. Web Sync now supports ego lite. Manual update checks show the release notes first. If automatic updates are on, the update continues when Patina moves to the background. Long app names no longer block saving category changes, and switching dates in the details view no longer causes a white flash.

### Added

- 点击 Mini 标题栏图钉左侧的「Mini 外观」按钮，可调整窗口大小（50%–150%）和透明度（0%–60%）。文字和图标随窗口一起缩放。两项设置立即生效并自动保存。Refs [#87](https://github.com/Ceceliaee/patina/issues/87#issuecomment-6795598776)
- 网页同步新增对 ego lite 浏览器的支持。Refs [#93](https://github.com/Ceceliaee/patina/issues/93)

### Changed

- 在「关于」页点击「检查更新」，发现新版本后可先在弹窗里查看更新说明，再决定是否下载或重启安装。开启自动更新后，即使点了「稍后」，Patina 切到后台也会继续更新。
- 「分类」页保存失败时，页头会显示提示，筛选栏和应用列表保持原位。再次点击「保存」即可重新提交当前修改。只有读取数据失败时，页头才会显示「重试」按钮。

### Fixed

- 修复了自动识别的应用名过长导致整批分类修改无法保存的问题。现在可保留完整原名，直接更改分类。
- 修复了在应用和网页详情页切换日期时的闪白问题。数据加载完成后，日期、时间轴和活动记录一起切换。
- 未固定的 Mini 贴边展开后，鼠标朝它移动时会保持展开。移向别处或在窗口外点击时，Mini 会自动收起，无需先将鼠标移入窗口。

## [2.1.4] - 2026-12-09

Release: 「数据」新增时段筛选，「分类」新增五种网页排序方式。已分类网站的浏览用时现在计入网站分类。修复了迷你窗持续记录时指示条不变色的问题。
App note: 「数据」新增时段筛选，「分类」新增五种网页排序方式。已分类网站的浏览用时现在计入网站分类。修复了迷你窗持续记录时指示条不变色的问题。
App note en: You can now filter the Data page by time of day and sort websites five ways on the Classification page. Time spent on a categorized website now counts toward its category. The mini window’s indicator changes color again when sustained tracking is active.

### Added

- 「数据」页可按全天、凌晨、上午、下午或晚上筛选。悬停或用键盘选中时段图标可查看起止时间。总览、详情和标题共用时段筛选，各自保留日期范围。跨时段的活动只计入选中时段内的用时。Refs [#72](https://github.com/Ceceliaee/patina/issues/72)
- 「分类 → 网页」可按显示名称、最近使用、活跃天数、累计用时或网站域名排序。活跃天数按最近 30 天统计，同一网站组的多个子域名在同一天只算一天。应用和网页分别记住上次的排序方式。

### Changed

- 在「今天」「历史」和「数据」中，能匹配到已分类网站的浏览器用时计入网站分类，其余计入浏览器的应用分类。应用排行仍显示浏览器的全部用时。
- 「分类」页选定排序方式后，按钮恢复默认底色。展开菜单可查看当前选项。
- 下载更新时，「关于」页在同一行显示更新状态、下载进度和「检查更新」按钮。进度条上方显示百分比和下载量。
- 更新弹窗支持用滚轮、键盘或右侧滚动条浏览长说明。只有说明文字滚动，标题、版本和底部按钮保持原位。

### Fixed

- 修复迷你窗在持续记录时指示条不变色的问题。使用默认配色时，普通追踪显示绿色，进入持续记录后变为蓝色。

### Internal

- 主程序、插件和远端状态桥接示例使用 `serde_json` 1.0.157，修复旧版依赖涉及的三项安全公告。

## [2.1.3] - 2026-12-07

Release: 活动历史完整保留，测试副本的存储占用减少约 52%，日常切页和查历史的响应速度整体保持原有水平。从托盘打开主窗口时不再闪过空白页面，Windows 触摸屏也可再次滑动列表。
App note: 活动历史完整保留，测试副本的存储占用减少约 52%，日常切页和查历史的响应速度整体保持原有水平。从托盘打开主窗口时不再闪过空白页面，Windows 触摸屏也可再次滑动列表。
App note en: Patina keeps your full activity history. A test profile used about 52% less disk space, with similar response times when switching pages and browsing history. Reopening the main window from the tray no longer flashes a blank page, and you can scroll lists on Windows touchscreens again.

### Changed

- 测试副本完成升级后，数据目录占用减少约 52%。实测日常切页、查询历史和打开标题排行的响应速度整体保持原有水平。每个完整域名只保留最新的有效图标，相同的窗口标题只存一份，每次活动的历史明细都保留。
- 更新后首次启动时，Patina 会自动整理数据库并回收空间，无需手动退出。首次启动可能多等几秒。重新打开数据库并核对历史后，Patina 只删除本次升级生成的快照。整理或校验失败、进程中断时保留快照，用户备份不受影响。
- 侧栏和「分类」页标题现在使用相同的几何图形图标。

### Fixed

- 修复从托盘重新打开主窗口时，七个页面会先闪过空白框架的问题。恢复到「今天」时，专注分布、今日活动和应用排行随窗口一起显示。
- 修复 Windows 触摸屏无法滑动列表的问题。用手指滑动时，会滚动触点所在的列表。Refs [#92](https://github.com/Ceceliaee/patina/issues/92)

## [2.1.2] - 2026-12-05

Release: 解锁或唤醒电脑后，Patina 会恢复计时。导出的应用、网页和匿名用时记录现在可以重新导入。短暂切换窗口后返回同一标题时，可在明细中合并查看用时。此版还新增可选的自动更新，并修复了插件运行库的已知安全问题。
App note: 解锁或唤醒电脑后，Patina 会恢复计时。导出的应用、网页和匿名用时记录现在可以重新导入。短暂切换窗口后返回同一标题时，可在明细中合并查看用时。此版还新增可选的自动更新，并修复了插件运行库的已知安全问题。
App note en: Tracking resumes when you unlock or wake your PC. You can now reimport app, web, and anonymous usage records exported from Patina. If you briefly switch away and return to the same window title, its details show both visits together. This release also adds optional automatic updates and fixes known security issues in the plugin runtime.

### Added

- 在「设置 → 存储」按默认字段导出 CSV 后，可以从同一文件导入应用、网页和匿名用时。重复导入会跳过已有记录，删除导入批次只移除该次新增的记录。
- Patina 每天在后台检查更新。主窗口标题栏会提示新版本，选择「稍后」后仍可从这里继续下载或重启安装。「关于」页的「自动更新」默认关闭。开启后，新版本会在后台下载。主窗口关闭且只剩托盘图标或未激活的迷你窗时，安装版可自动安装更新，重启后恢复原来的显示状态。

### Changed

- 重新导入 Patina 的记录后，再导出为 Markdown、Parquet 或 SQLite 也会保留应用用时。新导出的 CSV 时间精确到毫秒并带有时区。旧文件中的时间如果没有时区，导入时按本机时区读取。
- 「数据 → 标题」中，同一天内短暂切换窗口或标题后，在「活动保持时间」内回到同一程序的同一标题，两次记录会显示为一段，用时只累计该标题实际在前台的时间。展开后，明细加载完成即显示，后续刷新保留阅读位置。
- 「存储」弹窗改用浮动提示显示操作结果。导入预览失败时，提示会说明原因，可以直接重新选择文件。

### Fixed

- 修复电脑解锁、从睡眠中唤醒或前台窗口短暂无法识别后，应用用时可能不再累计的问题。Patina 重新识别到前台窗口后，会从当前活动开始计时。
- 定时导出 SQLite 时，文件校验现在会计入匿名记录，含匿名用时的导出可以正常完成。

### Internal

- 原插件运行库 Wasmtime 49.0.7 涉及 14 项 RustSec 安全公告。插件宿主已切换到修补版 Wasmtime 48.0.11，并固定使用与之兼容的 Extism v1.40.0 源码。

## [2.1.1] - 2026-12-03

Release: 标题排行默认显示今天，可屏蔽单个窗口标题或清理它的历史记录。分类页可按五种方式排列应用。长列表新增可拖动的滚动条，用鼠标滚轮浏览时也更平滑。
App note: 标题排行默认显示今天，可屏蔽单个窗口标题或清理它的历史记录。分类页可按五种方式排列应用。长列表新增可拖动的滚动条，用鼠标滚轮浏览时也更平滑。
App note en: Title rankings now show today by default. You can block individual window titles or clear their history. The Classification page offers five ways to sort apps. Long lists now have draggable scrollbars and scroll more smoothly with the mouse wheel.

### Added

- 「数据 → 标题」支持屏蔽单个窗口标题，应用用时照常累计。在搜索框的「已屏蔽标题」中可解除屏蔽、清理该标题的全部历史，或同时停记该程序的所有标题。单独清理历史会保留屏蔽规则。排行默认显示今天，可切换到累计、昨天、近 7 天、近 30 天，或按日、周、月、年和自选日期查看（Refs [#6](https://github.com/Ceceliaee/patina/issues/6)）。展开标题时才加载每次使用的时段（Refs [#72](https://github.com/Ceceliaee/patina/issues/72)）。
- 「分类 → 应用」可按显示名称、最近使用、活跃天数、累计用时或程序名称排序。排序按钮位于分类筛选右侧，下次打开时保留所选顺序。Refs [#89](https://github.com/Ceceliaee/patina/pull/89)

### Changed

- 「今天」「历史」「数据」「分类」的长列表和「设置」正文支持平滑滚轮、拖动滑块、上下箭头和键盘滚动。滚动浮层时，背后的页面保持原位。滚动条跟随 Windows 的「始终显示滚动条」设置。
- 从托盘重新打开主窗口时，按下「今天」或「历史」即开始加载该页。关闭最后一个窗口会释放闲置的数据库缓存，再次打开用过的插件也更快。查看网页趋势时，只加载所选日期范围内的网站分组图标。

### Fixed

- 修正空闲时多记的匿名应用和网页用时。读取标题记录设置失败时会暂停采集标题，待设置恢复后继续。快速切换历史日期会保留最后的选择，详情显示实际使用的子应用名，同名程序、网站和分类各自保留所设颜色。
- 升级时可找回多层转义的中文分类（Refs [#1](https://github.com/Ceceliaee/patina/issues/1)），也可恢复能唯一匹配的截短分类标识。异常退出后搬迁资料目录时会保留 SQLite 恢复日志。自动导出遇到同名文件时会另存，导出失败会保留原文件。重新导入 Patina CSV 时会保留标题和名称中用于引用公式文本的前导单引号。
- 更新下载时，取得文件大小后才会显示百分比，收起详情后仍可手动下载。删除网站记录后会显示成功提示。历史与数据页的标题详情展开时，箭头指向展开方向。小时活动提示在小窗口中也能完整显示。

### Internal

- 名称和图标探测空闲 3 秒后释放工作进程。Windows 窗口按需分配字形和图标纹理，降低 Mini 和应用列表的专用显存占用。

## [2.1.0] - 2026-12-01

Release: 在「数据 → 标题」可以查看每个窗口标题的累计前台用时和每次使用的时段。此版本还更新了应用、安装程序和托盘图标，并修复了部分进程用时归错类别的问题。
App note: 在「数据 → 标题」可以查看每个窗口标题的累计前台用时和每次使用的时段。此版本还更新了应用、安装程序和托盘图标，并修复了部分进程用时归错类别的问题。
App note en: In Data → Titles, you can see how long each window title was in the foreground and when each visit took place. This release also updates the app, installer, and tray icons and fixes time being counted under the wrong category for some processes.

### Added

- 新增「数据 → 标题」用时排行。同一应用多次显示相同窗口标题时，前台用时按所选日期范围合计。可按标题或应用名搜索，点击用时旁的箭头查看每次使用的时段。Refs [#72](https://github.com/Ceceliaee/patina/issues/72), [#87](https://github.com/Ceceliaee/patina/issues/87#issuecomment-6795529834)
- 在标题排行中，悬停在应用图标上可看到标题记录开关。关闭后，该应用已记录的标题仍可查看。开关状态与分类页同步。

### Changed

- 更新应用、安装程序和系统托盘图标。标题栏、侧栏和关于页共用灰蓝色应用图标。托盘图标随任务栏背景切换配色，记录时指针更醒目，暂停时呈中性灰。
- 应用详情和标题排行会省略窗口标题末尾重复的应用名，保留文件名和工作区名。仅含应用名的标题会隐藏，对应时长仍计入应用用时。

### Fixed

- 修复分类和统计可能给 `.game` 等进程名误加 `.exe`、导致用时归错类别的问题。分类和统计现在优先使用实际记录的完整进程名。

### Internal

- Windows 桌面版使用 Rust 1.100.1 编译。安装包和安装、升级测试统一使用 NSIS 3.13。

## [2.0.3] - 2026-11-30

Release: Patina 默认随 Windows 登录启动，保留用户已保存的选择，并修复部分用户升级后自启开关状态异常和启动项重复的问题。
App note: 「开机自启动」现在默认开启，已关闭的设置会保留。修复了部分用户升级后开关误显示为关闭、启动项重复的问题。
App note en: Patina now starts at Windows sign-in by default. If you turned this off, your choice is preserved. This update fixes a switch that could incorrectly appear off and duplicate startup entries after an upgrade.

### Changed

- 正式版默认开启「开机自启动」。新安装或升级前从未保存过此设置的用户，打开 Patina 后会自动登记启动项。已手动关闭的用户保留原选择。

### Fixed

- 修复部分用户升级后开关显示关闭、点击时提示「无法核对启动项」的问题。
- 手动打开 Patina 时，会合并指向同一安装和同一份资料的重复启动项，并保留 Windows 中的禁用选择。

## [2.0.2] - 2026-11-29

Release: 修复升级后开机自启动可能失效的问题。更新说明现按界面语言显示，点击一次「重启安装」即可安装更新并重新打开 Patina。
App note: 修复升级后开机自启动可能失效的问题。更新说明现按界面语言显示，点击一次「重启安装」即可安装更新并重新打开 Patina。
App note en: Fixes an issue that could stop Patina from starting at sign-in after an upgrade. Release notes now follow your interface language, and a single click on “Restart to install” installs the update and reopens Patina.

### Changed

- 「设置 → 常驻」中的「开机自启动」只显示一个开关。Windows 已禁用 Patina 时，开关显示关闭，点击开启才会打开 Windows 启动设置。

### Fixed

- 已开启开机自启时，手动打开 Patina 会自动补回缺失的启动项，或修正属于当前 Patina 的旧启动命令。
- 从 Tauri v1.10.0 升级时，应用内更新和手动安装都会沿用原来的自启设置。旧版从未保存过这项设置时，会沿用当时的默认值「开」。
- 从旧版 Patina 发起应用内更新时，新安装包会自动安装到原目录，并用原来的资料重新打开 Patina，省去选择目录和点击「安装」的步骤。
- 升级后，更新弹窗在简体中文界面显示中文说明，在英语、俄语和西班牙语界面显示英文说明。无语言标签的旧说明原样显示，没有说明时隐藏说明区。
- 升级后，在下载详情中点一次「重启安装」即可开始安装。点「稍后」或按 Esc 会保留已下载的包，之后可从「关于」页确认安装。

### Internal

- 开发版使用蓝色图标，本地修复版使用红色图标。本地修复版把测试资料保存在专用目录，并阻止从该版本安装正式更新。

## [2.0.1] - 2026-11-27

Release: 修复 Windows 登录时 Patina 可能未启动或提前退出导致活动漏记的问题，并修复分类页无法保存部分辅助进程关联的问题。
App note: 修复 Windows 登录时 Patina 可能未启动或提前退出导致活动漏记的问题，并修复分类页无法保存部分辅助进程关联的问题。
App note en: Fixes gaps in activity history when Patina failed to start or quit early at Windows sign-in, and fixes an issue that prevented some helper processes from being linked to their main app on the Classification page.

### Changed

- 在「设置」中，启动项缺失时可点击「开机自启动」旁的「修复启动项」恢复。如果已被 Windows 禁用，同一位置会显示「打开 Windows 启动设置」。

### Fixed

- 修复开发版与正式版共存时，Windows 登录可能跳过 Patina 和排在其后的启动项的问题。更新后首次手动打开 Patina 会迁移原有启动项，并保留 Windows 中的禁用状态。
- 修复从 v1.10.0 升级时可能丢失已开启的自启动项的问题。
- Windows 登录时任务栏尚未就绪，或运行中任务栏重新加载时，Patina 会继续按原设置记录活动，并重试显示托盘图标。
- 修复在分类页将部分辅助进程关联到主程序时无法保存的问题。

## [2.0.0] - 2026-11-25

Release: Patina 2.0 用 Rust 和 GPUI 重写了原先基于 Tauri 和 React 的桌面界面，延续 Quiet Pro 风格，统一了各页的排版与控件，并新增主窗口整体缩放和插件市场。
App note: Patina 2.0 用 Rust 和 GPUI 重写了原先基于 Tauri 和 React 的桌面界面，延续 Quiet Pro 风格，统一了各页的排版与控件，并新增主窗口整体缩放和插件市场。
App note en: Patina 2.0 replaces its Tauri and React interface with a native desktop UI built in Rust with GPUI, brings more consistent Quiet Pro typography and controls to every page, and adds main window scaling and a plugin store.

### Added

- 新增「工具 → 插件市场」，预装「提醒」和「专注」两款免费插件，沿用已有任务和记录。可从本地 ZIP 安装插件，安装前可查看插件请求的权限。
- 新增主窗口缩放设置。在「设置 → 外观 → 界面」调整比例，或拖动非最大化窗口的边缘，文字、图表和控件会一起缩放。

### Changed

- 主窗口、迷你窗和提醒通知均改用 GPUI 原生绘制，桌面端不再依赖 WebView2。
- 各页的标题、正文和按钮采用统一的字号和间距。小时活动图和趋势图的悬停提示统一显示名称和时长。打开弹窗后，悬停提示只响应当前弹窗内的控件。
- 从 v1.10.0 的「关于 → 检查更新」可原地升级到新版。升级后继续使用原来的数据库和备份目录，支持含空格的自定义路径。
- 升级前可在 v1.10.0 的「设置 → 存储 → 备份」创建本地备份。如需回退，先退出新版，将新版数据目录（包括自定义位置的数据库）移到别处保留。装回 v1.10.0 并从空数据目录启动后，在「恢复」中选择升级前的备份和「覆盖」。

### Internal

- 内置 SQLite 从 3.46.0 升级至 3.54.1，包含 WAL 模式下的页缓存修复。

## [1.10.0] - 2026-11-07

Release: 新增独立迷你窗、循环提醒和自由专注，统一活动图表的主题配色，并改进后台运行和备份恢复。
App note: 新增独立迷你窗、循环提醒和自由专注，统一活动图表的主题配色，并改进后台运行和备份恢复。
App note en: Patina adds a standalone mini window, recurring reminders, and free focus sessions, unifies theme-aware colors across activity charts, and improves background operation and backup recovery.

### Added

- 从主窗口标题栏打开独立迷你窗，可浮动、贴边或保持展开。贴边时悬停展开，同屏应用全屏时自动隐藏。主窗口在后台释放后仍可通过迷你窗查看活动或回到主窗口。Refs [#48](https://github.com/Ceceliaee/patina/issues/48)
- 迷你窗显示今日累计时长，以及最近一小时的活动时间线和使用排行前三项。点击当前计时或未来 24 小时内最早的提醒，可打开主窗口对应的专注或提醒页。Refs [#30](https://github.com/Ceceliaee/patina/issues/30), [#69](https://github.com/Ceceliaee/patina/issues/69)
- 定时提醒可设为每天、每周、每月或每年重复，支持暂停、恢复、确认完成或稍后提醒。错过多个周期只提示一次。
- 番茄计时按任务保存进度。新增自由专注，可自行结束计时，按固定时长或专注时长的比例休息。升级后首次开始或继续计时即开始记录历史，点击任务状态可回看每段专注和休息的起止时间。Refs [#14](https://github.com/Ceceliaee/patina/issues/14)
- 提醒和专注默认使用独立通知窗，送达时保留当前应用焦点。工具设置中可切换为主窗口弹窗，并可试听、更换或关闭提示音。Refs [#67](https://github.com/Ceceliaee/patina/issues/67)

### Changed

- 使用限制支持编辑、停用和延时，每个目标保留一条规则。达到限制后可返回桌面，再次进入超限的应用或网页时会重新提醒。
- 设置页简化分组和嵌套卡片。备份、恢复与导出弹窗精简说明，导出字段列表可独立滚动，底部操作按钮保持可见。Refs [#83](https://github.com/Ceceliaee/patina/issues/83)
- 在概览、数据页和历史页之间切换时，同一应用或网站沿用同一配色。图表优先采用自定义色，其次使用图标代表色或分类色，并根据明暗主题调整对比度。主窗口和迷你窗也使用一致的分类配色。
- 在分类页删除应用或网站前，可预览受影响的对象、关联规则和提醒。确认后相关视图同步刷新。
- 备份与恢复包含循环提醒、使用限制延时、独立专注任务及任务历史。恢复时运行中的专注任务载入为暂停状态，合并时保留到备份时刻的进度。

### Fixed

- 修复主窗口关闭到后台后资源未按时释放、恢复时重复创建窗口，以及选择“关闭即退出”后窗口仍被重新打开的问题。后台回收固定启用，活动记录继续运行。Refs [#82](https://github.com/Ceceliaee/patina/issues/82)
- 修复覆盖恢复中断可能阻止下次启动、合并时重复导入已推进提醒的问题。备份校验会拒绝文件头名称不一致的归档，WebDAV 下载定时备份时也会核对归档摘要。
- 修复数据页加载时的布局跳动、启用减少动态效果时页面和菜单短暂不可见，以及分类名称输入框在中文输入法选词时丢失草稿的问题。

### Removed

- 旧挂件由独立迷你窗取代，主窗口最小化到任务栏。秒表和倒计时工具已移除。升级或恢复旧备份时会清理这两种工具的计时与分段记录，以及旧挂件偏好。提醒、番茄任务和活动记录会保留。

### Internal

- 后台追踪按需唤醒空闲工作线程，迷你窗减少空闲读取，数据页按需读取网页活动。
- 工具通知窗使用独立权限。新增迷你窗和通知窗的权限隔离、备份恢复与原生窗口交互验证，并升级 ZIP、Arrow 等依赖。

## [1.9.11] - 2026-10-24

Release: 改善运行稳定性与窗口恢复，修复跟踪、WebDAV 和目录迁移问题；备份恢复仅支持 SQLite 快照。
App note: 改善运行稳定性与窗口恢复，修复跟踪、WebDAV 和目录迁移问题；备份恢复仅支持 SQLite 快照。
App note en: Improve stability and window recovery; fix tracking, WebDAV and data migration; restore SQLite snapshots only.

### Added

- 主界面和悬浮窗增加故障恢复：界面进程异常退出或持续无响应时尝试重建窗口，保持原先的显示或隐藏状态；短时间内连续失败后停止自动重试，并提示重启 Patina。

### Changed

- 限制数据页与历史页未完成的读取请求及缓存数据量，分类页合并连续刷新，避免快速切页和反复刷新时堆积查询；减少趋势计算的重复处理，并补齐订阅失败和页面卸载时的监听器清理。

### Fixed

- 修复暂停、恢复和设置变化期间，迟到的读取结果覆盖新跟踪状态的问题，使主界面和悬浮窗保持一致；跟踪快照读取失败时保留最后有效值。健康状态读取持续无响应时不再一直显示正常，系统时间回拨后恢复健康时间戳更新，避免旧时间段影响新的停顿判断。
- 改善 Windows 应用与媒体信息读取异常时的恢复，避免名称查询阻塞记录。修复进程或窗口标识复用、应用更新及系统时间回拨后误用旧名称、图标或进程信息的问题，减少反复查询媒体和音频信息带来的资源增长。Refs [#84](https://github.com/Ceceliaee/patina/issues/84)
- 修复 WebDAV 保存中断或与删除、读取交错时配置和密码不一致的问题，保存和测试连接时保留密码首尾空格。旧配置首次保存时转换为新的凭据引用；覆盖恢复备份或合并得到新配置后须重新配置密码，合并保留的已有配对不受影响。降级到不支持新凭据引用的旧版本也需重新配置密码。
- 修复应用异常退出后迁移数据目录时遗漏 SQLite 回滚日志的问题，确保迁移副本能够撤销尚未提交的写入。

### Removed

- 结束旧结构化备份的兼容窗口，恢复仅接受 SQLite 数据快照，并移除设置页“恢复”旁的兼容提示问号。已有文件和 WebDAV 未支持格式的索引记录保留；旧备份可通过 [v1.9.10 隔离转换步骤](https://github.com/Ceceliaee/patina/blob/v1.9.11/docs/versioning-and-release-policy.md#71-旧备份读取器的丢弃窗口) 迁移。

### Internal

- 将前端剩余的数据库读取迁至 Rust，统一连接池管理并移除通用 SQL 通道，通过限定命令收紧主界面与悬浮窗的数据库和凭据访问边界。历史会话与标题在同一读取事务中取得，统计与历史摘要统一消费活动聚合结果。
- 将 Windows 前台窗口、名称、图标、媒体和音频探测隔离到可终止的独立进程，超时或异常时停止并回收。补充原生进程、数据库锁冲突、窗口故障恢复、资源循环和全源码覆盖率验证，隔离桌面测试的开机启动项；运行诊断区分采样与提交进度，并限制输出容量和日志轮转。
- 更新 Node 至 24.22.1、pnpm 至 12.15.0、Tauri CLI 至 2.12.4、Vite 至 8.2.4、Tokio 至 1.53.3，将开发依赖 Zod 更新至 4.6.7 以修复安全公告，并更新相关 JavaScript、归档与 TLS 依赖及 CI Actions；更新器按现有签名 NSIS 安装包路径收窄依赖。

## [1.9.10] - 2026-10-11

Release: 网页按主域名自动分组，提升分类页性能，改善关联操作与匿名活动展示，并修复应用详情及存储位置配置问题。
App note: 网页按主域名自动分组，提升分类页性能，改善关联操作与匿名活动展示，并修复应用详情及存储位置配置问题。
App note en: Group sites by domain; faster classification; improved linking and anonymous visuals; app detail and storage fixes.

### Changed

- 网页默认按主域名自动分组，新访问的同站子域名自动加入，图标采用组内保留历史累计使用时长最多的有效成员图标；成员可独立显示，并通过“合并到…”恢复分组。组级标题、匿名开关及删除仅作用于当前成员，删除前确认有记录的成员范围。升级时取消旧手动关联及旧组专属设置，新组继承累计使用时长最长域名的分类，已有新版组设置优先保留；保留可恢复配置副本、原始历史和各域名自身设置。
- 匿名应用与网页统一采用灰蓝色雾状图标和紧凑、居中对齐的 ANON 摩斯码名称，覆盖排行、分布、趋势、时间线列表及缩放分轨；分类模式保留普通名称和色点。匿名项不再通过双击或 Enter 打开详情，数据页仍可选择匿名活动查看趋势。
- 淡化页面标题图标的边框与底色，精简设置页字段装饰，并调整主题选择弹窗中卡片、滚动条与外框的间距。
- 提升分类页在大量应用下的响应速度，减少打开页面、搜索、关联及保存后的卡顿。关联或解除关联时保持卡片位置与滚动位置，避免卡片换列和弹层意外关闭；已合并卡片暂时变灰且不可操作，关闭弹层后整理列表并保留浏览参照。

### Fixed

- 修复更改缓存与数据目录后重启可能回到默认位置的问题。存储位置配置改为保存在当前用户的 Windows 注册表中，升级时自动转存旧配置，数据库本身不搬动。配置损坏或自定义目录不可用时会明确报错；请先恢复目录访问，若定位配置丢失，保全原数据库后通过备份恢复或联系维护者核查。Refs [#81](https://github.com/Ceceliaee/patina/issues/81)
- 修复重启后已关联应用仍分开显示、旧关联状态覆盖新设置，以及主项误用子项图标的问题；详情记录显示实际子项名称，并优先使用自定义名称。
- 修复详情列表滚动到底后移动鼠标时内容回移、末项显示不全的问题，以及时间线标题详情弹层滚动条贴近外框的问题。

### Internal

- 更新 source-map-js 与 brace-expansion 间接依赖的安全补丁。
- 为悬浮窗冷创建与复用的原生回归测试补充窗口可见性日志，便于定位偶发超时。

## [1.9.9] - 2026-09-27

Release: 支持匿名活动统计，统一界面排版，并修复数据页日期切换和累计统计问题。
App note: 支持匿名统计，界面更统一，日期切换更稳定，累计活跃天数与峰值日更准确。
App note en: Adds anonymous statistics and unified typography; fixes date switching and all-time active-day and peak-day metrics.

### Changed

- 应用与网页的单项排除改为匿名统计，统一显示匿名时长；恢复追踪后保留匿名记录并重新显示既有历史。存在匿名网页规则且当前网页身份未知时，不保存浏览器标题，活动时间照常统计。
- 统一各页面的字号、字重和统计信息排版，精简设置分组、弹窗说明及关于页装饰，改善紧凑窗口下的阅读体验。
- 导出日期选择支持按日历周期和自定义区间前后切换，保留所选范围，并简化导入、备份与恢复入口。

### Fixed

- 修复数据页“累计”范围下的活跃天数和峰值日统计错误：应用、分类和网页均按每日活动计算，趋势曲线和月均时长继续按月展示。
- 修复数据页切换趋势与热力图时间范围时的闪烁和多余滚动空白，加载期间保留与当前图表匹配的日期和统计信息。

### Removed

- 移除快捷重命名弹窗中的“恢复默认名称”操作。

### Internal

- 优化计时策略缓存与应用目录分页读取，合并重复的导出和计时逻辑，并加强匿名记录的隐私、备份恢复及统计回归验证。

## [1.9.8] - 2026-09-17

Release: 修复已删除网页卡片重新出现的问题，并改善删除后的刷新、提示与键盘操作。
App note: 已删除的普通网页卡片不再因残留设置重新出现，删除后的刷新与键盘操作更可靠。
App note en: Fix deleted website cards reappearing and improve refresh and keyboard navigation after deletion.

### Fixed

- 修复已删除历史的普通网页卡片因残留设置在刷新、重启或升级后重新出现的问题；保留排除和关联管理，再次访问后正常记录新活动。
- 修复网页关联主项没有历史时，删除操作可能误指向成员的问题，确保仅删除指定完整域名的历史。
- 改善网页删除后的反馈：刷新失败可重试，成功提示正确描述历史清理，卡片消失后恢复键盘焦点。

## [1.9.7] - 2026-09-17

Release: 新增应用与网页关联、托盘图标开关和 WebDAV 上传确认，改善图标更新、数据读取与恢复可靠性。
App note: 支持关联应用与网页、隐藏托盘图标，远程备份上传前可确认文件名，并修复图标、时间轴及数据读取问题。
App note en: Link apps and websites, hide the tray icon, confirm backup names, and get fixes for icons, timelines, and data loading.

### Added

- 分类页支持手动关联应用与网页，统一使用主项的名称、图标、分类和颜色展示统计；原始记录保留，解除后恢复独立展示，标题记录、排除与删除仍作用于原程序或域名。
- 设置中新增“显示托盘图标”开关。隐藏图标后仍可继续后台记录，并通过再次启动 Patina 打开主窗口。Refs [#78](https://github.com/Ceceliaee/patina/issues/78)

### Changed

- 手动上传 WebDAV 备份前可确认目标目录、修改文件名或取消；缺失的备份目录会按需创建，同名文件不会被覆盖。
- 网页分类采用与应用分类一致的紧凑布局和图标操作，保留颜色编辑、标题记录、排除及删除控制。

### Fixed

- 修复应用展示中的陈旧图标和错误图例：图标缓存满 30 天后在新会话中后台核验，等待或失败时保留旧图；历史时间轴按分类显示时使用分类名称与颜色。
- 修复数据读取和恢复失败后的状态不一致：今天、历史和数据页面保留可信内容并支持重试，旧请求不再覆盖新结果，备份恢复、工具操作及计划任务保留已成功保存的状态。
- 更新 Rustls 至 0.23.45，修复 TLS 握手加密层级校验漏洞 RUSTSEC-2026-0285。

### Removed

### Internal

- 将包管理器从 npm 迁移至 pnpm，构建与发布流程统一使用固定版本的 Node.js 和 pnpm。Refs [#56](https://github.com/Ceceliaee/patina/issues/56)
- 加强发布验证、真实桌面恢复测试及长期数据量下的资源预算检查。

## [1.9.6] - 2026-09-10

Release: 新增俄语、西班牙语与 Windows ARM64 支持，重整分类页，并提升主题、安全性和长期运行稳定性。
App note: 新增俄语、西班牙语和 Windows ARM64，分类与主题体验更完善，并修复缓存、图标及依赖安全问题。
App note en: Adds Russian, Spanish, and Windows ARM64 support, with improved classification, themes, security, and stability.

### Added

- 新增俄语 Русский 和西班牙语 Español，覆盖桌面界面、托盘、提醒和语言相关导出。Refs [#61](https://github.com/Ceceliaee/patina/issues/61), [#76](https://github.com/Ceceliaee/patina/issues/76)
- 新增 Windows ARM64 原生安装包及对应自动更新，保留 x64 发行支持。ARM64 通过构建与自动化验证，尚未经实体 ARM 设备人工测试。Refs [#74](https://github.com/Ceceliaee/patina/issues/74)
- 分类页搜索框新增分类快捷入口，可与应用／网页模式、分类状态和文字搜索组合使用，并采用更简短的搜索提示。

### Changed

- 分类页应用管理改为紧凑行，按窗口及缩放后的可用空间自动排列一至三列；颜色、标题记录、排除与恢复、删除改用图标入口，保留精确颜色编辑、恢复默认和键盘操作。
- 校正各配色主题的基础颜色与背景层级，保留原有控件对比度、主按钮白字、侧栏悬停反馈和轻淡的统计进度条底色；主窗口与挂件使用同一套颜色派生。

### Fixed

- 升级 Tauri，修复本地来源识别漏洞；更新 Parquet 导出依赖以移除存在安全告警的 Thrift，并更新受影响的随机数及事件通知依赖。
- 分类页现在正确遵循全局标题记录设置，并在保存或删除应用记录失败时保留可见提示和重试入口，同时防止重复提交删除。

### Removed

### Internal

- 依赖审计纳入 RustSec `unsound` 警告及已知的 GitHub 独有漏洞检查；glib 的精确例外持续校验 Windows x64、ARM64 依赖树不可达。
- 收紧长期运行资源生命周期，释放被逐出的历史快照元数据和 Windows 单色图标掩码位图，并隔离缓存清空或新快照写入后的旧请求结果。
- 新增 Windows 进程树资源采样工具，用于检查内存、句柄和线程的长期变化。

## [1.9.5] - 2026-09-04

Release: 修复应用与网页计时及详情统计，支持记录UWP应用，并改善短活动查看与快捷分类。
App note: 应用与网页计时更准确，详情统计更一致，支持UWP应用记录及查看不足一分钟的活动。
App note en: Improves app and website timing, detail totals, UWP app tracking, and viewing activities shorter than a minute.

### Added

### Changed

- 时间线与详情的最短时长筛选范围由1～10分钟扩展为0～10分钟；设为0可查看全部有效记录，两处分别保存选择。

### Fixed

- 修复暂停、锁屏、休眠恢复及采样失败后可能多记应用或网页时长的问题；网页记录随有效浏览器会话结束，备份恢复也保留原有计时边界。
- 修复网页总览与详情因重叠记录重复累计、将短暂空档计入时长而出现的差异；相同日期与范围内，未筛选详情与总览使用一致的有效时长。
- 修复短活动在时间线合并及时间轴分轨统计中遗漏的问题；保留现有分组与每分钟主要对象的概括，穿插活动仍计入各自时长，详情缩放时空档不计时。
- 修复应用快捷操作在活动记录的进程名大小写与已保存规则键不一致时，重命名会清除分类、修改分类又会恢复旧名称的问题；应用名称与分类现在会相互保留，保存成功后也不再误报“分类规则已更新”。
- 修复下拉菜单刷新选项时键盘高亮被重置的问题，使用方向键选择时保持当前高亮。
- 修复UWP应用（如 Microsoft Store、计算器）由 Windows 系统窗口宿主承载时无法记录的问题；现在会以真实应用身份保存活动，并显示对应的本地化名称和图标。Refs [#75](https://github.com/Ceceliaee/patina/issues/75)

### Removed

### Internal

## [1.9.4] - 2026-08-13

Release: 新增分类与网页累计提醒、常驻挂件状态和侧栏文字模式，统一滚动区域与语言选择，并修复挂件左侧布局。
App note: 新增分类和网页累计提醒、常驻挂件状态与侧栏文字模式，并优化滚动区域、语言选择及挂件布局。
App note en: Adds category and website reminders, persistent widget status, labeled navigation, and refined scrolling.

### Added

- 桌面挂件新增可持久化的常驻展开状态：展开栏始终保留当前应用与分钟级追踪时长，并可同时显示 Timer 与 Pomodoro 两个秒级工具状态；真正全屏时会在同一显示器自动隐藏并在退出后恢复。Refs [#48](https://github.com/Ceceliaee/patina/issues/48), [#69](https://github.com/Ceceliaee/patina/issues/69)
- Tools 提醒器新增按应用分类和网页域名设置每日累计提醒；分类只统计桌面应用记录，网页只统计本地 Web Sync 已记录片段，并保留既有应用提醒规则。Refs [#14](https://github.com/Ceceliaee/patina/issues/14)
- 主侧栏和 Tools 内导航新增图标与文字显示切换，并会记住最近选择；工具状态与更新提示移至标题栏，侧栏底部只保留显示模式入口。Refs [#70](https://github.com/Ceceliaee/patina/issues/70)

### Changed

- 设置页语言选择改为可扩展的下拉列表，继续支持即时预览、取消恢复、保存和重载，并以每种语言的原生名称展示选项。
- 统一 Dashboard 卡片间距和 Quiet Pro 滚动区域：滚动条只在内容溢出时出现并提供上下滚动入口，无溢出时归还占用空间；今天页应用排行在滚动时仍保留卡片与滚动条之间的内容间距。

### Fixed

- 修复挂件吸附到屏幕左侧后展开内容偏心的问题；左右两侧在无工具、一个工具和两个工具时现在使用镜像等价的布局。Refs [#71](https://github.com/Ceceliaee/patina/issues/71)

### Removed

### Internal

- 前端按语言拆分并按需加载本地化资源，默认启动不再随内置语言数量线性装入全部语言内容。
- 开发启动入口默认使用独立的应用身份和数据目录，并在 debug 构建误用正式身份时拒绝打开持久化目录，避免开发迁移影响已安装版本。

## [1.9.3] - 2026-08-10

Release: 新增定时备份、定时导出与分类趋势，统一界面语言和系统托盘体验，并提升挂件可靠性、存储迁移及 WebDAV 安全性。
App note: 新增定时备份、定时导出与分类趋势，并提升语言切换、挂件可靠性、存储迁移和 WebDAV 安全性。
App note en: Adds scheduled backups, exports, and category trends, with more reliable widgets and safer storage and WebDAV.

### Added

- 设置页新增本地与 WebDAV 定时备份，以及定时数据导出；两者可按每日或每周执行并保存到指定目录，文件名会区分手动与定时任务，自动备份只轮换同一目标的定时文件。Refs [#40](https://github.com/Ceceliaee/patina/issues/40), [#46](https://github.com/Ceceliaee/patina/issues/46)
- Data 新增分类趋势模式和“总计”范围，可按分类查看时长、趋势和热力图，也可查看所选应用、分类或网页的完整记录范围。Refs [#6](https://github.com/Ceceliaee/patina/issues/6)
- History 和 Data 的网页图标新增快捷菜单，可直接调整网站名称，以及设置、更改或清除分类。Refs [#6](https://github.com/Ceceliaee/patina/issues/6)

### Changed

- 页面、系统托盘、原生提醒和 Markdown 导出现在统一使用应用内所选语言；切换语言后，日期、数字和延迟加载页面不再混用系统语言或旧语言缓存。Refs [#61](https://github.com/Ceceliaee/patina/issues/61)
- 系统托盘图标会根据 Windows 任务栏明暗和当前追踪中或已暂停状态自动切换，在应用主题与系统主题不一致时仍保持清晰。Refs [#63](https://github.com/Ceceliaee/patina/issues/63)
- 存储迁移会更严格地处理路径别名、写入探测和失败清理，避免迁移失败后留下不完整状态（Refs [#20](https://github.com/Ceceliaee/patina/issues/20)）。WebDAV 远程地址现在要求使用 HTTPS，仅字面回环地址允许 HTTP，避免远程凭据通过明文连接传输。

### Fixed

- 修复挂件在多显示器或混合缩放下吸附到错误边缘或恢复到错误位置的问题（Refs [#55](https://github.com/Ceceliaee/patina/issues/55), [#64](https://github.com/Ceceliaee/patina/issues/64)）。同时修复放大应用图标显示模糊，以及 Data 热力图读取失败后持续加载或被误认为没有活动的问题。

### Removed

### Internal

- 建立前端与 Rust 共用的本地化契约、语言注册表和翻译校验工具，并新增硬编码文案门禁。
- 收紧存储迁移路径判定、WebDAV 凭据与传输边界，并补齐定时任务和文件名冲突的真实运行时验证。Refs [#20](https://github.com/Ceceliaee/patina/issues/20), [#40](https://github.com/Ceceliaee/patina/issues/40), [#46](https://github.com/Ceceliaee/patina/issues/46)
- 新增关键 mutation、质量热点、测试套件治理和未使用导出检查，减少脆弱源码字符串测试、死代码与重复实现回归。
- 发布流程新增最终安装包 SHA-256 回读校验和 GitHub Artifact Attestation，验证失败时会阻断 Release。

## [1.9.2] - 2026-08-05

Release: 新增跨页面应用快捷分类与改名，并提升页面切换、时间线一致性和窗口恢复稳定性。
App note: 新增应用快捷分类与改名，页面切换、时间线和窗口恢复更稳定。
App note en: Adds quick app classification and renaming, with more reliable navigation, timelines, and window recovery.

### Added

- Dashboard、History 和 Data 现在可以从应用图标的右键菜单直接更改应用名称，以及设置、更改或清除分类；未分类应用会显示统一 Badge，同时保留原有双击详情行为。Refs [#6](https://github.com/Ceceliaee/patina/issues/6)

### Changed

- Classification、Settings、Tools 和 About 的页面切换现在会等待可信内容准备完成，并在刷新期间保留已经呈现的页面或快照；快速切换不再提前高亮目标页，也不会短暂显示空白页、默认值或整页 loading。
- History 与应用详情现在使用一致的活动合并、实时会话截断、时长、活动数和标题统计语义；详情卡片与图形时间线来自同一结果，关闭标题记录也不会隐藏已经保存的历史标题。

### Fixed

- 修复 Classification 可能先显示不完整候选目录、刷新后重排，以及保存映射时名称、图标或分类颜色短暂回退的问题；页面现在只呈现完整目录，并在保存后稳定同步相关视图。
- 修复 Settings 首次读取失败后可能持续 loading、旧请求覆盖较新设置，以及 Tools 显示默认运行状态或被过期刷新覆盖的问题；失败现在提供明确重试，未保存草稿和最新工具状态会被保留。
- 修复 Data 趋势页在不同窗口宽度下图表、筛选器和应用列表可能挤压或错位，以及 History、详情记录和锚定弹层在刷新、滚动或窄窗口下可能闪动、溢出或定位不稳的问题。
- 修复主窗口被销毁后再次启动 Patina 可能无法恢复可见窗口的问题；运行中的应用现在会重新创建并显示主窗口。

### Removed

### Internal

- 收敛页面交接与 feature-owned 快照边界，统一 History 和详情的活动编译策略，并将跨页面应用快捷操作集中到 Classification 共享能力。
- 补充页面切换、设置与工具竞态、Classification 完整目录、详情时间线、窗口恢复、响应式布局和跨页面快捷操作的真实浏览器及运行时回归验证。

## [1.9.1] - 2026-08-01

Release: 修复从旧版本升级到 v1.9.0 后，旧 Data 快照可能导致主界面白屏的问题。
App note: 修复升级到 v1.9.0 后偶发的主界面白屏，并重建无效的 Data 快照缓存。
App note en: Fixes a white screen after upgrading to v1.9.0 by rebuilding invalid Data snapshot caches.

### Added

### Changed

### Fixed

- 修复从旧版本升级到 v1.9.0 后，v1.9.0 读取缺少当前必需字段的 Data 首屏快照时触发前端异常并清空界面的问题；应用现在会在快照进入页面前严格校验其结构，并删除、重建无效缓存。

### Removed

### Internal

- 新增旧 Data 首屏快照被拒绝和清理的回归覆盖，保护安装版升级路径。

## [1.9.0] - 2026-08-01

Release: 新增应用与网站详情、网页趋势和网页时间轴，并提升长历史读取、窗口首帧与挂件多屏体验。
App note: 新增应用与网站详情、网页趋势和网页时间轴，窗口与挂件恢复更稳定。
App note en: Adds app and website details, web trends, and web timelines, with more reliable window and widget recovery.

### Added

- Dashboard、History 和 Data 现在可以双击应用或网站图标打开统一详情，查看分日统计、活动记录与可缩放平移的时间线；详情会记住最近使用的视图和时间窗口。
- Data 新增网页活动趋势分析，可在应用与网页之间切换，支持快捷周期、月份与自定义日期导航，搜索或组合选择多个目标，并查看对应的趋势、汇总指标和紧凑热力图。
- History 时间轴新增网页模式，可在应用、分类和网页活动之间切换，并与现有缩放、拖动和分轨列表保持一致。

### Changed

- Classification、Dashboard、History 汇总区和 Data 改用可重建的 SQLite 应用目录与活动汇总读模型，降低长历史在 WebView 中的读取与聚合开销；主导航会先响应点击再挂载目标页面，暖切换保持已有页面结构。
- 网页同步使用说明新增 Chrome Web Store、Firefox Add-ons 和 Microsoft Edge Add-ons 官方安装入口，并新增识别 360 安全浏览器、夸克浏览器和 Tabbit Browser。Refs [#29](https://github.com/Ceceliaee/patina/issues/29)

### Fixed

- 修复 Windows 桌面外壳中的多项显示与恢复问题：主窗口会在主题和应用框架首帧就绪后显示，托盘菜单保持已保存语言，挂件在高 DPI、跨显示器拖动和首次最小化失败恢复时保持正确位置与可见状态。Refs [#26](https://github.com/Ceceliaee/patina/issues/26), [#54](https://github.com/Ceceliaee/patina/issues/54), [#55](https://github.com/Ceceliaee/patina/issues/55), [#61](https://github.com/Ceceliaee/patina/issues/61)
- 修复网页同步本地桥接在端口暂时占用或监听失败后无法自行恢复的问题；桥接现在会按受控节奏重试，并在设置变化或关闭时停止过期重试。

### Removed

### Internal

- 新增 Migration 8、事实表事务内 revision/dirty 触发器、Rust 后台分批回填、活动会话覆盖、数据库恢复失效、新 IPC/gateway，以及迁移、优先级、generation、浏览器导航和真实 Tauri 运行时验证。
- 对抗式验证补齐混合生命周期事实、损坏目录投影、epoch 前时间、Migration 8 草稿触发器重装，以及半小时时区内部日界线的正确性回归覆盖。

## [1.8.5] - 2026-07-20

Release: 新增活动记录导入和连续时间线，升级 SQLite 快照备份、Classification 管理与追踪控制。
App note: 新增活动导入和连续时间线，升级备份恢复、应用管理与排除统计。
App note en: Adds activity import and continuous timelines, with safer backups, app management, and exclusion controls.

### Added

- 设置页新增通用活动记录导入：可预览并导入规范 CSV，也可将 Tai / Taix 数据库安全拆解为规范 CSV；支持精确会话与小时汇总两种粒度、重复检测、导入批次管理和按批次删除，导入结果会进入对应的 Dashboard、History、Data 与 Classification 视图。Refs [#49](https://github.com/Ceceliaee/patina/issues/49)
- History 时间轴新增连续缩放与平移：可通过 1～24 小时滑杆、滚轮和拖动调整时间窗口，并可打开分轨列表查看同一窗口内的应用或分类活动。Refs [#6](https://github.com/Ceceliaee/patina/issues/6)

### Changed

- Classification 现在会自动加载全部仍有实际记录的应用，不再受 30 天范围或旧的可见数量上限约束；普通应用不再使用内置静态名称与分类映射，已有用户设置保持不变。Refs [#51](https://github.com/Ceceliaee/patina/issues/51)
- 系统性优化 Quiet Pro 界面组件与交互：统一按钮、搜索、日历、选择器、对话框、Tooltip 和 Toast，并在 Settings、History、Data 与 Tools 等页面补齐悬浮、聚焦、禁用、加载和错误反馈状态。
- 本地与 WebDAV 备份改用 SQLite 一致快照；覆盖恢复可在失败时回滚，合并恢复会保留当前数据并导入非重复数据。旧结构化备份兼容恢复至 2026 年 10 月 18 日，恢复后请立即创建当前格式的新备份。Refs [#38](https://github.com/Ceceliaee/patina/issues/38)
- 网页同步新增 QQ 浏览器识别，并统一应用与网页域名的“排除统计”语义：排除后停止追踪并隐藏已有历史，恢复后重新显示历史；排除期间不补记，底层数据不会删除。Refs [#48](https://github.com/Ceceliaee/patina/issues/48)

### Fixed

- 修复“静默启动”依赖“开机自启动”的问题；两项设置现在可以独立启用，手动启动与开机启动都会遵守静默启动偏好，隐藏启动固定进入托盘并保留安全恢复入口。Refs [#54](https://github.com/Ceceliaee/patina/issues/54)

### Removed

### Internal

- 重整前后端数据访问、读模型与运行时边界，并为备份恢复、活动导入、History 快照、Classification 完整目录和排除统计补充发布级回归验证。

## [1.8.4] - 2026-07-13

Release: 修复 v1.8.3 引入的存储操作重启卡住、窗口恢复异常及缓存目录切换后页面状态丢失。
App note: 修复 v1.8.3 中存储操作重启卡住，并确保重启后回到原页面。
App note en: Fixes a v1.8.3 regression that could hang storage-action restarts or lose the previous page.

### Added

### Changed

### Fixed

- 修复 v1.8.3 中清理 WebView 缓存、更改缓存目录或数据目录后，“重启并应用”可能卡住、停留在任务栏或没有回到可见主窗口的问题。
- 修复更改缓存目录后重启到默认首页的问题；迁移缓存目录时会保留恢复原页面所需的持久化 WebView 状态，同时不迁移可重新生成的缓存。

### Removed

### Internal

- 存储重启改用可从 IPC 正常返回的重启请求，并统一复用主窗口显示、取消最小化、前台激活和焦点恢复路径。
- 为存储重启、自动启动边界、窗口恢复及 WebView 持久化状态迁移补充回归测试。

## [1.8.3] - 2026-07-13

Release: 新增四格式活动记录导出与标题记录控制，并改进存储操作、排除规则和后台资源占用。
App note: 新增四格式数据导出和标题记录控制，改进存储操作与后台资源占用。
App note en: Adds four-format data export and title controls, with safer storage actions and lower background resource use.

### Added

- 设置页新增活动记录导出，可按时间范围和每种格式的默认字段导出 CSV、Markdown、Parquet 或 SQLite；支持在 32 个规范字段中按分组选择，导出结果使用稳定字段顺序与格式契约。
- 设置页、分类页和托盘新增全局、应用与网页标题记录控制；关闭后停止写入相应新标题，同时保留已有历史记录。
- “关于”页新增问题反馈渠道选择弹窗，可在 GitHub Issues 与 QQ 频道之间选择，并适配中英文和深浅主题。

### Changed

- 更改数据目录、恢复默认数据目录、清理 WebView 缓存等需要重启的存储操作，改为确认后立即安全重启并应用；取消操作不写入待处理状态。
- “启动时最小化”更名为“静默启动”；开机自启动且启用该选项时，“低耗后台”复用与手动进入后台相同的三分钟 WebView 回收策略，首次安装默认开启低耗后台，已有用户选择保持不变。

### Fixed

- 修复已排除应用或网页域名仍会写入新会话的问题；排除规则现在同时约束桌面追踪和网页活动写入。
- 修复网页同步完整 URL 丢失、升级或冷启动可能清理现有分类配置、Deflated 格式有效备份无法识别，以及远程状态接口跨域读取失败的问题。Refs [#36](https://github.com/Ceceliaee/patina/issues/36), [#37](https://github.com/Ceceliaee/patina/issues/37), [#38](https://github.com/Ceceliaee/patina/issues/38)

### Removed

### Internal

- 数据导出收口到统一 Rust owner 与 32 字段规范契约，并补充四种格式、字段默认值、空值转义、长文本和真实浏览器交互回归。
- 标题记录、排除规则、存储重启和主窗口后台回收均补充纯决策与生命周期测试，避免迟到设置、重复启动或销毁竞态覆盖用户最新意图。

## [1.8.2] - 2026-07-05

Release: 新增灵动视效开关，并改进数据页、历史时间线与页面恢复体验。
App note: 新增灵动视效，数据页、历史时间线和页面恢复更顺手。
App note en: Adds optional dynamic effects, with smoother Data, History, and page restore behavior.

### Added

- 设置页“外观”新增“灵动视效”开关，启用后侧边栏高亮、页面切换、弹窗、toast、工具页和分类页切换会使用更明显但仍克制的动效。

### Changed

- 应用会记住上次停留的主页面，普通启动和更新重启都会尽量回到原页面；低耗后台的前端缓存、主窗口 WebView 和小组件空闲释放统一缩短到 3 分钟，追踪继续保留。
- 数据页减少常规进入时的可见 loading，应用趋势拆成更轻的渲染路径，搜索和热力图悬浮提示响应更稳。
- 历史时间线弹窗可在居中日期切换器中前后切换日期，并同步外层历史页日期；网页时间线改用域名作为主行标题，减少标题变化造成的重复分组。

### Fixed

- 修复自定义分类保存后重新进入分类页可能显示为 `category_...` 新分类的问题，并保守恢复可唯一匹配的截断分类引用。Refs [#32](https://github.com/Ceceliaee/patina/issues/32)
- 修复网页时间线标题详情与外层行时长可能不一致的问题，包括短标题片段、无标题网页和同域名多标题合并场景。
- 修复历史时间线弹窗切换日期或应用 / 网页模式时高度可能跳动，以及设置页本机目录和设置快照刷新后状态可能滞留的问题。

### Removed

### Internal

- 持久化写入从前端直写收口到 Rust command 与事务 / 维护服务边界，降低设置、分类、备份和运行时状态写入分散风险。
- 启动预热、后台资源释放、运行时诊断和 updater 状态流补充边界与回归测试，约束长期资源增长。
- 灵动视效使用共享 motion token / CSS 体系，并移除 `framer-motion` 运行时依赖。
- 新增质量 typecheck、热点和 Rust boundary 检查，并归档本轮质量、资源和动效执行计划。
- Verify 与 Publish Release 工作流拆分质量门、构建、GitHub Release 和 R2 镜像 job，失败重跑时可只重跑对应环节。
- Patina Web Sync 扩展源码与发布流程迁出到独立公开 companion 仓库，Patina 主应用发布链不再打包浏览器扩展附件。

## [1.8.1] - 2026-06-30

Release: 新增 Firefox 系网页同步扩展，并改进分类管理、数据/历史响应和资源占用。
App note: 新增 Firefox 系网页同步扩展，分类管理和数据回看更顺手。
App note en: Adds Firefox-family web sync, with smoother classification and Data/History views.

### Added

- 新增 Firefox 系 Patina Web Sync 扩展，并允许 Firefox、Zen、Floorp、Iceweasel 前台窗口写入网页活动；正式发布使用 Mozilla `unlisted` 签名 `.xpi` 自分发。Refs [#29](https://github.com/Ceceliaee/patina/issues/29)
- 分类页支持重命名自定义分类、同名合并，并新增独立“已排除”筛选，管理应用和网页规则更清楚。

### Changed

- Chromium 系网页同步白名单改为明确候选集，并补充 Thorium、Cent Browser、Catsxp 与新版 360 极速浏览器 X。
- 数据页和历史页优化读模型、预热和图标加载，减少打开页面、切换视图和查看长时间范围时的等待。
- 工具运行时、追踪暂停状态和图标 / favicon 缓存改为更按需的唤醒与复用，降低后台资源占用。

### Fixed

- 修复 Windows 可执行名大小写不一致时，应用图标可能缺失或重复加载的问题。
- 设置页网页同步说明细化 Chromium / Firefox 系安装步骤，并稳定本机目录加载前的禁用按钮占位。

### Removed

### Internal

- 发布检查和 GitHub Release workflow 现在校验两套浏览器扩展，发布 Chromium zip，并签名上传 Firefox `.xpi`。
- 更新中英文 README 与页面截图，跟随当前 Dashboard、History、Data、Classification、Settings、Tools 和 About 界面。

## [1.8.0] - 2026-06-24

Release: 新增历史时间轴缩放、网页同步向导和本机目录管理，并打磨核心页面文案与布局。
App note: 新增时间轴缩放、网页同步向导和本机目录管理，核心页面更清晰。
App note en: Adds timeline zoom, web sync guidance, and local directory management, with clearer core pages.

### Added

- 历史页新增独立时间轴缩放弹窗，首装默认 `24h`，之后记住上次选择的缩放倍率，并支持 `24h / 12h / 8h / 4h / 1h` 离散缩放、同一时段展开和时间窗口平移，便于细看短会话与高频切换。Refs [#6](https://github.com/Ceceliaee/patina/issues/6)
- 设置页新增网页同步向导和本机目录管理，可引导完成 Patina Web Sync 配置，并查看、打开、迁移或清理安装目录、数据目录和 WebView 缓存。Refs [#6](https://github.com/Ceceliaee/patina/issues/6), [#20](https://github.com/Ceceliaee/patina/issues/20)

### Changed

- 核心页面文案、设置说明和 Quiet Pro 卡片间距进一步统一；数据趋势和应用趋势进入页面时预先稳定图表尺寸，减少首次打开时的跳动。
- 托盘右键菜单简化为打开主界面、暂停或恢复追踪、退出应用，追踪项会根据当前状态动态显示。
- 时间线显示分钟改为历史页时间线弹窗内的局部控制，设置页不再暴露全局最短时长设置。Refs [#6](https://github.com/Ceceliaee/patina/issues/6)

### Fixed

- 修复网页同步关闭时，历史页当日分布无法保留“分类”视图的问题，并稳定重复触发时的全局提示复用。

### Removed

- Chromium 扩展发布 zip 不再附带单独的中英文使用说明文件；网页同步配置说明统一由 Patina 设置页承载。

### Internal

- 修复发布准备 workflow 的 tag checkout 校验路径，避免 release 前验证取错引用。
- 按当前构建产物重整 bundle budget 检查，分别约束初始 JS+CSS、懒加载 JS、页面 chunk、支持 chunk 与文案来源归因，降低后续体积增长时的定位成本。
- 拆分 History、Data、App Mapping、Settings 文案、浏览器 smoke 测试、备份归档和工具仓储等高热点模块，并新增代码质量热点报告，降低后续维护和回归验证成本。
- Chromium 扩展 README 改为项目维护说明，并恢复中文项目 README；发布打包脚本只校验和打包扩展运行文件。

## [1.7.0] - 2026-06-18

Release: 新增可选网页记录，并改进分类、历史回看和数据热力图。
App note: 新增网页记录，并改进分类、历史回看和数据热力图。
App note en: Adds optional web activity recording and improves classification, History, and Data heatmaps.

### Added

- 新增可选网页记录第一版：可通过 Chrome / Chromium 插件把前台网页的域名、标题与时间写入 Patina，历史页支持网页排行与网页时间线详情。Refs [#6](https://github.com/Ceceliaee/patina/issues/6)
- 新增网页记录设置、浏览器插件 token 鉴权与 Chrome MV3 插件源码；网页记录仅保存域名、标题与 favicon。

### Changed

- “应用”页面调整为“分类”，并增加“应用 / 网页”切换，用于分别整理应用和网页域名的分类、颜色与记录规则。
- 历史页时间线、当日活动图和数据页热力图改用更一致的 Quiet Pro 控件与悬浮提示样式；数据页活动热力图新增“每日 / 每周”切换，每周视图按周总量显示柱高，每日视图在近一年范围隐藏未来日期格子，固定年份范围仍保留完整年份网格。

### Fixed

- 修复历史页时间线短会话合并后的跨度、分钟显示、24:00 终点和悬浮窗尖角对齐问题；合并后少于 30 秒的时间段不再显示在时间线上。
- 修复当日活动和趋势悬浮提示中亚秒级时长显示为 `<1s`、英文界面历史页时间跨度使用 AM / PM 的问题，现在统一显示为 `0m` 和 24 小时制。

### Removed

- 移除设置页的本机状态读取入口、旧通用本机接口配置与相关兼容路径；网页同步改为独立 HTTP 桥接。

### Internal

- 收口 GitHub Actions 发布 workflow：版本文件和 changelog 由发布准备提交承担，Actions 只从已有 tag 校验、构建和发布，避免自动生成 release commit。
- 新增 `web_activity_segments` SQLite 迁移、网页活动 Rust engine、备份恢复清理覆盖、本机接口浏览器角色隔离，以及网页历史和分类回归测试。
- 补充历史时间线、时间格式、数据热力图、当日活动与应用过滤的回归测试。

## [1.6.0] - 2026-06-13

Release: 结束旧 Time Tracker 兼容窗口，并改进历史回看、应用搜索与追踪稳定性。
App note: 1.5.2 版本前的用户请先安装 1.5.2 完成本地数据迁移；本版优化历史回看、应用搜索与关于页体验。
App note en: Pre-1.5.2 users: install 1.5.2 first to migrate local data. Improves History review, app search, and About.

### Added

- 历史页新增横向时间轴，可按应用或分类快速扫描当天活动分布，并打开弹窗查看合并后的时间线片段。Refs [#6](https://github.com/Ceceliaee/patina/issues/6)

### Changed

- 清理版本只使用 Patina 当前身份、`%APPDATA%\Patina` 和 `patina.db`；已经升级到 `1.5.2` 并成功启动过的用户，本地计时数据无需额外操作。
- WebDAV 远程备份现在只使用当前 Patina credential target 和当前 Patina index 格式；已保存的 `/TimeTracker` 会被当作普通显式远端目录值，不再自动改写成 `/Patina`。
- 历史页调整为弹窗时间线列表、左侧当日摘要与当日活动、右侧当日分布的回看结构；新增总活跃时长、活跃跨度和高峰时段，并记住“应用 / 分类”显示模式。Refs [#8](https://github.com/Ceceliaee/patina/issues/8)
- 应用页搜索框现在可同时搜索应用和分类名称，方便筛出某个分类下记录过的软件并继续整理或改名。Refs [#6](https://github.com/Ceceliaee/patina/issues/6)
- 追踪健康状态改为读取轻量运行时快照，并避免前端健康轮询重叠，降低后台健康检查对长期追踪的额外压力。
- 关于页统一 GitHub Star、问题反馈和赞助入口的图标与颜色；更新面板的赞助入口改为打开应用内赞助弹窗。
- Patina 自身进程现在会作为可记录应用保留，并统一显示为 Patina，避免被旧身份过滤规则当作系统噪音。

### Fixed

- 修复历史页横向时间轴未按“活动保持时间”合并短空档两侧同一应用或分类分段的问题。
- 修复数据页趋势图进入页面时可能闪动，以及应用趋势搜索无匹配或清空搜索后列表高度与选中状态可能不稳定的问题。
- 修复小时活动分类堆叠柱图 tooltip 可能遮挡图表或随高度变化漂移的问题。
- 修复会话读模型可能让目标时间范围外的会话进入编译流程，影响历史或数据统计边界的问题。
- 修复工具页软件提醒允许输入未记录软件并创建无效规则的问题。
- 修复 Windows 上按 `Win+D` 显示桌面后，Patina 主窗口可能无法从任务栏或托盘重新打开的问题。Refs [#18](https://github.com/Ceceliaee/patina/issues/18)

### Removed

- 移除旧 `com.timetracker*` identifier 识别、旧 `%APPDATA%\com.timetracker\timetracker.db` 自动迁移、旧迁移状态文件写入和旧目录/WebView 兼容清理入口；清理版本不再从迁移前版本直接自动迁移本地数据库。
- 移除旧 WebDAV credential target fallback、旧 `TimeTrackerBackup` 本地备份恢复兼容、旧 `Time Tracker` 远程备份 index 合并和 `/TimeTracker` 自动归一到 `/Patina` 的兼容逻辑。
- 移除旧 Time Tracker 安装器 hook、旧 autostart 清理入口，以及前端 `time-tracker:*` 本地偏好 key 迁移逻辑。

### Internal

- 完成旧身份兼容清理版本的版本号、发布说明和长期版本文档同步。
- 将工具备份恢复读写逻辑从 Tools repository 拆出到独立模块，并补充 History timeline、追踪健康轮询和工具提醒表单回归测试。
- 收紧 bundle budget 检查和 Vite 依赖扫描入口，避免构建产物被误识别为额外入口并提升发布前质量门槛稳定性。
- 更新中英文 README 与长期文档，补齐工具页在当前信息架构中的位置、兼容清理边界和发布准备口径。
- 发布脚本将应用内更新说明长度上限调整为中文 `60` 字、英文 `120` 字，方便在迁移提醒场景下保留必要上下文。

## [1.5.2] - 2026-06-10

Release: 将底层应用身份与本地数据目录迁移到 Patina。
App note: 本地数据会自动迁移到 Patina 目录。
App note en: Local data now migrates automatically to Patina folders.

### Added

- 暂无。

### Changed

- 底层应用身份与用户可见数据目录统一迁移到 Patina；新数据写入 `%APPDATA%\Patina`，数据库文件名改为 `patina.db`。
- WebView2 数据根目录改为 `%LOCALAPPDATA%\Patina`，实际运行缓存为 `%LOCALAPPDATA%\Patina\EBWebView`，避免继续生成反向域名命名的用户可见目录。
- 旧 `Time Tracker` 本地备份格式和旧 WebDAV 远程备份入口在迁移窗口内继续兼容；恢复后会按 Patina 身份继续保存。

### Fixed

- 从旧 `%APPDATA%\com.timetracker\timetracker.db` 自动迁移到 `%APPDATA%\Patina\patina.db`，迁移成功并验证通过后会清理已知旧数据文件和旧 WebView cache。
- 旧 WebDAV 凭据会在读取成功后迁移到新的 Patina 凭据目标，避免远程备份设置在升级后丢失。

### Removed

- 暂无。

### Internal

- 为 D+10 清理版本保留旧身份兼容代码的退出边界；迁移窗口结束后将移除旧身份、旧数据库名、旧备份 identity 和旧 credential target 的兼容入口。

## [1.5.1] - 2026-06-10

Release: 修复更名后旧 Time Tracker 自启动仍可能启动 1.4.3 的问题。
App note: 修复旧版本自启动问题。
App note en: Fixes legacy Time Tracker autostart after the rename.

### Added

- 暂无。

### Changed

- 新安装包主程序名从 `patina.exe` 调整为 `Patina.exe`，开始菜单目录固定为 `Patina`。

### Fixed

- 修复 `Time Tracker` 更名为 `Patina` 后旧安装目录、旧快捷方式和旧开机自启入口仍可能启动 1.4.3 的问题；新安装包会清理旧入口，运行时也会移除旧自启动注册值。

### Removed

- 暂无。

### Internal

- 暂无。

## [1.5.0] - 2026-06-09

Release: 产品更名为 Patina，并新增轻量时间工具页面。
App note: 软件已更名为 Patina，并新增提醒、计时器和番茄钟工具。
App note en: The app is now Patina and adds reminders, timers, and Pomodoro tools.

### Added

- 新增 `Tools / 工具` 页面，提供提醒、正/倒计时和番茄钟三个轻量主动时间工具；工具状态可通过侧边栏低噪音入口返回。Refs [#14](https://github.com/Ceceliaee/patina/issues/14)

### Changed

- 产品显示名、仓库、发布标题、安装包名称和应用内链接从 `Time Tracker` 更新为 `Patina`，同时保留原 Tauri identifier 与 `timetracker.db`，保证旧版本升级连续性。
- WebDAV 固定远端目录从 `/TimeTracker` 更新为 `/Patina`；旧远端备份会并入恢复列表，避免升级后看不到历史远端备份。
- 工具到期提醒改为用户主动启动后的固定反馈；设置页和全局设置 schema 不再承载工具偏好，具体工具时长与操作留在 Tools 页面。

### Fixed

- 暂无。

### Removed

- 暂无。

### Internal

- 新增工具页 SQLite 表、Rust runtime/IPC、前端 runtime gateway、备份恢复覆盖和 Tools smoke 验证，并将首包 bundle 预算校准到新入口后的实际范围。
- 更新发布脚本、GitHub Actions、README、issue 模板和长期文档中的 Patina 命名规则。

## [1.4.3] - 2026-06-07

Release: 新增低耗后台模式，降低空闲界面资源占用。
App note: 新增低耗后台，并优化挂件与后台资源占用。
App note en: Added low-footprint background mode.

### Added

- 设置页“常驻”新增“低耗后台”开关。开启后，关闭到托盘并后台闲置时会释放主界面内存，托盘和后台记录继续保留；重新打开主界面时会重新加载。

### Changed

- 挂件隐藏后会在后台闲置时释放挂件窗口资源，减少不使用挂件时的 WebView 占用。
- 挂件图标改为按需读取并缓存，减少挂件界面接收的重复图标数据。
- 优化 Windows 前台窗口和图标查询路径，减少长期运行时的重复系统查询与资源占用。

### Fixed

- 暂无。

### Removed

- 暂无。

### Internal

- 新增开发诊断接口，用于观察 WebView 数量、线程数、句柄数和进程内存等资源状态。
- Windows 前台窗口、图标、句柄、GDI 与 COM 资源查询补充 RAII guard 和缓存统计，降低后续资源回归风险。
- 浏览器 UI smoke 首屏等待在 CI 中更稳，减少冷启动导致的误失败。
- 归档资源性能、WebView 内存与低耗后台执行方案。

## [1.4.2] - 2026-06-06

Release: 提高长时间运行稳定性，减少前台探测卡住造成的异常占用。
App note: 提高长期计时稳定性。
App note en: Improved long-run tracking stability.

### Added

- 暂无。

### Changed

- 应用在后台停留较久后返回浏览类页面时会回到今天页，减少长时间挂起后继续展示旧页面状态的困惑。
- 启动预热与页面缓存释放更稳定，减少长时间运行时不必要的后台资源占用。

### Fixed

- 修复前台窗口探测超时后仍可能持续创建后台探测任务的问题，降低线程、句柄和内存异常增长风险。Refs [#15](https://github.com/Ceceliaee/time-tracking/issues/15)
- 前台探测卡住时改为有界恢复与缓存 fallback，短暂异常静默恢复，长期不可恢复时复用现有红色状态灯提示异常，避免把未知前台时间错误记入旧应用。Refs [#13](https://github.com/Ceceliaee/time-tracking/issues/13)、[#15](https://github.com/Ceceliaee/time-tracking/issues/15)

### Removed

- 暂无。

### Internal

- 补充前台探测运行时诊断字段、widget hard degraded 显示测试，以及完整 `check:full` 发布验证。
- 归档前台探测自恢复执行方案。

## [1.4.1] - 2026-06-04

Release: 改进数据页首屏响应与后台缓存释放。
App note: 改进数据页打开体验与后台缓存释放。
App note en: Improved Data page opening and background cache release.

### Added

- 暂无。

### Changed

- Data 页在前台打开时会预热首屏所需的趋势与热力图快照，并复用轻量首屏缓存，让常规进入 Data 页时不再显示可见 loading。

### Fixed

- 限制 Data 页趋势快照与热力图会话缓存规模，并在应用进入后台一段时间后释放 Data 重型缓存，降低长时间运行后的资源增长风险。Refs [#13](https://github.com/Ceceliaee/time-tracking/issues/13)
- 修复更新状态订阅在组件卸载后才完成注册时可能未及时释放监听的问题。

### Removed

- 暂无。

### Internal

- Data 首屏缓存以字段校验和缓存重建为准，不引入版本化兼容迁移路径。
- 归档 Data 前台预热与无可见 loading 执行计划。

## [1.4.0] - 2026-06-04

Release: 新增 WebDAV 远程备份，并改进自动更新备用链路。
App note: 新增 WebDAV 远程备份。
App note en: Added WebDAV remote backups.

### Added

- 新增 WebDAV 远程备份目标，可将结构化备份上传到用户自己的 WebDAV 存储，并从远端备份下载、预览后恢复。Refs [#5](https://github.com/Ceceliaee/time-tracking/issues/5)

### Changed

- 改进应用内更新链路，保留 GitHub Releases 作为主更新源，并支持 R2 备用更新镜像，降低 GitHub 链路偶发失败对自动更新的影响。Refs [#12](https://github.com/Ceceliaee/time-tracking/issues/12)

### Fixed

- 暂无。

### Removed

- 暂无。

### Internal

- 暂无。

## [1.3.0] - 2026-06-01

Release: 新增本机接口与数据页历史范围选择，方便本地集成和回看更长时间段。
App note: 新增本机接口和历史范围选择。
App note en: Added local status endpoint and custom history ranges.

### Added

- 数据页活动趋势与应用趋势的中间范围标签现在可以打开日历弹层，选择自然周、自然月、自然年或任意自定义历史区间（[#6](https://github.com/Ceceliaee/time-tracking/issues/6)）。
- 设置页当时新增默认关闭的同机集成端点；该能力已在后续版本移除（[#4](https://github.com/Ceceliaee/time-tracking/issues/4)）。

### Changed

- 数据页保留近 7 天、近 30 天和近一年的快捷切换；应用特殊范围后，任一外侧箭头可快速恢复近 7 天（[#6](https://github.com/Ceceliaee/time-tracking/issues/6)）。

### Fixed

- 修复少数窗口切换场景下，活动计时可能无法及时更新的问题。

### Removed

- 暂无。

### Internal

- 数据页趋势与热力图改用最小聚合 DTO，并在相同日期区间之间复用趋势快照；长区间查询不再额外读取 `session_title_samples` 标题详情或 History 时间线字段。
- tracking runtime 启动新会话时会在同一 SQLite 事务内封口旧 active session 及其标题样本，避免触发单一 active session 唯一索引冲突。

## [1.2.0] - 2026-05-31

Release: 增强活动回看与应用分类控制，新增按小时查看分类构成和从数据页直达历史详情。
App note: 增强活动回看与分类控制。
App note en: Improved activity review and app classification control.

### Added

- 支持从数据页双击活动热力图、日粒度活动趋势和应用趋势中的日期，直接打开对应日期的历史详情（[#8](https://github.com/Ceceliaee/time-tracking/issues/8)）。

### Changed

- Dashboard“今日活动”和 History“当日活动”支持切换分类分层小时柱，便于查看每小时活动构成；所选模式会在页面之间同步，并在重新打开应用后保留（[#3](https://github.com/Ceceliaee/time-tracking/issues/3)、[#6](https://github.com/Ceceliaee/time-tracking/issues/6)）。
- 应用分类改为由用户手动确认；升级时会保留历史记录中已有应用的旧版自动分类结果，此后新出现且未手动分类的应用统一进入“未分类”，不再持续通过内置映射或关键字规则自动归类（[#6](https://github.com/Ceceliaee/time-tracking/issues/6)）。

### Fixed

- 暂无。

### Removed

- 暂无。

### Internal

- 增加一次性分类兼容桥接，升级时原子保存历史应用分类和完成标记，兼容窗口结束后可独立移除。
- 补充分类迁移、设置持久化、主题初始化、数据热力图交互和小时分类分层的回归验证。

## [1.1.3] - 2026-05-30

Release: 提高长期运行稳定性，降低 Windows 音频和窗口探测导致异常占用的风险。
App note: 提高长期计时稳定性。
App note en: Improved long-run tracking stability.

### Added

- 暂无。

### Changed

- 将音频与系统媒体持续参与探测改为后台快照源，主计时循环只读取最近快照，减少 Windows API 卡顿对普通计时的影响。

### Fixed

- 降低 Explorer shell surface 和失败图标提取反复触发高成本窗口图标 fallback 的风险。
- 降低 tracking runtime 高频 settings 读取与 heartbeat/sample timestamp 写入对长期运行的压力。

### Removed

- 暂无。

### Internal

- 新增 `AudioSnapshot`、音频 probe 状态和 stale snapshot 语义，区分无音频、探测不可用和快照过期。
- 为音频 probe 增加防重入保护，避免 Windows Core Audio 调用超时后继续叠加后台 blocking 任务。
- 本地 release 构建使用独立应用身份和配置，便于和正式安装版并行验证。
- 归档 issue #2 Windows tracking 稳定性执行方案。

## [1.1.2] - 2026-05-25

Release: 降低前台窗口采样开销，减少特定 Windows 场景下 CPU 异常占用风险。
App note: 降低 CPU 异常占用风险。
App note en: Reduced CPU spike risk.

### Added

- 暂无。

### Changed

- 暂无。

### Fixed

- 降低前台窗口采样中进程路径查询的 CPU 成本，避免每秒固定扫描全量进程列表，减少特定 Windows 场景下 CPU 异常占用的风险（[#2](https://github.com/Ceceliaee/time-tracking/issues/2)）。

### Removed

- 暂无。

### Internal

- 补充 Windows 前台进程详情解析测试，覆盖路径提取、主路径优先和 snapshot fallback 行为。

## [1.1.1] - 2026-05-25

Release: 修复中文自定义分类在重新加载后显示为编码乱码的问题。
App note: 修复中文分类乱码。
App note en: Fixed Chinese category garbling.

### Added

- 暂无。

### Changed

- 暂无。

### Fixed

- 修复中文自定义分类应用到软件后，重新加载应用映射时可能变成 `%25...` 编码乱码并重复生成乱码分类的问题（[#1](https://github.com/Ceceliaee/time-tracking/issues/1)）。

### Removed

- 暂无。

### Internal

- 补充中文自定义分类编码归一化回归测试，覆盖旧的重复编码分类自动恢复为规范分类 ID。

## [1.1.0] - 2026-05-24

Release: 新增历史窗口标题明细，让切换网页、文件和文档时的活动回看更可信。
App note: 新增历史标题明细。
App note en: Added history title details.

### Added

- 历史页活动详情新增窗口标题明细，可查看同一会话内网页、文件或文档标题的时间片段。

### Changed

- 标题记录开关关闭后不再继续保存该应用新的窗口标题样本，重新开启后从后续可见标题继续记录。
- 备份文件会包含窗口标题明细，恢复新备份后可保留历史活动详情中的标题列表。
- 备份恢复说明补充窗口标题明细范围，恢复前可更清楚判断备份内容。

### Fixed

- 修复历史详情中重复标题可能被拉成跨越中间其他标题的大时间段的问题。
- 清理历史记录和清空窗口标题时同步清理标题采样数据，避免残留不可见明细。
- 修复合并恢复新备份时标题样本可能无法对齐实际恢复后会话的问题。

### Removed

- 暂无。

### Internal

- 新增 `session_title_samples` SQLite 表、旧库直升修复与回填、Rust 写侧 repository 和前端 read model 测试覆盖。
- 增加高标题样本量 History read model 性能基准，覆盖 `4900` 段会话与 `19600` 条标题样本。

## [1.0.1] - 2026-05-23

Release: 改进追踪设置中活动保持时间的说明，让无操作停止计时与短暂切屏返回的行为更清楚。
App note: 改进追踪设置文案。
App note en: Improved tracking settings copy.

### Added

- 暂无。

### Changed

- 将追踪设置中的“合并间隔”改为“活动保持时间”，并更新中英文说明，避免误解为只影响时间线合并。

### Fixed

- 暂无。

### Removed

- 暂无。

### Internal

- 暂无。

## [1.0.0] - 2026-05-21

Release: 确立 1.0 稳定版本线，完成发布验证与本地桌面主路径 smoke。
App note: 进入 1.0 稳定版本线。
App note en: Time Tracker is now on the 1.0 stable line.

### Added

- 暂无。

### Changed

- 正式进入 1.0 稳定版本线，后续版本按标准 SemVer 管理。
- 完成 v0.8.1 发布演练与发布后 smoke，确认主路径、更新入口与数据安全流程可用。

### Fixed

- 暂无。

### Removed

- 暂无。

### Internal

- 归档 v0.8.1 发布后 smoke 清单，作为 1.0.0 发布决策依据。

## [0.8.1] - 2026-05-21

Release: 收窄旧启动预热与测试辅助边界，提升发布前工程验证一致性。
App note: 提升内部质量与发布验证稳定性。
App note en: Improved internal quality and release verification stability.

### Added

- 暂无。

### Changed

- 暂无。

### Fixed

- 暂无。

### Internal

- 清理旧启动预热入口、重复 pause-sync 规则与测试专用共享层 helper，收窄生产代码边界并同步验证脚本。

## [0.8.0] - 2026-05-21

Release: 提升托盘打开后的首次切页流畅度，并修复托盘与挂件的轻微闪烁问题。
App note: 提升托盘打开后的切页流畅度，并减少托盘和挂件闪烁。
App note en: Smoother tray opening and first view switching.

### Added

- 启动后会在后台分步预热 History、Data、App Mapping、Settings 和 About 的页面代码与默认首屏数据，让开机自启动后再从托盘打开时更接近热启动体验。
- Data 页会预热默认 7 天数据和最近一年热力图缓存，减少首次进入数据页时的整页加载感。

### Changed

- 非首页页面的懒加载资源改为统一的后台 warm-up 队列管理，避免分散的预热 effect 互相错开或重复。
- About 页会复用已预热的设置 bootstrap 信息，减少首次进入关于页时的加载状态。
- README 增加主界面、历史、数据、应用映射、设置和关于页面截图，方便首次了解产品界面。

### Fixed

- 修复托盘左键打开主界面时可能闪出菜单小卡片的问题。
- 移除桌面挂件展开区域的额外阴影，减少挂件附近出现矩形阴影的观感问题。
- 修复页面 chunk 已经加载但首次点击仍可能短暂显示整页加载的问题。

### Removed

- 暂无。

### Internal

- 新增启动 warm-up 服务、预加载状态测试和真实浏览器 smoke 验收，覆盖后台预热后切页不显示 app 级 loading 的场景。
- 归档 lazy view 预加载和启动后台 warm-up 的执行计划。
## [0.7.4] - 2026-05-20

Release: 提升设置保存可靠性，并收窄挂件权限与应用安全边界。

App note: 提升设置保存可靠性与安全边界。
App note en: Improved settings reliability and security boundaries.

### Added

- 暂无。

### Changed

- 微调应用图标资源，保持安装包、窗口和系统展示场景中的图标一致。
- 收窄桌面挂件权限，减少挂件窗口可访问的数据库写入能力。
- 明确生产版本的内容安全策略，减少未评审的运行时默认安全例外。

### Fixed

- 提升设置保存可靠性，多项设置会通过后端事务一次性保存，避免部分写入成功、部分失败的中间状态。
- 修复挂件图标读取路径过宽的问题，让挂件通过更窄的后端读取接口获取图标。
- 修复界面语言同步在渲染阶段产生副作用的问题。
- 清理数据页构建时的误导性拆包警告。

### Removed

- 暂无。

### Internal

- 增加架构守护检查，防止挂件权限、图标读取边界和文案同步副作用回退。
- 归档架构与工程质量 9.0+ 执行记录。

## [0.7.3] - 2026-05-20

Release: 修复更新说明语言、应用记录噪音和任务管理器图标显示。

App note: 修复更新说明、应用过滤和图标显示。
App note en: Fixed update notes, app filtering, and icon display.

### Added

- 暂无。

### Changed

- 应用图标增加浅色底板，改善 Windows 任务管理器等小尺寸场景下的可读性。

### Fixed

- 修复应用内更新说明在中文界面仍可能显示英文的问题。
- 屏蔽火绒升级程序 `hrupdate.exe`，避免它继续进入追踪和应用映射候选。
- 修复 Data 页三个分析面板标题左边距不一致的问题。

### Removed

- 暂无。

### Internal

- 补充发布说明生成和进程过滤的回归测试。

## [0.7.2] - 2026-05-20

Release: 修复数据页加载、热力图与应用趋势显示问题。

App note: 修复数据页加载与显示。
App note en: Fixed Data page loading and display.

### Added

- 暂无。

### Changed

- Data 页会在启动后空闲时预加载页面代码，并减少加载态渲染节点，让首次进入和范围切换更轻。
- 活动趋势、活动热力图和应用趋势在加载中保留稳定尺寸，减少容器大小变化和整页闪动。

### Fixed

- 修复数据页切换时间范围或首次加载时曲线、热力图和容器可能闪动的问题。
- 修复应用趋势中同一应用可能重复显示，以及删除应用记录后数据页仍显示旧缓存的问题。
- 修复活动热力图近一年和年份视图中未来日期、非所属年份日期仍显示格子的问题。
- 修复更新通道生成说明时可能混入另一种语言内容的问题。

### Removed

- 暂无。

### Internal

- 补充数据页读模型和发布说明生成的回归测试覆盖。

## [0.7.1] - 2026-05-17

Release: 修复英文界面更新说明仍显示中文的问题。

App note: 修复英文更新说明显示。
App note en: Fixed English release notes.

### Added

- 暂无。

### Changed

- 更新通道的应用内说明改为包含中英文短说明，后续版本会按当前界面语言显示对应内容。

### Fixed

- 修复英文界面的更新弹窗仍直接显示中文发布说明的问题。

### Removed

- 暂无。

### Internal

- 发布脚本支持 `App note en:` 字段，并在 `latest.json` 中写入可本地化的更新说明。

## [0.7.0] - 2026-05-17

Release: 改进应用映射搜索、备份恢复确认和今日概览体验。

App note: 改进应用映射与备份恢复。
App note en: Improved app mapping and backup restore.

### Added

- 应用映射新增搜索框，可按应用名称或可执行文件名快速筛选候选应用。

### Changed

- 备份恢复会先在弹窗中选择替换或合并策略，再执行恢复，降低误操作风险。
- 今日页标题区改为更安静的概览说明，小时活动卡片和宽屏布局更贴近 Quiet Pro。
- Data 页会自动选中默认应用趋势，减少进入页面后的空状态。
- 自定义分类名称限制为更短的标签，分类和颜色重置改为图标动作。

### Fixed

- 修复应用映射编辑中默认分类和名称可能受到已保存覆盖项影响的问题。
- 修复重置单个应用覆盖后，名称草稿和编辑状态可能残留的问题。

### Removed

- 暂无。

### Internal

- 补充分离默认应用映射与用户覆盖映射的接口和测试覆盖。

## [0.6.8] - 2026-05-17

Release: 修复历史浮层与系统进程过滤，完善旧库升级保护。

App note: 修复历史浮层和系统进程过滤。

### Added

- 暂无。

### Changed

- 首装默认将时间线最短时长调整为 5 分钟，和历史页默认展示粒度保持一致。

### Fixed

- 修复历史时间线详情浮层在列表内滚动时会关闭、内容滚动到底部后消失，以及悬停提示样式不符合 Quiet Pro 且可能超出应用边界的问题。
- 修复 Quiet Select 和历史详情按钮在靠近底部时只能向下展开的问题；空间不足时会自动向上展开，按钮初始方向保持向右。
- 修复应用识别列表中紧贴品牌或产品名的更新、安装、卸载辅助进程未被通用过滤的问题，并隐藏更多 Windows 核心进程与 Microsoft 后台组件。
- 修复旧版 SQLite 数据库直接升级到当前压缩基线时，`sessions` 表缺少 `continuity_group_start_time` 列会导致启动或写入失败的问题；升级前会自动补列、回填历史会话并保留单一 active session 约束。

### Removed

- 暂无。

### Internal

- 扩展前端与 Rust 架构边界门禁，覆盖 `app / features / shared / platform` 方向规则、raw 协议命名扩散，以及 Rust 入口层、domain、platform 的轻量边界检查。
- 将 tracking domain 中的进程过滤、持续参与身份识别与状态解析拆到明确 owner 模块，`tracking.rs` 保留为薄聚合出口。

## [0.6.7] - 2026-05-16

Release: 完成过渡兼容代码清理，收紧备份恢复入口并压缩 SQLite 迁移基线。

App note: 完成内部兼容清理，保留当前数据结构。

### Added

- 暂无。

### Changed

- 备份恢复只接受当前结构化 `.zip` 备份格式，旧 `.json`、`.ttbackup` 和旧 zip 内 `backup.json` 不再作为恢复入口。
- 备份预览状态改为“是否可恢复”的语义，避免继续暴露过渡期的兼容性命名。

### Fixed

- 暂无。

### Removed

- 移除旧应用分类值、旧设置值和旧备份格式的过渡读取逻辑。

### Internal

- SQLite 迁移压缩为当前 schema 基线，并在启动时仅对已完成 `0.6.6` 升级的数据库归一化 `_sqlx_migrations` 历史。

## [0.6.6] - 2026-05-15

Release: 将旧数据升级入口合并到 0.6.6，保留 0.6.4 直接升级保护。

App note: 保留旧数据升级保护。

### Added

- 暂无。

### Changed

- 将实际过渡升级入口后移到 `0.6.6`，继续保留旧应用分类、旧设置值、旧备份格式和 SQLite 迁移历史的升级保护。

### Fixed

- 暂无。

### Removed

- 暂无。

### Internal

- 明确 `0.6.5` 已发布但不作为实际用户升级门禁，后续完全简并工作推迟到 `0.6.7`。

## [0.6.5] - 2026-05-15

Release: 保留旧数据升级入口，归一旧设置和应用分类，并统一新备份格式。

App note: 保留旧数据升级，并导出新备份。

### Added

- 暂无。

### Changed

- 旧应用分类 override 和旧设置值会在读取后归一写回当前格式，为下一版移除兼容代码做准备。
- 备份导出统一使用当前结构化 `.zip` 格式；旧 `.json`、`.ttbackup` 和旧 zip 内 `backup.json` 仍可作为过渡导入格式读取。

### Fixed

- 暂无。

### Removed

- 暂无。

### Internal

- 删除应用分类 feature 下的历史转发壳，调用方直接使用 `shared/classification/*` 的真实 owner。
- 保留 0.6.4 SQLite migration repair 与 no-op migration，避免已安装版本升级时数据库启动失败。

## [0.6.4] - 2026-05-15

Release: 修复文件资源管理器与桌面识别，并补充中文 README 与基础 i18n 结构。

App note: 修复桌面与资源管理器追踪。

### Added

- 新增简体中文 README，并在中英文 README 之间提供语言切换入口。

### Changed

- README 重新整理为更清晰的产品介绍、下载入口、功能预览和源码运行说明。
- 界面文案与格式化工具改为轻量 i18n 结构，便于后续维护中英文内容。
- CMD、PowerShell、Windows Terminal 等终端默认按开发工具统计。
- 文件资源管理器的默认名称和分类更贴近实际使用场景。

### Fixed

- 修复点击桌面背景可能被记录为文件资源管理器的问题。
- 修复文件资源管理器窗口与桌面 Shell 共用 `explorer.exe` 后难以区分的问题。
- 修复浏览器 smoke 测试中应用图标资源缺失导致的 404。

### Removed

- 移除未使用的 Vite 默认图标资源。

### Internal

- 补充前台窗口类、应用映射和默认名称的回归测试，覆盖桌面 Shell 与资源管理器边界。

## [0.6.3] - 2026-05-14

Release: 改进设置保存、更新失败提示与长期运行稳定性。

App note: 改进设置保存语义与更新失败提示。

### Added

- 暂无。

### Changed

- 主题配色弹窗的“确认”现在只保存当前浅色或深色配色，不再连带保存打开弹窗前的其他未保存设置。
- 关闭“开机自启动”时，“启动时最小化”会保留原选择并以禁用状态展示，避免误以为设置被自动关闭。
- 检查更新失败时，提示会说明当前网络可能无法连接 GitHub，并引导稍后重试或手动下载。

### Fixed

- 修复确认主题配色后可能清除语言预览、导致界面跳回已保存语言的问题。
- 修复更新失败详情直接显示底层请求错误和 GitHub URL 的问题，避免把技术日志暴露给普通用户。

### Removed

- 暂无。

### Internal

- 收口 Rust tracking runtime 的数据访问边界，减少核心行为层对 SQLite 实现细节的直接依赖。
- 将 `shared` 到 `platform/persistence` 的 session 读模型兼容壳退役，并补充架构边界检查。
- 拆分 Quiet Pro 样式入口与主题选项 owner，降低 `App.css` 与设置外观面板的长期维护成本。
- 将 Rust clippy 与真实浏览器 UI smoke 纳入完整验证门槛，并归档本轮架构与工程质量执行记录。

## [0.6.2] - 2026-05-13

Release: 将更新清单迁移到 GitHub Release 附件，并停用独立 updates 分支。
App note: 更新通道迁移至 Release 附件。
### Added

- 暂无。
### Changed

- 更新通道改为从 GitHub Release 附件读取 `latest.json`，不再依赖独立的 `updates` 分支。
- 发布流程会把 `latest.json` 与安装包一起上传到 GitHub Release，后续发布链路更集中。
### Fixed

- 暂无。
### Removed

- 移除发布流程中强推 `updates` 分支的步骤。
### Internal

- 暂无。
## [0.6.1] - 2026-05-13

Release: 优化历史时间线的活动摘要与窗口标题详情查看。
App note: 优化历史时间线详情。
### Added

- 暂无。
### Changed

- 历史时间线默认显示更简洁的应用活动摘要，避免长窗口标题挤占列表空间。
- 活动详情改为浮层展开，可查看同一应用下不同窗口标题及各自的起止时间。
- 数据安全区的备份操作文案从“导出”调整为“备份”，表达更贴近实际用途。
### Fixed

- 暂无。
### Removed

- 暂无。
### Internal

- 为时间线标题明细补充读模型测试，确保合并后的标题仍保留首尾时间。
## [0.6.0] - 2026-05-12

Release: 新增界面语言切换，并优化全局文案表达。
App note: 新增界面语言切换。
### Added

- 设置页「外观」新增语言设置，支持中文与 English 切换，并可在保存前即时预览。
- 新增英文界面文案，主窗口、设置页、更新弹窗、toast、确认框和侧边挂件会随语言设置更新。
### Changed

- 全局界面文案收敛到统一 copy 结构，中文表达更短、更贴近软件界面，并便于后续继续翻译。
- 外观区配色按钮的字号和字重与相邻分段控件对齐，减少英文界面下的视觉突兀。
### Fixed

- 修复部分侧边栏、日历星期、热力图星期、分类标签和挂件状态文案在切换语言后仍可能停留在旧语言的问题。
### Removed

- 暂无。
### Internal

- 补充语言设置持久化、copy key 对齐、settings 归一化和 UI smoke 覆盖，确保中英文文案结构一致。
## [0.5.1] - 2026-05-11

Release: 优化主题配色与预览体验，并修复挂件主题同步。

App note: 优化主题配色与预览。

### Added

- 暂无。

### Changed

- 浅色主题列表调整为默认、Absolutely、Catppuccin、Everforest、GitHub、Gruvbox、Linear、Notion、One、Proof、Raycast、Rose Pine、Solarized、Vercel、VS Code Plus 和 Xcode。
- 深色主题列表调整为默认、Absolutely、Ayu、Catppuccin、Dracula、Everforest、GitHub、Gruvbox、Linear、Lobster、Material、Matrix、Monokai、Night Owl、Nord、Notion、One、Oscurange、Raycast、Rose Pine、Sentry、Solarized、Temple、Tokyo Night、Vercel、VS Code Plus 和 Xcode。
- 主题配色统一按 Quiet Pro token 转译，减轻浅色主题的内容底色，并增强浅色主题线框可见性。

### Fixed

- 修复侧边挂件在主窗口保存主题后不会跟随更新的问题。
- 修复主题选择弹窗中点取消不会撤回临时预览的问题。

### Removed

- 暂无。

### Internal

- 为设置保存后的多窗口主题同步补充运行时通知，并更新设置归一化测试覆盖。

## [0.5.0] - 2026-05-10

Release: 新增浅色、深色和跟随系统的外观设置，并支持分别选择主题配色。

App note: 新增外观模式与主题配色设置。

### Added

- 设置页新增外观区域，可在浅色、深色和跟随系统之间切换。
- 浅色和深色模式现在可以分别选择配色方案，并在保存前即时预览。

### Changed

- 主窗口和侧边挂件会使用同一套已保存的外观设置，图表、控件和页面 chrome 会随主题同步调整。
- 数据页的热力图图例和应用趋势选中状态调整了排列顺序，在紧凑空间中更稳定。

### Fixed

- 暂无。

### Removed

- 暂无。

### Internal

- 外观设置已纳入应用设置持久化、默认值配置、设置补丁生成和回归测试覆盖。

## [0.4.5] - 2026-05-09

Release: 在数据页补充按应用查看趋势的能力，并优化全屏数据布局。

App note: 数据页新增应用趋势查看。

### Added

- 数据页新增应用趋势区域，可按应用查看总时长、平均时长、活跃天数、峰值日和趋势曲线。
- 应用趋势支持搜索应用、显示应用图标，并可独立切换近 7 天、近 30 天和近一年范围。

### Changed

- 数据页全屏布局调整为活跃趋势、活跃热力图和应用趋势并列组织，减少关键图表之间的跳转。
- 应用趋势近一年视图按月份聚合，并将平均指标改为月均。

### Fixed

- 暂无。

### Removed

- 暂无。

### Internal

- 明确发布版本选择规则，并补充应用趋势读模型测试。

## [0.4.4] - 2026-05-08

Release: 增强今日、历史和数据分析视图，并改进设置默认值、应用映射过滤与发布验证。

App note: 改进今日、历史和数据分析体验。

### Added

- 新增独立“数据”侧边栏页面，集中展示活跃趋势、长期活跃热力图、区间总时长和平均时长。
- 新增独立“关于”侧边栏入口，版本、更新与反馈信息不再混在其他页面里。
- 历史页日期按钮现在可以打开 Quiet Pro 风格日历，直接选择要查看的日期。
- 首页专注分布新增“比昨天增加 / 减少”轻提示，并用上升 / 下降图标辅助识别今日变化。

### Changed

- 首页“概览”改名为“今天”，专注分布、应用排行和今日能量脉冲重新按小窗口与全屏场景整理布局。
- 数据页活跃趋势支持近 7 天、近 30 天和近一年切换，右侧总时长与平均时长卡片会跟随当前范围同步更新。
- 近一年趋势改为按最近 12 个自然月聚合，近 30 天趋势按日期自适应展示，避免坐标过密或重复月份。
- 长期活跃热力图改为 GitHub 式日历热力图，支持近一年和可用年份切换，并使用更克制的 Quiet Pro 图例与提示。
- 首次安装默认启用“最小化到挂件”和“关闭到托盘”，新用户打开后的窗口行为更符合当前默认推荐。
- 设置页与应用映射页的未保存、已更新和已保存状态提示改为更一致的 Quiet Pro 表达。
- 历史页和数据页的图表文案、时间格式与坐标刻度更统一，悬浮提示不再混用英文 `hours`。

### Fixed

- 过滤安装、卸载和临时更新类 `.tmp` 进程，避免它们进入应用映射候选，同时保留 Geek Uninstaller 等真实工具程序。
- 修复数据页切换范围或进入页面时趋势图、热力图和指标卡短暂闪动、占位高度变化或旧数据残留的问题。
- 修复数据页全屏时右侧指标卡与左侧趋势图高度不齐、热力图过空、纵轴刻度过密的问题。
- 修复首页、历史页和数据页部分图表在不同窗口尺寸下文字过小、间距不稳或内容不居中的问题。

### Removed

- 暂无。

### Internal

- 将数据页趋势与热力图读模型收口到 `features/data`，并补齐数据读模型测试和 UI smoke 验证。
- 增强架构边界、bundle budget、发布脚本和发布校验，发布准备时会更早发现版本、changelog 与边界问题。

## [0.4.3] - 2026-04-30

Release: 统一主窗口为 Quiet Pro 自定义标题栏，并修复窗口边角和默认高度体验。
App note: 改进主窗口标题栏与边角显示。
### Changed

- 主窗口改用 Quiet Pro 自定义标题栏，窗口控制按钮与应用标识保持在同一套桌面外壳中。
- 默认窗口高度补偿标题栏占用空间，打开后的主内容区尺寸更接近上一版安装体验。
- Quiet Pro 图标按钮、内联操作和重置操作统一使用克制 tooltip 与更稳定的悬停反馈。
### Fixed

- 修复自定义标题栏启用后窗口边角可能出现多层尖角、底色不一致或最大化圆角残留的问题。
- 修复标题栏左侧显示通用时钟图标而不是应用图标的问题。
### Internal

- 新增前端窗口控制 gateway，并补齐 Tauri 主窗口控制 capability，保持最小化、最大化、拖拽和关闭行为走统一边界。

## [0.4.2] - 2026-04-29

Release: 修复侧边挂件的拖拽、悬停和最小化恢复问题，让挂件位置与状态更稳定。
App note: 修复侧边挂件拖拽与悬停稳定性。
### Added

- 暂无。
### Changed

- 侧边挂件调整为状态圆与胶囊操作区两段式展示，收起、悬停和展开状态更清晰。
- 收起状态支持短按展开、长按拖拽，展开后仅响应挂件按钮操作。
### Fixed

- 修复挂件拖拽松手后吸边、半圆收回和首次悬停状态可能不同步的问题。
- 修复主窗口最小化后挂件可能以悬停态出现、跑到错误位置或留下不可点击残影的问题。
- 修复挂件展开时操作区或状态圆被裁切、错位和闪入闪出的问题。
### Removed

- 暂无。
### Internal

- 收紧主窗口与挂件窗口生命周期、运行时状态和持久化边界，并补齐交互回归测试。

## [0.4.1] - 2026-04-25

Release: 修复设置与应用映射保存的数据库写入稳定性，并让音频参与状态刷新更及时。
App note: 修复保存稳定性，并改进音频追踪刷新。
### Added

- 暂无。
### Changed

- 音频、会议和浏览器媒体参与状态现在会在窗口未切换时及时刷新主界面、挂件和相关统计，减少状态滞后。
- 持续参与判断统一为音频信号口径，浏览器音频活动可纳入保护，短暂信号抖动使用更一致的宽限窗口。
### Fixed

- 修复应用映射、分类颜色和自定义分类批量保存时可能遇到 SQLite 连接锁定或半保存的问题。
- 修复设置保存和数据库写入在临时锁定或连接池关闭后缺少恢复重试的问题。
- 修复暂停/恢复追踪入口调用错误命令名导致按钮可能失效的问题。
### Removed

- 暂无。
### Internal

- 收紧 raw 协议字段与前端业务模型边界，新增命名边界检查，并把 IPC / SQLite raw DTO 映射留在 platform 或明确 read model 边界。

## [0.4.0] - 2026-04-21

Release: 新增最小化侧边挂件，并改进更新安装后的恢复体验与保存可靠性。
App note: 新增最小化挂件，并改进更新重启后的恢复体验。
### Added

- 新增“最小化到挂件”模式：主窗口最小化后可显示吸附在屏幕左右侧的侧边挂件，并记住上次停靠侧与垂直位置。
- 新增挂件状态展示与快捷操作，可直接查看当前追踪状态、恢复主界面，以及在挂件中暂停或恢复追踪。
### Changed

- “启动时最小化”现在会遵守当前最小化行为；当最小化方式设为挂件时，自启动后会直接进入挂件，而不是沿用旧的托盘式收起逻辑。
- 最小化行为设置正式收敛为“任务栏 / 挂件”，关闭到托盘仍保持独立语义，不再与最小化行为混用。
### Fixed

- 修复更新安装后应用重启时不能稳定恢复主界面与上次所在页面的问题，减少更新完成后的断点感。
- 修复更新下载尚未返回字节进度时，进度条仍被当作确定进度展示的问题，改为明确的不确定进度反馈。
- 修复分类映射和设置页在多项保存中途失败时可能出现部分生效的问题，避免留下半保存状态。
### Removed

- 暂无。
### Internal

- 继续收口 AppShell、挂件窗口和页面状态编排的 owner，补齐挂件交互、设置交互和分类映射交互的自动化测试。
- 为持久化批量写入补上事务与串行写入语义，并为读模型和启动链路补齐可复用 benchmark 与默认质量门槛。

## [0.3.3] - 2026-04-20

Release: 改进视频与会议场景的持续参与判定，减少浏览器音频误记，并提升短暂信号波动时的追踪稳定性。
App note: 改进视频/会议追踪稳定性，减少误记。
### Added

- 暂无。
### Changed

- 调整视频与会议场景的持续参与策略，在短暂信号抖动时增加更稳妥的宽限与防抖处理，同时按场景区分不同保护强度。
- 收紧浏览器类媒体判定口径，只有明确的视频播放信号才会进入视频类持续参与保护，减少普通音频页面被当作视频追踪的情况。
### Fixed

- 修复视频仍在播放但媒体信号短暂波动时过早掉出持续参与的问题，降低会议和长视频场景的漏记概率。
- 修复浏览器仅有音频会话时被过宽识别为视频持续参与的问题，减少误记和异常延长。
- 修复 tracking 运行时主文件职责过度集中的问题，将持续参与状态机与 session 超时封口规则拆为独立模块，降低后续修改时的回归风险。
### Removed

- 暂无。
### Internal

- 将 settings 持久化与运行时读取能力收回真实 owner，并补齐对应状态层测试与 Rust 自动化校验，统一 release 校验口径。

## [0.3.2] - 2026-04-19

Release: 收起重复更新进度展示，修正下载前的进度反馈，并补齐默认验证门槛与架构收口。
App note: 修正更新进度展示，并补齐默认验证门槛。
### Added

- 新增面向 PR 的默认校验 workflow，自动执行前端质量门槛和 Rust `cargo check`。
### Changed

- 应用映射页和设置页将页面状态编排收回到各自 feature hook，页面组件回到以组合和渲染为主的壳层。
- 应用分类的稳定映射、归一化和分类色 owner 收口到 `shared/classification/*`，供 Dashboard、History、AppShell 和 Classification 统一复用。
### Fixed

- 修复更新弹窗打开时，设置页仍重复显示下载进度条的问题。
- 修复更新下载刚开始但尚未获得字节进度时，进度条被错误渲染为满蓝条且文案反馈不清晰的问题。
- 修复默认前端验证门槛未覆盖更新视图模型测试，以及 Node `strip-types` 测试链路下分类共享模块导入不一致导致的回归风险。
### Removed

- 移除 `shared/lib/appClassificationFacade.ts` 和 `shared/lib/historyReadModelService.ts` 这类 `shared -> features` 的历史兼容壳。
### Internal

- 将 `npm run check` 扩展为 `tracking lifecycle + replay + update view model + build`，并同步回写长期文档与发布校验口径。
## [0.3.1] - 2026-04-19

Release: 修复托盘退出后无法重新打开，并隔离开发版与正式版数据。

App note: 修复托盘退出重开问题，并隔离开发版与正式版数据。

### Added

- 暂无。

### Changed

- 暂无。

### Fixed

- 修复在启用托盘驻留的正式版中，通过托盘菜单“退出应用”后窗口关闭仍会被“关闭到托盘”逻辑拦截，导致进程未真正退出、再次启动无法重新打开的问题。
- 修复本地开发版、本地工作区构建产物与安装后的正式版共用应用上下文的问题，避免相互影响数据库、备份目录与 WebView 本地数据。

### Removed

- 暂无。

### Internal

- 为本地工作区运行的 Tauri 二进制补充独立 `local` 配置，并将版本同步脚本与 GitHub Actions 发布流程扩展到新的配置文件。

## [0.3.0] - 2026-04-19

Release: 改进时间连续性统计，并把应用内更新失败时的错误提示和手动下载兜底做得更清楚。
App note: 改进时间连续性统计，并优化更新失败时的手动下载兜底。
### Added

- 为更新面板和更新弹窗补充更明确的下载进度展示，以及更新失败后的手动下载入口。

### Changed

- 调整时间连续性与有效时长的编译规则，让 History、Dashboard 和相关统计在短暂切换、返回与持续参与场景下更一致。
- 调整应用内更新体验，让检查、下载、安装三个阶段的状态、文案和下一步动作更明确。

### Fixed

- 修复自动更新失败时难以判断是“无法检查更新”还是“无法下载安装包”的问题，并补上对应的手动下载路径。
- 修复更新对话框与设置页更新面板在失败状态下文案不一致、缺少明确动作入口的问题。
- 改善 tracking 主链在连续参与、启动收口和运行时刷新场景下的稳定性，减少有效时长与可见时间线不一致的情况。

### Removed

- 暂无。

### Internal

- 继续收口 tracking 相关的 Rust 边界，补充 `active_session`、`continuity` 等更明确的运行时模块，并把 Windows 媒体与音频能力从更混杂的位置拆分出来。
- 继续按前端 `app / features / shared / platform` 与 Rust `app / commands / platform / engine / domain / data` 的长期方向推进 owner-first 收口。
- 为 tracking 连续性、运行时刷新、有效时长编译与更新视图模型补充回归测试，提升主链行为调整后的验证覆盖。
- 同步整理发布工作流默认值、版本同步脚本、工程质量文档与本轮执行计划归档，保持发布、验证与长期规则的一致性。
## [0.2.3] - 2026-04-15

Release: 修复开机自动检测更新、重复启动托盘图标，并改善四页首次进入的加载与启动稳定性。
App note: 修复自动检测更新、重复启动托盘和首进加载。
### Added

- 暂无。
### Changed

- 应用启动后会预热首页、历史、设置和应用页缓存，首次进入时优先回显缓存，再在后台静默刷新。
- 更新流程改为更清晰的两段式体验，下载完成后停留在“已下载”状态，再由用户确认安装。
### Fixed

- 修复开机后静默自动检测更新容易因初始化时序或网络未就绪而漏检的问题，并改为仅在成功检查后记录当天已检查。
- 修复正式版已在运行时，再次通过快捷方式或直接双击 `exe` 启动会生成多个托盘图标的问题。
- 改善启动与开机自启场景下的初始化稳定性，避免后台任务等待 SQLite 连接池过久导致启动异常。
### Removed

- 暂无。
### Internal

- 新增按应用标识隔离的单实例约束，保持正式版与开发版各自单实例且可并存运行。
- 将 Dashboard、History、Settings 和 App Mapping 的首屏缓存收口到各自 feature/service 边界，由壳层统一触发启动预热。
## [0.2.2] - 2026-04-13

Release: 改善页面切换稳定性，并过滤 `openwith.exe` 这类系统噪音记录。

App note: 改善切页动效，并过滤系统噪音记录。

### Added

- 暂无。

### Changed

- 收紧主页面切换时的入场方式，减少切页时的二段位移感。

### Fixed

- 修复 `openwith.exe` 被当作普通应用进入追踪与分类主路径的问题。

### Removed

- 暂无。

### Internal

- 为系统噪音进程过滤补充 `openwith.exe` 的 runtime 单测，并补齐默认系统映射兜底。

## [0.2.1] - 2026-04-13

Release: 改善共享弹窗、提示和颜色浮层的出现稳定性，并收紧侧边栏更新入口的尺寸与交互反馈。

App note: 改善弹窗与提示动效，并优化更新入口样式。

### Added

- 暂无。

### Changed

- 收紧侧边栏“更新”入口的尺寸、字号、居中对齐与悬停反馈，降低对主导航的视觉干扰。

### Fixed

- 修复多类共享弹窗与提示出现时的二段感，避免确认弹窗和保存后提示看起来像“弹两遍”或轻微位移。
- 修复颜色选择浮层打开后再次定位造成的轻微挪动问题，提升出现时的稳定性。

### Removed

- 暂无。

### Internal

- 将共享对话框与提示统一收口到更稳定的 portal / 入场实现，减少受页面局部布局影响的情况。

## [0.2.0] - 2026-04-13

Release: 新增应用内更新检查与静默更新提示，并将挂机判定和时间流合并设置拆成独立规则。

App note: 新增应用内更新检查，并拆分挂机与时间流合并设置。

### Added

- 新增设置页“关于”区块中的更新状态、检查更新入口和发现新版本后的确认弹窗。
- 新增启动后每日一次的静默更新检查；检查失败或没有新版本时不打扰用户。
- 新增侧边栏低干扰更新入口，仅在发现可用更新或已下载更新时显示。

### Changed

- 将“自动挂机判定”和“时间流合并窗口”拆成两个独立设置，分别控制无操作截断和切回同一应用后的时间流合并。
- 时间流合并窗口最大值调整为 5 分钟。
- 未保存设置时切换页面的确认操作改为“保存”，支持保存后继续切换。

### Fixed

- 修正检查更新按钮直接弹出状态弹窗的问题，改为在设置页内展示检查状态，仅在确实发现更新时显示确认弹窗。
- 改善更新弹窗文案与按钮位置，使“稍后 / 立即更新”更符合一次明确确认。

### Internal

- 接入 Tauri updater 底层能力，并补齐 Rust command、runtime state、前端 gateway、hook 和更新视图模型测试。
- 新增 GitHub Actions 自动发布流程，支持输入版本号后自动同步版本、打 tag、构建安装包、创建 GitHub Release 并生成 `latest.json`。
- 新增 Tauri updater signing key，并将公钥写入 Tauri 配置；私钥保存在本地 `.secrets/tauri/` 并通过 GitHub Secrets 提供给 Actions。
- 将 `CHANGELOG.md` 调整为 Release 文案唯一来源，新增 `Release:` 与 `App note:` 字段供 GitHub Release 和应用内更新弹窗复用。

## [0.1.0] - 2026-04-12

Release: 初始发布，支持自动记录前台应用使用时间，并提供今日总览、历史视图和应用映射工作台。

App note: 初始发布，新增时间追踪、今日总览和历史视图。

### Added

- 初步完成本地优先的 Windows 桌面时间追踪工作流，支持自动前台应用追踪、今日概览、历史视图与应用分类管理。
- 新增应用映射工作台，支持应用重命名、分类覆盖、颜色覆盖、统计开关、标题记录开关、恢复默认与历史删除。
- 新增设置页显式保存 / 取消流程，补齐应用内切页未保存提示。
- 新增本地备份导出与恢复能力，以及历史保留期清理能力。

### Changed

- 统一到 Quiet Pro 界面体系，并继续收口前后端架构边界。
- 应用映射与设置页改为更稳定的显式提交流程，减少自动持久化带来的误操作。

### Fixed

- 修复多处 App Mapping 编辑、保存、未保存提示与局部刷新问题，避免截图软件或实时 tracking 刷新误触发整页重载。
- 修复分类控制、颜色选择器、行内控件和 Quiet Pro 收口过程中的多处 UI 对齐、遮挡、编码与交互问题。
- 改善 AFK、锁屏、睡眠边界以及 runtime 健康链路下的会话稳定性与统计可信度。
- 修复首页与历史页在冷启动、重装后偶发未及时应用最新应用映射的问题，确保自定义名称、分类与颜色覆盖能够稳定生效。
- 修复首页统计中偶发回退到旧应用名或落入“未分类”的情况，统一页面加载时的分类映射刷新链路。

### Internal

- 首次建立正式 GitHub Release 基线，并同步引入长期版本、changelog 与发布规范。
- 建立长期架构目标文档与 Quiet Pro 规范文档，后续重构和 UI 扩展已有稳定依据。
- 前端主路径已统一收口到 Quiet Pro 组件体系，包含对话框、下拉、开关、颜色入口、分段筛选、行内轻操作、图表 tooltip 与 toast。
- 前端边界进一步收紧到 `app / features / shared / lib` 的目标方向，多个 legacy service 与历史壳层已退场。
- Rust 侧继续推进 `app / engine / data / domain` 分层，tracking runtime、settings repository、sqlite pool 等边界已明显收口。
- 为版本发布新增长期版本与 GitHub Release 规范，后续版本管理不再依赖一次性说明。
- 调整前端读模型加载边界，将分类运行时刷新编排收回 `app/services`，保持 `shared` 层聚焦稳定共享只读能力。
