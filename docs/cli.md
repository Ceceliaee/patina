# Patina 命令行接口

在 Patina 开启命令行接口后，可以让助手分析时间、整理分类，在对话中审阅方案、提出修改并确认保存。熟悉终端的用户也可以直接运行命令。

## 开启与关闭

1. 命令行客户端随 Windows 版 Patina 一起安装。在「设置 → 服务」打开第二项「命令行接口」并保存，无需配置端口或 Token。
2. 让 Patina 在后台运行。在新开的 PowerShell 窗口中先检查命令指向的客户端。

```powershell
where.exe patina
Get-Command patina -All
```

检查路径是否指向同一安装目录的 `patina.com`。有重名或别名时，在安装目录用 `.\patina.com` 调用。打开桌面窗口仍用 `patina.exe`。

连接前核对目标资料。客户端[依次选用](../apps/patina-cli/src/client.rs) `--profile-parent`、`PATINA_PROFILE_PARENT`、旧变量 `PATINA_GPUI_PROFILE_PARENT`，都未指定才[查找默认资料](../crates/cli-protocol/src/profile.rs)。连接成功也可能连到了测试资料。要用默认资料，省略参数并让本次客户端进程不继承这两个变量。自定义资料则每次都传同一个绝对路径，指向 `Patina` 资料文件夹的上一级。连接失败不会启动采集或创建资料。

确认上述路径和默认资料后再运行以下命令。前两条只读取客户端信息，最后一条连接桌面端并显示追踪是否暂停。使用自定义资料时，在最后一条命令中加上 `--profile-parent` 和已确认的父目录。

```powershell
patina help
patina version --json
patina tracking status
```

**访问范围**包括同一 Windows 用户下可以连接本机管道的程序。它们能查询活动和标题、导出文件、调整分类、暂停和恢复追踪。外部助手执行命令时会收到输出。向它提供标题或网址前，先确认这些信息适合共享。关闭开关并保存后，旧终端和直接调用程序都不能再访问这份资料。已经导出的文件和助手收到的内容由各自的保存方管理。

### 连接开发版

用[开发启动器](../CONTRIBUTING.md#34-安装依赖)启动 Patina，在开发版里打开「命令行接口」并保存。另开终端，在同一工作树内把示例中的 `patina` 换成 `cargo xtask cli`。

```text
cargo xtask cli tracking status
```

[开发入口](../tools/xtask/src/dev/cli.rs)自动选用当前预览的客户端和资料目录，不能指定 `--profile-parent`。热更新构建失败时沿用上一版。没有预览或同时运行多个预览时，命令会报错，不会转连安装版。

命令会原样转发标准输入。在 Windows PowerShell 5.1 中，含中文的分类方案请保存为 UTF-8 文件，用 `--file` 传入。

## 安装与更新助手技能

「设置 → 服务 → 命令行接口」提供适用于协议 1 的 [patina-cli 技能](../skills/patina-cli/SKILL.md)。安装整个目录后，助手可按需查阅[用时分析与导出](../skills/patina-cli/references/reports.md)和[分类审阅与保存](../skills/patina-cli/references/classification.md)。分类复核由客户端提供，技能无需额外脚本。

### 通过 GitHub 安装

「查看技能」打开仓库目录。「复制给助手」只复制提示，发送后才会请支持本机命令的助手检查安装、更新并测试连接。手动安装可将解压后的 `skills/patina-cli` 目录复制到助手的技能目录，无需 Node.js。更新前核对本地修改。

### 使用安装命令

已安装 Node.js 且能联网时，在「命令行接口」旁打开「使用说明」，向下滚动到「常用终端命令」。点击对应命令右侧的复制按钮，在终端运行或发给助手执行。如果安装工具询问安装范围，可按需选择当前项目或当前用户。

```powershell
npx skills add Ceceliaee/patina --skill patina-cli
```

通过这条命令安装的技能可单独更新。

```powershell
npx skills update patina-cli
```

## 在对话中整理分类和查看周报

可从使用说明第三步复制示例。整理分类时说明是否包含已有归属，要求先列出原分类、目标、新分类与冲突，确认后再保存。桌面端无法验证对话中的同意。脚本和有访问权的本机程序能直接提交。

保存后历史报表按新归属计算。浏览器使用 30 分钟，其中 20 分钟关联到开发网站，剩下 10 分钟沿用浏览器分类。浏览器的应用用时仍是 30 分钟。比较周报时不要把网站时长再加到应用总时长中。

## 在终端查询和导出

```powershell
patina activity summary --range last-week --by category --interval day --json
patina activity timeline --date yesterday --from 09:00 --to 12:00
patina export --help
```

- 日期范围按本机日历计算，例如 `2025-03-01..2025-03-07` 包含首尾两天。时间线和标题明细的起止时间以毫秒计，结束时刻不计入时长。时段和范围参数见 `patina activity summary --help`。
- 总量按完整查询范围计算。每日值按 `days_ms` 顺序排列。网站时间与浏览器时间有重叠。普通搜索匹配可见名称，标题须用 `titles` 显式读取。分类清单的 ID 含类型前缀，活动查询用活动结果中的 ID。
- 导出时在资料目录之外指定本机盘符上的新文件。默认包含应用名和域名，[字段清单](../crates/activity-model/src/views/storage.rs)中的窗口标题、页面标题和完整网址需主动选择。导出保留与所选日期重叠的原始记录，跨日记录的时长可能超出日期范围。文件格式由 `--format` 决定。
- CSV 与 Markdown 对正在录制的记录只导出已确认的时段。应用截止于最后一次成功采样，网页和匿名活动截止于最后一次有效观察。回执中的 `rows` 为实际导出行数，`excluded` 为缺少有效时段而略过的候选记录数。Markdown 摘要只计算选定范围内的时段，重叠部分计一次。
- 命令行默认 CSV 用于分析，缺少回导应用记录所需的 `exe_name` 或 `source_key`。跨设备回导可使用桌面端的默认 CSV 字段。分享前核对标题和网址是否适合提供给接收方。

## 预览和保存分类

```text
patina classify categories --json
patina classify list --kind app --json
patina classify list --scope all --kind website --json
```

默认只列出「其他」中的可见主应用和网站。按 `patina classify preview --help` 的示例，用清单中的 `profile`、`id`、`from` 和 `revision` 制作 UTF-8 方案。每项用 `to` 指定分类 ID 或用 `create` 提供新名称。省略 `--file` 或使用 `--file -` 时读取标准输入。

在私有目录保存方案 `plan.json`。运行以下命令，将成功预览的原始标准输出以 UTF-8 保存为 `shown.json`，保留完整 JSON 和字段顺序。

```text
patina classify preview --file plan.json --json
```

逐项审阅对象、原分类、目标和新增分类，排除已匹配项和冲突。可以停在这里。任何修改都需重新预览并展示。

明确批准后，用 `patina classify categories --json` 复核资料和相关分类名，特别是预览中只显示 ID 的原分类。若 `patina classify preview --help` 列出了 `--reviewed`，用以下命令重新预览并[核对原始回执](../apps/patina-cli/src/review.rs)。保留原文件，不要用本次输出覆盖它。

```text
patina classify preview --file plan.json --reviewed shown.json --json
```

这一步只读。输入摘要相同也可能遇到分类改名。仅当旧版客户端没有该选项时，才用普通预览重复检查，要求两次成功回执完全一致、所有待改对象各出现一次、状态均为 `pending` 且无冲突。复核失败或发现差异时停止，重新审阅。

通过后，将 `DIGEST` 替换为最新回执的 `data.preview`，用同一份方案提交一次。

```text
patina classify apply --file plan.json --preview DIGEST --json
```

保存退出码和提交响应。再次预览与提交之间仍可能发生并发修改。用 `patina classify list --scope all --json` 和 `patina classify categories --json` 核对同一资料中的归属与分类名。结束后清理本次创建的临时方案和回执。

每批最多 1,000 项。多批要创建同名分类时，先提交并核实第一批，再准备下一批。若提前预览了两批，第一批创建分类后，第二批的 `new_categories` 会改变，输入摘要相同也通不过旧回执复核。保留已确认的写入，刷新分类和对象版本，用核实过的分类 ID 填 `to`，只对余项重新预览和审阅。选择有变化时重新确认，不能跳过复核或重放前一批。

## 处理命令结果

使用 `--json` 时，从标准输出解析[协议回执](../crates/cli-protocol/src/lib.rs)，标准错误仅作提示。用 `next_offset` 继续翻页，直到它为 `null`。各页独立查询，期间数据变化应重新获取。

退出码见[协议定义](../crates/cli-protocol/src/lib.rs)，处理建议见[客户端提示](../apps/patina-cli/src/output.rs)。写入后遇到以下情况，先核对结果，不要整批重试。

- 退出 5 可能已有部分写入。按 `applied`、`already` 和各项冲突分别核对。`pending` 只表示预览。
- 退出 6 表示结果未知。先查实际归属、追踪状态或输出文件，不能据此宣布成功或失败。
- 退出 8 也可能是桌面端已完成、客户端[写标准输出失败](../apps/patina-cli/src/output.rs)。回执缺失或不完整时，即使收到退出码，也要在同一资料中核对写入。文件存在不能证明导出完整。
