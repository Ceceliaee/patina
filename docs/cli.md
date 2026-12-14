# Patina 命令行接口

在 Patina 开启命令行接口后，可以让助手分析时间、整理分类，在对话中审阅方案、提出修改并确认保存。熟悉终端的用户也可以直接运行命令。

## 开启与关闭

1. 命令行客户端随 Windows 版 Patina 一起安装。在「设置 → 服务」打开第二项「命令行接口」并保存，无需配置端口或 Token。
2. 让 Patina 在后台运行。要检查连接，可在新开的 PowerShell 窗口中输入以下命令。最后一条会显示追踪是否暂停。

```powershell
where.exe patina
patina help
patina version --json
patina tracking status
```

首个命中路径应为安装目录中的 `patina.com`。CMD 会优先查找当前目录中的同名文件，其他目录的客户端无法连接这份安装。若有重名或命令被 PowerShell 别名遮蔽，用 `Get-Command patina -All` 核实，在安装目录内用 `.\patina.com` 替代下文的 `patina`。快捷方式和窗口启动参数继续使用 `patina.exe`。

默认连接同一安装的默认资料。桌面使用自定义资料时，每次都带上相同的 `--profile-parent`，所选目录是 `Patina` 资料文件夹的上一级。命令也会读取 `PATINA_PROFILE_PARENT` 和旧版的 `PATINA_GPUI_PROFILE_PARENT`。客户端连接失败时不会启动采集或创建资料。

**访问范围**包括同一 Windows 用户下可以连接本机管道的程序。它们能查询活动和标题、导出文件、调整分类、暂停和恢复追踪。外部助手执行命令时会收到输出。向它提供标题或网址前，先确认这些信息适合共享。关闭开关并保存后，旧终端和直接调用程序都不能再访问这份资料。已经导出的文件和助手收到的内容由各自的保存方管理。

### 连接开发版

用[开发启动器](../CONTRIBUTING.md#34-安装依赖)启动 Patina，在开发版里打开「命令行接口」并保存。另开 PowerShell，在仓库根目录运行以下命令。

```powershell
.\patina tracking status
```

启动器一起构建桌面程序和命令行客户端。修改任一端的代码后，[开发入口](../patina.ps1)会在下次调用时找到当前运行的版本，沿用它的资料目录。构建失败时仍可使用上一版。若同一仓库有多个开发实例，请先保留要连接的那一个。

要在当前 PowerShell 窗口的任意目录直接使用 `patina`，从仓库根目录设置临时别名。关闭窗口后别名失效，用户 PATH 保持原样。

```powershell
Set-Alias patina (Resolve-Path .\patina.ps1).Path
patina tracking status
```

## 安装与更新助手技能

打开「命令行接口」后，下方会显示「Agent Skills」。官方技能从 [Patina 主仓库](../skills/patina-cli/)单独获取，不随桌面程序安装或更新。助手需要支持 Agent Skills 并能在本机运行命令。当前技能适用于 `patina version --json` 返回 `protocol` 为 1 的客户端。

### 通过 GitHub 安装

在「使用说明」第二步或「Agent Skills」一行点击「复制给助手」，将提示词粘贴到助手对话中并发送。提示词包含技能地址，请助手先检查本机是否已有 `patina-cli`，按需安装或更新，再验证能否连接 Patina。直接从 GitHub 下载技能无需 Node.js。

「查看技能」在浏览器中打开同一个 GitHub 目录。两个按钮都不会自动安装技能或向助手发送消息。

手动安装时，下载并解压仓库，将 `skills/patina-cli` 整个文件夹复制到助手的技能目录。更新时先核对版本和本地修改，再用新版替换该文件夹。以 Codex 为例，首次安装可从仓库根目录在 PowerShell 中执行以下命令。

```powershell
$dest = Join-Path $HOME '.agents/skills/patina-cli'
if (Test-Path -LiteralPath $dest) { throw 'patina-cli already exists' }
New-Item -ItemType Directory -Path $dest | Out-Null
Copy-Item -Path ./skills/patina-cli/* -Destination $dest -Recurse
```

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

在「使用说明」第三步，点击示例右侧的复制按钮，将内容粘贴到当前对话中并发送。

- 整理分类时，可以说「帮我整理应用和网站分类，先给我看方案，等我确认再保存。」希望调整已有归属时明确说「包含已经分过的，全部重新分类」。
- 查看周报时，可以说「帮我写份周报，列出上周用时最多的应用和网站，看看和前一周相比有哪些变化。」
- 回顾更长时间时，可以说「帮我比较上个月和再前一个月各分类的用时，看看哪些变化最大」，或「按月回顾我去年的用时，找出变化最明显的几个应用」。

整理分类时，助手会列出对象、原分类、目标分类、新分类和冲突。「把编辑器调到开发，再给我看」会得到一份新预览。「就按这份保存」或「把编辑器调到开发后直接保存」允许提交相应方案。取消时没有分类写入。确认只在对话中进行。脚本和本机程序拥有直接提交能力，后台无法判断你是否在对话中表示同意。

保存后历史报表按新归属计算。浏览器使用 30 分钟，其中有 20 分钟能关联到开发网站，剩下 10 分钟沿用浏览器分类。浏览器的应用用时仍是 30 分钟。

## 在终端查询和导出

```powershell
patina activity summary --range last-week --by category --interval day --json
patina activity summary --range yesterday --by website --limit 10
patina activity timeline --date yesterday --from 09:00 --to 12:00
patina activity current
patina activity search --range this-month --query Chrome
patina activity titles --range yesterday --app chrome.exe
patina activity titles --range yesterday --app chrome.exe --title '工程进度'
patina export --range last-week --format csv --fields start_time,duration_ms,app_name --output (Join-Path $HOME 'patina-week.csv')
```

- 范围按本机日历计算，也接受 `2025-03-01..2025-03-07` 这样的闭区间，最多 366 天。单日时间线和标题明细用毫秒时间戳表示起止，结束时刻不计入时长。`--period morning` 和 `--period afternoon` 分别取每天 6 至 12 时和 12 至 18 时。用 `--help` 查看其余参数。
- 总量按完整查询范围计算。每日值按 `days_ms` 顺序排列。网站时间与浏览器时间有重叠。普通搜索匹配可见名称，标题须用 `titles` 显式读取。分类清单的 ID 含类型前缀，活动查询用活动结果中的 ID。
- 导出可选 `csv`、`markdown`、`parquet`、`sqlite`。请在资料目录之外指定本机盘符上的新文件。默认包含记录类型、分类、起止时间、时长、应用名和域名。[字段清单](../crates/activity-model/src/views/storage.rs)中的 `window_title`、`page_title`、`url` 等需主动选择。导出保留与所选日期重叠的原始记录，跨日记录的时长可能超出日期范围。`--json` 只改变命令回执。
- `patina tracking pause` 会停止计时，`patina tracking resume` 从恢复时刻继续。两者均可用 `patina tracking status` 复查。

## 用脚本预览和保存

```powershell
patina classify categories --json
patina classify list --kind app --json
patina classify list --scope all --kind website --json
```

默认只列出「其他」中的可见主应用和网站。把清单中实际的 `profile`、`id`、`from` 和 `revision` 复制到 UTF-8 文件 `plan.json`。每项填一个目标，用 `to` 指定已有分类 ID，或用 `create` 指定要创建的名称。每批最多 1,000 项。

```json
{
  "profile": "PROFILE",
  "changes": [
    {"id": "app:editor.exe", "from": "other", "revision": "REV", "to": "development"},
    {"id": "app:reader.exe", "from": "other", "revision": "REV2", "create": "研读"}
  ]
}
```

```powershell
$preview = patina classify preview --file plan.json --json | ConvertFrom-Json
$preview.data.items | Format-Table name, from, target_name, status
```

此时可直接停止。检查原分类和目标，存在冲突时先更新清单。改动任何一项都需要重新预览。确认后在同一 PowerShell 中运行以下命令。省略 `--file` 时，两条命令都从标准输入读取相同格式的 JSON。

```powershell
if ($preview.error -or !$preview.data.preview) { throw 'Review the plan again' }
patina classify apply --file plan.json --preview $preview.data.preview --json
patina classify list --scope all --json
```

`pending` 表示预览中的变更，`applied` 表示已提交，`already` 表示已经符合。对象消失或不再可见时返回 `missing`，对象改变时返回 `changed`，目标失效或重名时返回 `category_conflict`。只为有效分配创建新分类。等待确认期间新出现的对象保持原状。

## 脚本如何处理结果

业务命令加 `--json` 后，标准输出为一份 UTF-8 JSON，含 `protocol`、`error` 与 `data`。标准错误另给提示。列表返回 `items`、`count` 和 `next_offset` 时，按后者传入 `--offset`，直到值为 `null`。默认每页 100 行，最多 1,000 行。各页独立查询，数据在翻页时变化应重新获取。

| 退出码 | 含义与处理 |
| --- | --- |
| 0 | 成功，空列表也是有效结果 |
| 2 | 参数或方案无效，查看子命令的 `--help` |
| 3 | 后台不可用，检查安装目录、服务开关和资料选择 |
| 4 | 协议不兼容，同时更新桌面和命令行程序 |
| 5 | 分类有冲突或文件已存在。先读逐项结果，其他有效项目可能已经保存 |
| 6 | 写入回包丢失或超时。先查状态、全量分类清单或输出文件，再决定是否重试 |
| 7 | 后台繁忙，稍后重试 |
| 8 | 操作失败，核对日期、目录权限和磁盘空间 |
| 9 | 输入或结果过大，缩小批次或查询范围 |
