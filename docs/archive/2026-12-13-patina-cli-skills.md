# Patina CLI 技能入口

2026-12-13 · `codex/cli` · 基线 `9ab676cb` 加工作树改动

## 已完成

- [x] [设置页](../../apps/patina-ui/src/features/settings/services.rs)的「命令行接口」位于网页同步与远程推送之间。打开开关后显示 Agent Skills，关闭后收起。沿用设置页的保存和取消操作。
- [x] [查看技能](../../apps/patina-ui/src/features/settings/services/skills.rs)在浏览器打开主仓库的 `skills/patina-cli/`。「复制安装命令」只写入剪贴板，读回一致才显示「已复制」。失败时显示「复制失败」。两种反馈都在原按钮内短暂显示。
- [x] 现有「使用说明」默认显示通过助手或手动安装的方法。切换到「命令安装」可分别复制安装和更新命令。[安装与更新助手技能](../cli.md#安装与更新助手技能)记录了两种方式。说明文案后续再优化。
- [x] [官方技能](../../skills/patina-cli/SKILL.md)继续在主仓库维护。[Windows 安装脚本](../../packaging/windows/patina.nsi)仍包含命令行客户端 `patina.com`，没有加入技能或 Node.js。
- [x] 补充 [GPUI 用例](../../apps/patina-ui/src/windows/main/tests/mod.rs)和 [Windows 原生用例](../../apps/patina/tests/pages/services.rs)。覆盖设置行显隐、入口顺序、复制内容、链接、安装方式切换和取消草稿。

## 本地验证

- [x] 使用本机缓存的 `skills` 1.5.23，从工作树根目录列出技能，仅发现 `patina-cli`。安装和更新命令已移除全局参数。使用临时仓库作为本地来源，在隔离项目里以非交互复制模式复测，技能安装到项目目录，未写入用户技能目录。逐字节比对 `SKILL.md` 与 `agents/openai.yaml`，结果一致。临时目录已清理。
- [x] 静态核对简体中文、英语、俄语和西班牙语的键、生成映射和审阅指纹。修正俄语与西班牙语保存失败提示互换的问题。
- [x] 本次改动涉及的五个窗口、控件与测试 Rust 文件通过 `rustfmt` 检查。离线工作区元数据和 `git diff --check` 通过。另查新增文件的 UTF-8、空白和本次三份文档的本地链接与锚点。

## 交付前复核

本次没有构建或运行原生窗口。根据[本机验证范围](../quality.md#验证范围)，未运行 `cargo xtask`、无头聚合测试或被隔离的窗口测试。[Verify](../../.github/workflows/verify.yml) 尚未触发，后续核对编译、GPUI 和 `services::settings_services` 实际结果。维护者在 Windows 桌面复查剪贴板正常与占用状态、键盘焦点和长译文，并在可运行仓库工具的环境复核归档差量。

公开入口以 `main` 分支为准。合入并发布仓库内容后，维护者再从「查看技能」核对远端目录，在干净环境验证安装及更新命令。离线验证仅覆盖本地来源。
