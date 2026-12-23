# Contributing To Patina

[English](#english) · [简体中文](#zh-cn)

<a id="english"></a>

## English

Thank you for taking the time to contribute.

Patina is a personal, local-first Windows desktop time tracker. The project
values trustworthy records, clear ownership boundaries, readable UI, and
changes that remain easy to maintain over time.

This guide explains how to prepare a change, open a pull request, respond to
review feedback, and decide whether a change is ready to merge.

Choose the path for your task:

| Task | Start here |
| --- | --- |
| Run the app locally for the first time | [Environment and first run](#34-install-dependencies) |
| Prepare a fix or feature | [Scope and coordination](#3-before-you-start-a-change), then [implementation owners](#5-implementation-boundaries) |
| Choose checks, including a documentation-only edit | [Validation](#6-validation-requirements) |
| Commit or request review | [Commit preparation](#43-write-clear-commits), then [PR submission](#7-open-a-pull-request) |
| Review or merge a contribution | [Intake](#33-pull-request-intake-gate), then [review](#9-review-process) and [merge](#10-merge-rules) |

## 1. Start Here

Find the [current references for your change](docs/documentation.md#知识的归属). The archive records past decisions.

## 2. Project Priorities

[Product scope](docs/product.md#提案准入) decides whether a proposal belongs in Patina; [prioritization](docs/product.md#优先级) decides its order. Protect tracking and data first, preserve ownership, and choose the smallest change that fully solves the accepted problem. A different product direction needs an explicit decision.

## 3. Before You Start A Change

The coordination requirements below apply to external contributors. Local work
already authorized by the maintainer follows
[`AGENTS.md`](AGENTS.md#task-scope-and-continuation) for scope, reassessment, and
continuation.

### 3.1 Check The Existing Context

Before implementing a fix or feature:

1. Search existing issues and pull requests for related work.
2. Check the [affected guidance](docs/documentation.md#知识的归属) from the reader’s entry points. Update it with the change and preserve correct guarantees when fixing a regression.
3. Identify the real owner of the behavior before choosing a file.
4. Keep unrelated cleanup out of the pull request.

Before starting non-trivial or potentially overlapping work, coordinate with
the maintainer to avoid duplicate or conflicting implementation.

If a fix requires a new shared abstraction, a cross-layer responsibility move,
or a new compatibility wrapper, reassess the owner and discuss the design with
the maintainer before implementation, following the
[architecture boundaries](docs/architecture.md#共享与兼容边界).

### 3.2 Choose A Suitable Issue

For a focused bug fix, small UX improvement, or clearly scoped feature, it is
fine to open a pull request directly and reference the related issue.
When opening a new issue, use the matching GitHub Issue Form and remove or
redact window titles, local database contents, backup files, access tokens, and
personal paths before posting.

For larger work, discuss the direction first when the change:

- modifies tracking session semantics;
- changes backup, restore, cleanup, or database migration behavior;
- exposes a new local or network interface;
- adds a new shared abstraction or cross-layer dependency;
- changes product scope;
- introduces a new UI direction outside the existing Quiet Pro system.

### 3.3 Pull Request Intake Gate

Before marking a draft ready, link one accepted issue or explicit maintainer decision, complete the [template](.github/pull_request_template.md), and include only the changes and focused tests needed for that problem. Discuss large features first. A reviewer must be able to verify scope, placement and [risk coverage](docs/quality.md#外部-pr-的风险与证据) without rewriting the contribution. Keep existing tests reachable. Changes to gates, workflows or budgets need a separate maintenance request.

[PR Intake](.github/workflows/pr-intake.yml) uses the trusted base to check the [diff](tools/xtask/src/ci/intake.rs) and [submission](tools/xtask/src/ci/intake/body.rs). Split external PRs above 1,000 manually maintained changed lines or 25 manually maintained files. Commit exceptions do not apply. Labels, author claims and approval to run Actions cannot grant scope. Fix failed intake before full review or [Verify](.github/workflows/verify.yml).

### 3.4 Install Dependencies

Install Microsoft C++ Build Tools with Desktop development with C++ and Rust for the Windows MSVC host. The [desktop toolchain](rust-toolchain.toml) pins Rust.

Check [local restrictions](docs/quality.md#验证范围) before choosing commands. On a machine that can run the repository tools, start the development app from the repository root. One executable serves the host, window and probe processes.

```sh
cargo xtask dev
```

The launcher builds and reloads the desktop app and CLI together, using a separate profile under LOCALAPPDATA. Enable the command line interface in the preview, save, then run [`cargo xtask cli tracking status`](docs/cli.md#连接开发版) from this checkout in another terminal. For an official installer, check the [release requirements](docs/release.md#发布前的最低验证门槛) and [release workflow](docs/release.md#默认发布流程). Signing and publishing require separate authorization.

Use Node.js 24.24.0 or later for repository scripts and the [plugin account sandbox](services/plugin-api/README.md). Keep the sources in strict TypeScript. The shared compiler and Node types live in [tools/typescript](tools/typescript/package.json). Run these commands from the repository root with pnpm 12.30.1 to install them and repeat the CI checks.

```sh
pnpm --dir tools/typescript install --frozen-lockfile --ignore-scripts
pnpm --dir tools/typescript run check:types
```

Web Sync keeps its own [toolchain and checks](extensions/web-sync/README.md). Keep generated browser scripts out of Git.

## 4. Branch And Commit Workflow

### 4.1 Create A Branch From The Latest `main`

Start from an up-to-date `main` branch:

```bash
git switch main
git fetch origin main
git pull --ff-only origin main
git switch -c feat/short-description
```

Use a short branch name that describes the change:

```text
feat/local-websocket-api
fix/session-sealing
docs/contribution-guide
```

If you contribute from a fork, add the main repository as `upstream` and use
`upstream/main` as the source branch:

```bash
git remote add upstream https://github.com/Ceceliaee/patina.git
git fetch upstream main
git rebase upstream/main
```

### 4.2 Keep The Pull Request Focused

A pull request should solve one coherent problem.

Avoid:

- unrelated refactors;
- formatting churn in untouched areas;
- drive-by renames;
- generated file changes that are not required by the task;
- changing tracking behavior as part of an unrelated UI or integration feature.

If you notice a separate issue while working, mention it in the pull request or
open a follow-up issue instead of expanding the current diff.

### 4.3 Write Clear Commits

From the repository root, use Node.js 24.24.0 or later to install the [local secret scan](.github/scripts/check-secrets.ts) after cloning and after reviewing updates to the scanner.

```sh
node .github/scripts/check-secrets.ts --install
```

This installs a standalone pre-commit hook for this repository. If you already use a custom hook or hooks directory, keep it and call `node .github/scripts/check-secrets.ts --staged` from your hook. Propagate a failed check to Git. The scan checks staged file contents and paths, including files added with force. A finding reports the path and risk category. Remove the secret, stage the corrected file and retry. Revoke any credential that was exposed.

Use `node .github/scripts/check-secrets.ts --worktree` to check tracked files and untracked files outside ignore rules before staging. Verify runs `node .github/scripts/check-secrets.ts --all` against the full checked-out index. These checks cover known patterns. Review the diff for private data and credentials they might miss.

Inspect `git diff --cached --stat` and `git diff --cached --numstat` before committing. Where [local checks](docs/quality.md#验证范围) permit, `cargo xtask ci staged` checks the index. Review splits above 1,000 manually maintained additions plus deletions or 25 files. Documentation and wholly new files are exempt only from the commit line count. Isolate generated output, bulk assets, lockfiles and mechanical migrations when practical.

Split by behavior or independently verifiable stage. If an oversized commit is indivisible, explain why and obtain explicit approval. Use a concise conventional subject such as `fix: restore keyboard focus after closing settings`. Put [verified references](#73-reference-issues-without-closing-them) in their own body paragraph. Leave published history intact.

## 5. Implementation Boundaries

Use the [placement map](docs/architecture.md#代码落点) and [Quiet Pro](docs/ui.md) to choose the component responsible for the behavior. Follow [localization](docs/localization.md#修改或新增文案) for visible text. Agree on changes to visual direction before implementation.

<a id="55-external-interface-rules"></a>

### 5.1 External Interface Rules

A new local or network interface needs a security review. Explain defaults, bind address, permitted clients, authentication and the credential lifecycle. Show how shutdown handles active and pending connections and how users learn about startup or port conflicts. LAN and remote access each need an explicit product and security decision.

## 6. Validation Requirements

Choose [targeted checks and local restrictions](docs/quality.md#验证范围) for the affected behavior, including its consumers and failure cases. Run Cargo at the workspace root. Use the [release requirements](docs/release.md#发布前的最低验证门槛) for a release candidate.

[Verify](.github/workflows/verify.yml) pins the candidate commit, then runs repository checks in parallel with the [affected desktop, plugin and Web Sync checks](docs/quality.md#github-actions-验证范围). Shared interfaces require both sides. In the [PR template](.github/pull_request_template.md#validation), select the commands you ran for each affected area. The Rust suite does not run the plugin API tests or the browser checks. Record those separately when they apply.

<a id="64-documentation-only-changes"></a>

### 6.1 Documentation-Only Changes

Check the changed reader paths, links and operational claims against the [current references](docs/documentation.md#验证文档). Report only checks you ran. For [intake](tools/xtask/src/ci/intake/body.rs), focused checks must cover both documentation and any changed code. Include `cargo xtask docs check` for guides, including either plugin market guide. Governed paths, skill guides and their evaluation files need the link check plus `cargo test -p xtask docs::` or a covering suite. `cargo xtask check tools` and `cargo xtask check` cover both documentation checks.

The docs tests check selection and the standalone CLI package. Exercise changed skill behavior separately with representative tasks. Neither Rust suite replaces the Web Sync or plugin API checks for changes to those products’ code or assets.

List each affected Rust package in focused tests. Repeat `-p` or give separate commands. Identify the cases that ran and explain cross-package coverage. Intake checks the declared scope. Reviewers verify that the consumer exercises the change. Listing, compiling or matching zero tests cannot establish a pass.

<a id="65-risk-based-additional-checks"></a>

### 6.2 Risk-Based Additional Checks

Add tests that match the behavior you changed.

| Change area | Minimum additional expectation |
| --- | --- |
| Tracking lifecycle | Cover session start, transition, sealing, recovery, or AFK behavior as relevant |
| SQLite schema or migration | Cover upgrades, preserved data, defaults, and legacy databases |
| Backup or restore | Cover preview, compatibility, data preservation, and runtime refresh |
| Settings | Cover persistence normalization, save behavior, and runtime synchronization |
| UI interaction | Cover primary interaction states with GPUI or Windows accessibility tests |
| Local or network interface | Cover authentication, credential rotation, shutdown, active clients, in-progress clients, bind failures, and initial synchronization |

Passing existing tests does not replace coverage for newly introduced risk.

## 7. Open A Pull Request

### 7.1 Pull Request Title

Use a concise title that describes the result:

```text
feat: add optional local WebSocket status API
fix: seal active sessions after resume
docs: document contribution and PR workflow
```

### 7.2 Pull Request Description

Use the [pull request template](.github/pull_request_template.md), which owns the
required form. Describe the problem and accepted scope, identify the real owners,
and explain the changed risks and failure/recovery behavior. Complete the relevant
UI evidence and validation fields, then the Contributor Checklist. Use a reasoned
`N/A` for unaffected areas. Keep the description readable and lead with behavior.

### 7.3 Reference Issues Without Closing Them

Compare the original report and acceptance criteria with the behavior and tests. Cite only the part delivered, for example `Refs #4`. Recheck inherited references. Closing keywords, reopening, labeling or other issue changes require an explicit maintainer request.

### 7.4 Include External Screenshots For UI Changes

For visible UI changes, include screenshots showing:

- the relevant page;
- important empty, disabled, or error states when applicable;
- light and dark themes when the visual role changes;
- narrow layouts when the change affects responsive behavior.

Attach these screenshots through GitHub `user-attachments` or another
repository-external HTTPS host. Never add review screenshots, GIFs, videos, or
an evidence-media directory to the repository. A URL pointing to a blob or raw
file in this repository is still repository-hosted evidence and does not
satisfy the intake gate. Product-owned icons and feature assets remain in their
real code owners and are not review evidence.

Also list the affected visual/interaction states, keyboard or focus behavior
(`N/A` with a reason is acceptable when unaffected), and the repeatable command
or existing owner test that protects the change. A screenshot alone does not
prove interactive behavior.

## 8. Rebase Before Review Or Merge

### 8.1 What Rebase Means

Rebase moves your branch commits on top of the latest `main`:

```text
Before:

main:       A---B---C
                 \
feature:          D---E

After:

main:       A---B---C
                     \
feature:              D'---E'
```

This keeps the pull request based on current code and exposes conflicts before
merge.

### 8.2 When To Rebase

Rebase when:

- GitHub reports merge conflicts;
- `main` changed in the same files;
- the maintainer asks for an update;
- you are preparing the final version for merge.

### 8.3 Rebase Commands

For a branch pushed directly to this repository:

```bash
git status
git fetch origin main
git rebase origin/main
```

Resolve conflicts carefully, then continue:

```bash
git add path/to/resolved-file
git rebase --continue
```

After the rebase:

```bash
git push --force-with-lease
```

Use `--force-with-lease`, not `--force`. It refuses to overwrite unexpected
remote changes.

If the rebase needs to be abandoned:

```bash
git rebase --abort
```

For fork-based contributions, replace `origin/main` with `upstream/main`, then
push the rebased branch to your fork.

### 8.4 Resolve Conflicts By Behavior

Do not choose conflict sides mechanically.

When resolving conflicts:

1. Understand what changed on `main`.
2. Keep newer correctness fixes and architecture direction from `main`.
3. Reapply only the feature-specific behavior needed by the pull request.
4. Remove unrelated changes that are already superseded by `main`.
5. Reassess validation evidence under
   [engineering quality](docs/quality.md#验证范围), rerun checks
   whose evidence is no longer valid, and ensure valid evidence still covers
   every required gate for the change.

Ask for help if a conflict touches tracking semantics, SQLite migrations,
backup or restore behavior, or a boundary you do not fully understand.

## 9. Review Process

Review is not only a style pass. The main purpose is to protect trustworthy
tracking behavior, local data, clear ownership, and long-term maintainability.

### 9.1 Review Considerations

- Does the change solve the stated problem?
- Does it fit the current product scope?
- Does the diff contain unrelated changes?
- Is the code placed under the correct owner?
- Could it affect tracking correctness, local data, privacy, or security?
- Are failure states visible and recoverable?
- Do tests cover the new risk?
- Does the branch conflict with the latest `main`?
- Are remaining style or naming improvements worth blocking the merge?

### 9.2 Blocking Issues

Resolve these before merge:

- possible data loss or corruption;
- incorrect tracking, session transitions, or recovery behavior;
- authentication, privacy, or credential-revocation gaps;
- disabled services or closed connections continuing to expose data;
- unsafe backup, restore, cleanup, or migration behavior;
- build failures or required validation failures;
- conflicts with `main`;
- unrelated changes that obscure the intended diff;
- a responsibility placed in the wrong layer when merging it would create a
  new long-term boundary problem.

### 9.3 Follow-Up Issues

Small non-blocking improvements can be handled after merge when the accepted
implementation is already correct and safe. Examples:

- copy polish;
- minor naming improvements;
- small readability refactors;
- optional diagnostics;
- additional nice-to-have tests beyond the risk-bearing path.

Do not defer correctness, data safety, privacy, security, or required boundary
fixes as follow-up work.

### 9.4 Responding To Review Feedback

When updating a pull request:

1. Reply briefly when the intended behavior needs clarification.
2. Push focused follow-up commits or rebase when requested.
3. Mention which validation commands were rerun.
4. Mark conversations resolved only when the underlying issue is actually
   addressed.

## 10. Merge Rules

This is a personal repository. The maintainer may push confirmed internal work
directly to `origin/main`. Contributor pull requests should stay focused and be
merged only after the blocking review items are resolved.

Before merging a pull request:

1. Confirm the branch is based on the latest `main`.
2. Confirm required validation passed.
3. Confirm blocking review findings are resolved.
4. Confirm the final diff contains only the intended scope.
5. Confirm issue references use `Refs #N` unless an explicit close action was
   requested.
6. Confirm changelog or release notes are updated when the change belongs in
   the next release summary.

Do not create extra branches or pull requests for maintainer-owned follow-up
work unless there is a clear collaboration reason.

---

<a id="zh-cn"></a>

## 简体中文

感谢你愿意为 Patina 做出贡献。

Patina 是一个面向个人使用、本地优先的 Windows 桌面时间追踪工具。
项目重视可信的记录、清晰的职责边界、可读的界面，以及能够长期维护的改动。

本文说明如何准备改动、提交 Pull Request、响应 review 意见，以及判断一项改动是否可以合并。

按当前任务选择入口：

| 任务 | 入口 |
| --- | --- |
| 首次在本地运行 | [环境与首次运行](#34-安装依赖) |
| 准备修复或功能 | [范围与协调](#3-开始一项改动之前)，再查[实现 owner](#5-实现边界) |
| 选择检查，包括纯文案修改 | [验证要求](#6-验证要求) |
| 提交 commit 或请求 review | [提交准备](#43-编写清晰的-commit)，再查[PR 提交](#7-提交-pull-request) |
| 审查或合并贡献 | [准入](#33-pull-request-准入门禁)，再查[review](#9-review-流程)与[合并](#10-合并规则) |

### 1. 开始之前

从[专题索引](docs/documentation.md#知识的归属)查找当前约定。归档保留当时的决定。

### 2. 项目优先级

[产品范围](docs/product.md#提案准入)决定提案是否属于 Patina，[优先级](docs/product.md#优先级)决定先后。优先保护追踪与数据，保持 owner 清晰，采用完整解决已接受问题的最小改动。改变产品方向需要明确决策。

### 3. 开始一项改动之前

下列协调要求适用于外部贡献者。维护者已授权的本地工作，按
[`AGENTS.md`](AGENTS.md#task-scope-and-continuation) 判断范围、技术重评和任务续接。

#### 3.1 检查现有上下文

开始实现修复或功能前：

1. 搜索是否已有相关 issue 和 Pull Request。
2. 从读者入口核对[受影响的说明](docs/documentation.md#知识的归属)。随改动修正说明，修复回归时保留正确承诺。
3. 先识别行为的真实 owner，再选择文件。
4. 不要在 Pull Request 中混入无关清理。

开始处理非平凡或可能与现有工作重叠的事项前，应先与维护者协调，避免重复或相互冲突的实现。

如果一项修复需要新增共享抽象、跨层迁移职责或新增兼容壳，请按
[架构边界](docs/architecture.md#共享与兼容边界) 重新判断 owner，
并在实现前与维护者讨论设计。

#### 3.2 选择合适的 issue

对于聚焦的 bug 修复、小型 UX 改进或范围清晰的功能，可以直接提交 Pull Request，
并引用相关 issue。
新建 issue 时，请使用对应的 GitHub Issue Form，并在发布前移除或脱敏窗口标题、
本地数据库内容、备份文件、访问 Token 和个人路径。

如果改动存在以下情况，请先讨论方向：

- 修改 tracking session 语义；
- 修改备份、恢复、清理或数据库 migration 行为；
- 暴露新的本机或网络接口；
- 新增共享抽象或跨层依赖；
- 改变产品范围；
- 引入 Quiet Pro 体系之外的新 UI 方向。

#### 3.3 Pull Request 准入门禁

草稿转为待审前，关联一项已接受的 issue 或维护者明确批准的范围，完成[模板](.github/pull_request_template.md)。只保留解决该问题所需的改动与专项测试。大型功能先讨论。审阅人应能直接核对范围、代码归属和[风险覆盖](docs/quality.md#外部-pr-的风险与证据)。保留现有测试入口。修改门禁、工作流或预算须有独立的维护请求。

[PR Intake](.github/workflows/pr-intake.yml) 使用受信任的基线检查[差异](tools/xtask/src/ci/intake.rs)和[提交说明](tools/xtask/src/ci/intake/body.rs)。外部 PR 中人工维护的改动超过 1,000 行或 25 个文件时须拆分，单次提交的豁免不适用。标签、作者自述、允许运行 Actions 都不能授予范围。准入失败先修正，通过后再进入完整审阅和 [Verify](.github/workflows/verify.yml)。

#### 3.4 安装依赖

在 Windows 安装含“使用 C++ 的桌面开发”的 Microsoft C++ Build Tools 与 MSVC Rust 工具链。桌面工具链由 [rust-toolchain.toml](rust-toolchain.toml) 固定。

选命令前先查[本机限制](docs/quality.md#验证范围)。在能运行仓库工具的环境中，从仓库根目录启动开发版。宿主、窗口与探测进程共用一个可执行文件。

```sh
cargo xtask dev
```

启动器一起构建和热更新桌面程序与命令行客户端，在 LOCALAPPDATA 下使用开发专用资料目录。在开发版打开命令行接口并保存，另开终端，在同一仓库运行 [`cargo xtask cli tracking status`](docs/cli.md#连接开发版)。准备正式安装包时核对[发布门槛](docs/release.md#发布前的最低验证门槛)与[发布流程](docs/release.md#默认发布流程)。签名与发布须分别取得授权。

仓库脚本和[插件账户沙箱](services/plugin-api/README.md)使用 Node.js 24.24.0 或更新版本，源码采用严格模式的 TypeScript。用 pnpm 12.30.1 在仓库根目录安装[共享编译器与 Node 类型](tools/typescript/package.json)，执行与 CI 相同的检查。

```sh
pnpm --dir tools/typescript install --frozen-lockfile --ignore-scripts
pnpm --dir tools/typescript run check:types
```

Web Sync 有[独立的工具链和检查](extensions/web-sync/README.zh-CN.md)。生成的浏览器脚本不进 Git。

### 4. 分支与提交工作流

#### 4.1 从最新 `main` 创建分支

先更新 `main`，再创建分支：

```bash
git switch main
git fetch origin main
git pull --ff-only origin main
git switch -c feat/short-description
```

使用简短、能够描述改动的分支名：

```text
feat/local-websocket-api
fix/session-sealing
docs/contribution-guide
```

如果你从 fork 贡献，请把主仓库添加为 `upstream`，并以 `upstream/main` 为基准：

```bash
git remote add upstream https://github.com/Ceceliaee/patina.git
git fetch upstream main
git rebase upstream/main
```

#### 4.2 保持 Pull Request 聚焦

一个 Pull Request 应只解决一个完整、连贯的问题。

请避免：

- 无关重构；
- 未触及区域的格式化改动；
- 顺手重命名；
- 与任务无关的生成文件改动；
- 在无关 UI 或集成功能中顺手修改 tracking 行为。

如果工作中发现另一个问题，请在 Pull Request 中说明或新建后续 issue，
不要扩大当前 diff。

#### 4.3 编写清晰的 commit

提交前检查 `git diff --cached --stat` 与 `git diff --cached --numstat`。[本机条件](docs/quality.md#验证范围)允许时，可用 `cargo xtask ci staged` 检查暂存区。人工维护内容增删合计超过 1,000 行或涉及超过 25 个文件时须评估拆分。文档和全新文件只豁免单次提交的行数。生成文件、批量素材、锁文件和机械迁移产物尽量单独提交。

按行为或可独立验证的阶段拆分。确实无法拆开的超限提交需说明原因并获明确批准。标题使用简洁的约定式写法，例如 `fix: restore keyboard focus after closing settings`。[核实过的引用](#73-引用-issue但不要自动关闭)放在正文独立段落。保留已推送的历史。

克隆后或[凭据扫描器](.github/scripts/check-secrets.ts)更新后，先审阅脚本，再在仓库根目录用 Node.js 24.24.0 或更新版本为本仓库安装提交前钩子。

```sh
node .github/scripts/check-secrets.ts --install
```

已有自定义钩子或钩子目录时，保留原配置，在原钩子中调用 `node .github/scripts/check-secrets.ts --staged`，将失败状态传回 Git。扫描覆盖暂存的路径和内容，包括强制加入的文件。发现风险时按提示的路径和类别清除凭据，重新暂存并重试。已经暴露的凭据要撤销。

暂存前用 `node .github/scripts/check-secrets.ts --worktree` 检查已跟踪文件和未被忽略的新文件。Verify 用 `node .github/scripts/check-secrets.ts --all` 检查检出版本的完整索引。扫描只识别已知模式，仍需人工复查差异中的私人数据和凭据。

### 5. 实现边界

按[落点表](docs/architecture.md#代码落点)和 [Quiet Pro](docs/ui.md) 确定负责该行为的组件。可见文案遵循[本地化](docs/localization.md#修改或新增文案)。改变视觉方向前先确认。

<a id="55-外部接口规则"></a>

#### 5.1 外部接口规则

新增本机或网络接口需要安全审查。说明默认开关、绑定地址、允许访问的客户端、鉴权与凭据的生成、保存、轮换和撤销。演示关闭时如何处理已连接和连接中的请求，以及如何提示启动失败与端口冲突。开放局域网或远程访问须分别作出产品与安全决策。

### 6. 验证要求

按[验证范围与本机限制](docs/quality.md#验证范围)选择覆盖行为、调用方和失败路径的检查。在工作区根目录运行 Cargo。候选版本按[发布要求](docs/release.md#发布前的最低验证门槛)验收。

[Verify](.github/workflows/verify.yml) 核对候选提交，执行公共检查并[按影响范围](docs/quality.md#github-actions-验证范围)验证桌面、插件和扩展。共享接口变更须验证两端。在 [PR 模板](.github/pull_request_template.md#validation)中逐项勾选实际运行的命令。Rust 检查不含插件 API 测试和浏览器检查，涉及这些改动时分别填写。

<a id="64-仅文档改动"></a>

#### 6.1 仅文档改动

从受影响的读者入口对照[当前约定](docs/documentation.md#验证文档)核对链接、表述与实际操作。PR 只勾选已经完成的检查。[准入检查](tools/xtask/src/ci/intake/body.rs)走定向路径时，文档与代码混改须分别提供证据。修改指南（含中英文插件市场说明）须有 `cargo xtask docs check`。治理文件、技能指引和评测文件还须提供文档专项测试，运行 `cargo test -p xtask docs::` 或覆盖它的测试。`cargo xtask check tools` 和 `cargo xtask check` 均覆盖两项文档检查。

文档专项核对文件选择和 CLI 独立包。技能行为变化另用代表性任务验证。改动 Web Sync 或插件 API 的代码或资源，仍需各自的专项检查。

定向 Rust 测试按改动所属包填写。涉及多个包时可重复指定 `-p` 或分别列出命令。说明实际命中的用例和跨包调用关系。准入检查只能核对声明的范围，评审还要确认消费者确实覆盖了改动。仅列出用例、只编译或没有命中用例均不能证明测试通过。

<a id="65-基于风险追加验证"></a>

#### 6.2 基于风险追加验证

请为实际修改的行为补充对应测试。

| 改动区域 | 最低追加要求 |
| --- | --- |
| Tracking 生命周期 | 根据改动覆盖 session 启动、切换、封口、恢复或 AFK 行为 |
| SQLite schema 或 migration | 覆盖升级、数据保留、默认值和旧数据库 |
| 备份或恢复 | 覆盖预览、兼容性、数据保留和 runtime 刷新 |
| 设置 | 覆盖持久化归一化、保存行为和 runtime 同步 |
| UI 交互 | 用 GPUI 或 Windows 辅助功能测试覆盖主要交互状态 |
| 本机或网络接口 | 覆盖鉴权、凭据轮换、关闭服务、已连接客户端、连接中客户端、绑定失败和初始同步 |

已有测试通过不能代替新增风险的对应覆盖。

### 7. 提交 Pull Request

#### 7.1 Pull Request 标题

使用简洁、能够描述结果的标题：

```text
feat: add optional local WebSocket status API
fix: seal active sessions after resume
docs: document contribution and PR workflow
```

#### 7.2 Pull Request 正文

使用[真实 PR 模板](.github/pull_request_template.md)，必需表单只在该处维护。
说明问题与已接受范围、真实 owner、变化的风险及失败恢复行为；填写适用的 UI
证据和验证字段，再完成 Contributor Checklist。未受影响的领域使用有理由的
`N/A`。正文先解释行为与风险，再补充必要实现细节。

#### 7.3 引用 issue，但不要自动关闭

对照原始问题、验收条件、实际行为和测试，只引用已经交付的部分，例如 `Refs #4`。沿用旧引用前重新核实。使用自动关闭关键词、重开、加标签等改变 issue 状态的操作均须维护者明确要求。

#### 7.4 UI 改动需要仓库外截图

对于可见的 UI 改动，请提供能够展示以下内容的截图：

- 相关页面；
- 适用时的重要 empty、disabled 或 error 状态；
- 视觉角色变化时的浅色和深色主题；
- 改动影响响应式行为时的窄布局。

这些截图必须通过 GitHub `user-attachments` 或其他仓库外 HTTPS 地址提供。不要把
审查截图、GIF、视频或证据媒体目录提交进仓库。指向本仓库 blob/raw 文件的 URL
仍属于仓库内证据，不能通过准入门禁。产品真实使用的图标和 feature assets 继续由
对应代码 owner 管理，不属于审查证据。

同时列出受影响的视觉/交互状态、键盘或焦点行为（未受影响时可写带原因的 `N/A`），
以及保护该改动的可重复命令或现有 owner test。截图本身不能证明交互行为正确。

### 8. Review 或合并前进行 rebase

#### 8.1 rebase 是什么

rebase 会把你的分支 commit 重新接到最新 `main` 后面：

```text
Before:

main:       A---B---C
                 \
feature:          D---E

After:

main:       A---B---C
                     \
feature:              D'---E'
```

这样可以让 Pull Request 基于当前代码，并在合并前暴露冲突。

#### 8.2 什么时候需要 rebase

遇到以下情况时，请执行 rebase：

- GitHub 提示存在合并冲突；
- `main` 修改了相同文件；
- 维护者要求更新分支；
- 正在准备最终合并版本。

#### 8.3 rebase 命令

对于直接推送到本仓库的分支：

```bash
git status
git fetch origin main
git rebase origin/main
```

仔细解决冲突，然后继续：

```bash
git add path/to/resolved-file
git rebase --continue
```

完成 rebase 后：

```bash
git push --force-with-lease
```

请使用 `--force-with-lease`，不要使用 `--force`。它会拒绝覆盖意外出现的远端改动。

如果需要放弃本次 rebase：

```bash
git rebase --abort
```

如果你通过 fork 贡献，请把 `origin/main` 替换为 `upstream/main`，
然后把 rebase 后的分支推送到自己的 fork。

#### 8.4 按行为解决冲突

不要机械地选择某一侧冲突内容。

解决冲突时：

1. 理解 `main` 发生了什么变化。
2. 保留 `main` 中更新的正确性修复和架构方向。
3. 只重新应用 Pull Request 真正需要的 feature 私有行为。
4. 删除已经被 `main` 取代的无关修改。
5. 按[工程质量](docs/quality.md#验证范围) 重新评估验证证据，
   重跑证据已失效的检查，并确保有效证据仍覆盖本次改动的全部所需门槛。

如果冲突涉及 tracking 语义、SQLite migration、备份或恢复行为，
或你并不完全理解的边界，请寻求帮助。

### 9. Review 流程

Review 不只是样式检查。它的主要目的是保护可信的 tracking 行为、本地数据、
清晰职责和长期可维护性。

#### 9.1 Review 要点

- 改动是否解决了所描述的问题？
- 改动是否符合当前产品范围？
- diff 中是否包含无关修改？
- 代码是否放在正确的 owner 下？
- 是否可能影响 tracking 正确性、本地数据、隐私或安全？
- 失败状态是否可见、可恢复？
- 测试是否覆盖了新增风险？
- 分支是否与最新 `main` 冲突？
- 剩余样式或命名改进是否值得阻塞合并？

#### 9.2 必须在合并前解决的问题

以下问题必须在合并前解决：

- 可能导致数据丢失或损坏；
- tracking、session 切换或恢复行为错误；
- 鉴权、隐私或凭据撤销缺口；
- 服务已经关闭或连接已经撤销，但数据仍然继续暴露；
- 不安全的备份、恢复、清理或 migration 行为；
- 构建失败或必需验证失败；
- 与 `main` 存在冲突；
- 无关改动遮蔽了真实 diff；
- 职责放错层级，并且合并后会制造新的长期边界问题。

#### 9.3 后续 issue

当已接受的实现正确、安全时，小型非阻塞改进可以在合并后处理。例如：

- 文案微调；
- 小型命名优化；
- 小型可读性重构；
- 可选诊断能力；
- 超出风险主路径的额外锦上添花测试。

不要把正确性、数据安全、隐私、安全或必需边界修复延后处理。

#### 9.4 响应 review 意见

更新 Pull Request 时：

1. 如果需要澄清预期行为，请简短回复。
2. 按要求推送聚焦的后续 commit 或执行 rebase。
3. 说明重新运行了哪些验证命令。
4. 只有底层问题真正解决后，才标记 conversation 为 resolved。

### 10. 合并规则

这是一个个人仓库。维护者可以把确认过的内部改动直接推送到 `origin/main`。
贡献者的 Pull Request 应保持聚焦，并在阻塞性 review 意见解决后再合并。

合并 Pull Request 前：

1. 确认分支基于最新 `main`。
2. 确认所需验证已通过。
3. 确认阻塞性 review findings 已解决。
4. 确认最终 diff 只包含预期范围。
5. 确认 issue 引用使用 `Refs #N`，除非明确要求执行关闭操作。
6. 如果改动属于下一次发布摘要范围，确认 changelog 或 release notes 已更新。

除非存在明确协作需要，不要为维护者自己处理的后续工作额外创建分支或 Pull Request。
