# 待复核的交付证据

2026-12-23 · 由本轮执行者 Codex 接手。进入对应任务时查验并在本页记录实际结果。没有发生的场景保持未勾选。补证、实测或发布各自遵守[任务授权](../../AGENTS.md#task-scope-and-continuation)和[本机限制](../quality.md#验证范围)。

## 下一次功能与修复

- [ ] **首个实际功能改动。** Codex 随实现从用户操作反查[现行说明](../documentation.md#知识的归属)，核对前提、双语入口和失败恢复。记下改动标识、受影响入口与实际差异，确认未提示文档时也能同步修正。仅提方案、翻译和合成演练不计入。
- [x] **首个实际回归修复。** 2026-12-23，Codex 在 `084202dd` 上的工作区候选[修复了 Markdown 摘要重复计时](../archive/2026-12-23-code-and-docs-review.md#存储与时间)。浏览器 10 分钟与其中 7 分钟网站活动原先合计 17 分钟，修复后为 10 分钟。[四语摘要与定时校验用例](../../crates/activity/src/data/scheduled_export/runtime.rs)通过。两份 README 原有的只计一次承诺正确，保留原文。[桌面导出](../product.md#导出与回导)和[命令行](../cli.md#在终端查询和导出)补充摘要与跨日明细的区别。

两项均完成后，移除归属表旁的临时提醒。仍有待办时，把本页链接保留在[工作记录与归档](../documentation.md#工作记录与归档)，归档时再清理。

## 运行环境与历史验收

- [ ] **仓库工具。** 在含本次修改的候选首次有可用 CI 或未受限环境时，Codex 核对文档专项、准入、产品范围用例和[当前与归档检查](../documentation.md#验证文档)，记录提交、测试结果和归档基准。优先核对这次新增的两种指南坏链、混改、跨提交移动用例。原提交的绿色作业不覆盖新改动。
- [ ] **托盘与首访。** 下次获准做专用 Windows 交互验收时，Codex 按[性能测量](../quality.md#性能与资源生命周期)核对久置、锁屏恢复、真实托盘重开和同路线的首访与回访，附刷新率、实屏帧时序及资源变化。[六页短测](../archive/2026-12-02-six-page-first-navigation.md#验证边界)与[后续短测](../archive/2026-12-02-tray-idle-first-navigation.md)仍有超过一帧的样本。[托盘记录](../archive/2026-12-02-tray-reopen-page-navigation.md#专用会话缺口)已放弃延建搜索控件和跨窗口缓存，无需重做。
- [ ] **CLI 与安装。** 下次获准验收含 CLI 的桌面候选时，Codex 按[原验收分组](../archive/patina-cli.md#执行记录)逐项核对双账户及远程拒绝、切换资料时的写入收尾、发行版 PATH 登记与补偿、读屏、替换错误包、正式安装升级和两种架构的同候选端到端结果。仅在有对应证据后更新覆盖范围。

[基线 Verify](https://github.com/Ceceliaee/patina/actions/runs/50991525415) 的 x64、ARM64 原生作业均记录 `services::settings_services` 通过。[桌面发布](https://github.com/Ceceliaee/patina/actions/runs/50997371294) 的两个安装包构建作业也通过。[打包实现](../../tools/xtask/src/release/package.rs)校验 CLI 架构。以上均对应 `084202dd`，不能证明原清单中全部发行环境场景。

扩展的实机与历史迁移证据见[扩展跟进](web-sync/verification.md)。各自完成后按[归档约定](../documentation.md#工作记录与归档)移动并修复入链。
