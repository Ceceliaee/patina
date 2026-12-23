# 文档治理

## 知识的归属

设计时指出哪些人的选择或操作会变，方案和评审不改写现行承诺。实现者从下表找到对应说明，再从读者入口检查各语言版本的前提、操作和失败结果。即使需求没提文档，也在同一次改动中修正受影响的说明，合并重复步骤。修复回归先查偏差原因，保留正确承诺并[验证修复](quality.md#修复与回归证据)。

直接交付前由实现者沿入口试走改动场景。评审者从同一场景反查实现、说明和验证结果，把缺少的证据与已确认的错误分开。外部贡献还要满足[准入条件](../CONTRIBUTING.md#33-pull-request-intake-gate)。

[回归修复已复核，仍待首个实际功能改动](working/verification.md#下一次功能与修复)。完成后移除此提示。

| 读者要找什么 | 权威出处 |
| --- | --- |
| 产品定义、隐私与数据控制、提案准入及优先级 | [产品与优先级](product.md) |
| 进程、数据流、依赖、职责与代码落点 | [系统架构](architecture.md) |
| 工程风险、验证证据、评审和工程表述 | [工程质量与修复](quality.md) |
| Quiet Pro 布局、组件、键盘、焦点与交互状态 | [界面设计](ui.md) |
| 文案资源、译者交接、语言回退 | [本地化](localization.md) |
| 版本选择、兼容窗口、签名、发布与恢复 | [版本与发布](release.md) |
| 插件安装、更新和权限，账户订单与退款 | [中文市场指南](../plugins/README.zh-CN.md) · [English](../plugins/README.md) · [账户服务](../services/plugin-api/README.md) |
| 配置远程推送、对接接收端及部署示例 | [开启与排错](examples/remote-status-bridge.md) · [协议](examples/remote-status-protocol.md) · [示例接收端](../examples/remote-status-bridge-worker/README.md) |
| 桌面接收端与扩展共同遵守的本机接口 | [Web Sync 本机协议](web-sync-protocol.md) |
| 浏览器扩展开发、提交商店和审核复现 | [开发](../extensions/web-sync/docs/development.md) · [发布](../extensions/web-sync/docs/release.md) · [审核](../extensions/web-sync/docs/reviewer-guide.md) |
| 启用命令行、在对话中整理分类、编写脚本与处理返回结果 | [命令行接口](cli.md) · [独立分发的助手指引](../skills/patina-cli/SKILL.md) |
| 贡献和 PR 准入、操作授权 | [贡献指南](../CONTRIBUTING.md) · [授权边界](../AGENTS.md) |

## 内容与结构

一个约定只在负责它的专题解释。教程交代可观察的结果，操作指南保留前提与例外，参考页解释实现无法表达的取舍。只有技术依赖或权限要求顺序时才限定步骤。长期文件用简短的英文主题名。另见[工程表述](quality.md#工程表述)。

## 工作记录与归档

交接、恢复或保存证据需要计划时，在 `docs/working/` 写下目标、受保护的边界和完成条件。区分已验证、未验证、放弃与转交，未落实接手人的事项保持开启。完成后把仍有效的承诺写回专题，记录移入 `docs/archive/`。扩展记录使用各自目录下的 `web-sync/` 子目录。历史结果保留当时语境。

[待复核的交付证据](working/verification.md#运行环境与历史验收)按验证环境和触发条件跟进。

## 验证文档

[Verify](../.github/workflows/verify.yml) 用[仓库检查器](../tools/xtask/src/docs.rs)检查现行文档，并按整次推送的前一提交或 PR 共同祖先比较归档。旧断链可以随原文修订，新添或重复增加的断链会阻止通过。首次推送无基准时检查全部归档。

按[本机限制](quality.md#验证范围)选择可用环境。从仓库根运行 `cargo xtask docs check`，跨提交复核用 `cargo xtask docs check --archives --base <提交>`。改名后还要查找纯文字引用、跨仓链接与真实使用者。
