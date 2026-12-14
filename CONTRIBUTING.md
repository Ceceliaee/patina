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

Read the owner for the change you are making.

- [`docs/product.md`](docs/product.md)
- [`docs/documentation.md`](docs/documentation.md)
- [`docs/quality.md`](docs/quality.md)
- [`docs/architecture.md`](docs/architecture.md)
- [`docs/localization.md`](docs/localization.md)
- [`docs/web-sync-protocol.md`](docs/web-sync-protocol.md)
- [`docs/ui.md`](docs/ui.md) for UI work
- [`docs/release.md`](docs/release.md) for release work

The active top-level files under `docs/` are the current sources of truth.
Files under `docs/archive/` are historical context and should not be used as the
default implementation basis.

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
2. Read the relevant active project documents.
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

A pull request is ready for maintainer review only after it passes the project
intake gate.

For Patina, pull request scope means:

```text
one accepted problem
+ the smallest set of necessary code changes
+ validation that covers the new risk
```

"Related to the feature" is not enough. Every changed file and behavior must be
necessary for the accepted problem, must sit under the correct owner, and must
fit the owning area's architecture, UI system, and validation expectations.

Before requesting review, confirm:

- the change is linked to an accepted issue or explicit
  maintainer-approved scope;
- the pull request solves one coherent problem only;
- every changed file is necessary for that problem;
- new behavior is placed under the real owner, not the easiest temporary
  directory;
- UI changes follow Quiet Pro and include externally hosted screenshots;
- the change does not add standalone CSS, hardcoded visual styles, or a new
  visual direction outside the design system;
- user-facing labels, placeholders, titles, and accessibility text are added to
  the relevant copy owner instead of inline UI text literals;
- tracking, SQLite, backup, restore, cleanup, export, migration, settings
  persistence, screen capture, and local or network interface changes include
  focused tests;
- quality gate scripts, CI workflows, bundle budgets, and hotspot budgets are
  not changed inside a feature pull request unless the maintainer explicitly
  asked for that maintenance work;
- existing tests and checks remain reachable from the normal `cargo xtask check`
  validation chain; new focused tests may extend that chain but must not replace
  or remove existing validation;
- the diff is small enough to review, or has been split by behavior, owner, or
  independently verifiable stage.

Large features should be discussed before implementation. A pull request whose
main implementation, UI, owner placement, or tests must be rewritten by the
maintainer is not a mergeable contribution. It may be marked `Needs Author
Changes` or `Not Accepted` instead of receiving a full line-by-line review.

The maintainer may stop the first review at the intake gate. This is meant to
save time for both sides: fix the scope, split, owner placement, UI, or tests
first, then request review again.

For external pull requests, accepted scope is authorization, not self-reporting.
It must be traceable to an accepted issue or explicit
maintainer-approved scope. PR body text, comments, linked issues, and author
claims provide context but cannot bypass the intake gate.

Automated intake has no label-based bypass. Oversized pull requests must be
split by behavior, owner, or independently verifiable stage. Risk-bearing
changes must include focused tests that match the changed risk area, or be
handled by an explicit maintainer-owned follow-up outside the external pull
request. Wrong owner placement, retired directories, unowned shared styles,
hardcoded Quiet Pro escapes, and incomplete contributor checklist items remain
hard failures.

External PRs may contain at most 1,000 changed lines and 25 changed files of
manually maintained content. The documentation/new-file exception in the
commit rules does not waive these PR limits. Encoding damage and changes that
weaken required gates also block intake.

The intake gate runs in its own `PR Intake` workflow because it needs pull
request-only context: the three-dot base/head PR diff and PR body. The workflow
checks out the trusted base revision and inspects the pull request head without
executing contributor-modified gate code or package scripts. Normal `Verify`
checks run for pull requests only after `PR Intake` succeeds. Focused tests
are matched by risk area. For example, export implementation changes need
`tests/export*` or Rust export tests; settings persistence changes need
settings or persistence tests. A Rust test counts only when it is reachable
from the repository's normal `cargo xtask check` validation chain. An unrelated or
unregistered test file does not satisfy the risk gate. A separate Rust test file
must be Cargo-discoverable or referenced by the crate's module tree; inline Rust
tests must add an actual test function. Deleting old assertions or
editing a broad smoke test without adding positive coverage for the changed risk
area does not satisfy the gate.

GitHub may still ask a maintainer to approve Actions for first-time external
contributors. That approval only allows workflows to start; it is not scope
approval and does not bypass intake.

Draft pull requests do not run the intake job. Complete the template and obtain
scope approval before marking the pull request ready for review.

### 3.4 Install Dependencies

Install Microsoft C++ Build Tools with Desktop development with C++ and Rust for the Windows MSVC host. The [desktop toolchain](rust-toolchain.toml) pins Rust.

Check [local restrictions](docs/quality.md#验证范围) before choosing commands. On a machine that can run the repository tools, start the development app from the repository root. One executable serves the host, window and probe processes.

```sh
cargo xtask dev
```

The launcher builds and reloads the desktop app and CLI together, using a separate profile under LOCALAPPDATA. Enable the command line interface in the preview, save, then run [`.\patina tracking status`](docs/cli.md#连接开发版) from the repository root in another PowerShell window. Use the [native build and release policy](docs/release.md#windows-安装与更新) when preparing an installer.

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

Prefer small, understandable commits with concise messages:

```text
feat: add local websocket settings
fix: revoke websocket clients when token changes
docs: add pull request contribution guide
```

Common prefixes:

- `feat:` for a user-facing capability;
- `fix:` for a bug fix;
- `docs:` for documentation-only changes;
- `refactor:` for behavior-preserving structure improvements;
- `test:` for test-only changes;
- `chore:` for maintenance work;
- `release:` for release preparation.

Before creating a commit, inspect the staged scope:

```bash
git diff --cached --stat
git diff --cached --numstat
```

Commit reviewability rules:

- More than 1,000 changed lines of manually maintained content, counting
  additions and deletions, triggers mandatory split review.
- Touching more than 25 files also triggers mandatory split review.
- Split by behavior, owner, or independently reviewable stage by default.
- An oversized commit requires explicit approval after explaining why it
  cannot reasonably be split. Commit approval does not waive the external PR
  intake size gate; discuss an indivisible PR scope before implementation.
- Documentation and wholly new files are exempt from the per-commit
  1,000-line limit, not the 25-file limit or external PR intake. Do not split
  a single document, new file, or tightly coupled new files merely for line count.
- Lockfiles, generated files, snapshots, bulk assets, and mechanical migration
  output may be excluded from the manually maintained line count.
- Isolate excluded generated or mechanical changes in a separate commit when
  practical.
- Do not satisfy the limit by arbitrarily splitting files.
- Keep each commit buildable or independently verifiable where practical.
- One task may produce multiple commits and should not be compressed
  into one oversized commit.
- Keep subjects focused and changes related unless the user requests one commit.

Do not use issue-closing keywords such as `Closes`, `Fixes`, or `Resolves`
unless the maintainer explicitly asks to close the issue. Put
[verified references](#73-reference-issues-without-closing-them) in a separate
commit-body paragraph, never in the subject. Use a concise
conventional subject, and do not rewrite pushed history to normalize older
subjects. For example:

```text
Refs #4
```

## 5. Implementation Boundaries

### 5.1 Use Owner-First Placement

Choose the owner before choosing a file. Use the [placement map](docs/architecture.md#代码落点).

### 5.2 Desktop Window Rules

Keep page behavior in the window and shared controls in QuietPro. Windows request data through the host. See the [placement map](docs/architecture.md#代码落点) for activity queries, writes and SQLite storage.

### 5.3 Rust Rules

Follow the [Rust structure](docs/architecture.md#代码落点). Keep assembly and command handlers thin; put domain decisions, runtime behavior, platform details, and data access in their actual owners.

### 5.4 UI Rules

Follow [Quiet Pro](docs/ui.md) for tokens, reusable components, interaction states, keyboard and focus behavior. Place user-visible copy under [localization](docs/localization.md#修改或新增文案). Design-system escapes and incomplete interaction evidence block intake; a new visual direction needs agreement before implementation.

### 5.5 External Interface Rules

Changes that expose a local or network interface need an explicit security
review. Describe:

- whether the interface is disabled by default;
- which address it binds to;
- who can connect;
- how authentication works;
- how credentials are generated, stored, rotated, and revoked;
- how active and in-progress connections are stopped;
- how startup failures and port conflicts become visible to the user;
- whether the interface changes the local-first product boundary.

An interface bound to `127.0.0.1` is available only on the same computer. LAN
or remote access is a separate product and security decision.

## 6. Validation Requirements

For documentation-only work, go directly to [documentation checks](#64-documentation-only-changes). For UI text, follow [localization checks](docs/quality.md#本地化验证).

Run focused checks while implementing, then run the required validation before
requesting review. Validation requirements are owned by
[`docs/quality.md`](docs/quality.md#验证范围);
[xtask](xtask/src/check.rs) defines repository checks and execution order. The
[root workspace](Cargo.toml) and its crate manifests and module trees
define the desktop test targets.

For validation stages, evidence reuse and local/CI responsibilities, follow the
[layered entry guide](docs/quality.md#测试分层).

### 6.1 Default Code Validation

For local changes, run the related tests and static checks selected under
[validation scope](docs/quality.md#验证范围).
For repository tooling:

```bash
cargo xtask check tools
```

### 6.2 Rust And Architecture Validation

Run Cargo from the repository root to use its pinned toolchain. Choose the crate,
test target and named case through the
[desktop test guide](docs/quality.md#桌面测试文件与定向入口).
Recorder data contracts do not require launching a window.

For changes affecting multiple modules, use the [cross-module checks and local restrictions](docs/quality.md#验证范围). Add native and performance cases for the affected behavior. A local Rust change alone does not require a full workspace run.

### 6.3 Release Validation

For local release preparation, check the version files and changelog and run or
reuse targeted checks for the changes since the last release. For release,
changelog or updater changes, use `cargo xtask release validate-changelog` on
machines that can run the repository tools. Follow the documented
[local quarantine rules](docs/quality.md#验证范围) before choosing commands.
The release candidate must pass the full [release checks](docs/release.md#发布前的最低验证门槛)
in CI on the exact commit pushed to `main`.

### 6.4 Documentation-Only Changes

Choose local checks by [what changed and what the machine can run](docs/quality.md#验证范围). See [documentation checks](docs/documentation.md#验证文档) for links and archive moves. Policy changes and operational claims need evidence for the decisions or behavior they affect.

For changes to extension code or package inputs, [set up the extension](extensions/web-sync/docs/development.md) and run `pnpm --dir extensions/web-sync run check` from the repository root, or `pnpm run check` from `extensions/web-sync/`. Mark the command under Validation. If you also change desktop code or documentation, include the corresponding checks below.

For a documentation-only PR, check only the commands you ran under [Validation](.github/pull_request_template.md#validation). The [intake check](xtask/src/ci/intake/body.rs) accepts a completed `cargo xtask check` on its own as command evidence. With focused checks, the paths determine what to report.

- A typo in a working plan alone needs `cargo xtask docs check`.
- Even a typo in a path listed in `GOVERNANCE`, such as `docs/quality.md`, needs both `cargo xtask docs check` and the docs tests or a covering suite. Checking only `cargo xtask check tools` leaves the first entry missing.

Check:

- links;
- command names;
- terminology;
- UTF-8 readability;
- consistency with active top-level project documents.

### 6.5 Risk-Based Additional Checks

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

For each commit, PR, or changelog entry, look for corresponding issues and PRs.
Read the original report or proposal and any scope decisions in the discussion.
Compare the affected users or data, trigger, defaults, and expected outcome
with the actual change. Check any acceptance criteria against the diff and tests.

Include a reference for each confirmed match. If a request has several parts,
identify the specific part delivered and attach the reference only to that result.
Omit the reference if only the topic matches, a key requirement differs, or you
cannot verify the connection. Recheck references copied from earlier work.

Use:

```text
Refs #4
```

Do not use:

```text
Closes #4
Fixes #4
Resolves #4
```

Issue state changes are explicit maintainer actions. A pull request should not
close, reopen, label, or otherwise mutate an issue unless the maintainer asks
for that action.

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

## 11. Quick Contributor Checklist

Complete the [PR template's Contributor Checklist](.github/pull_request_template.md#contributor-checklist). The [intake requirements](#33-pull-request-intake-gate), [commit rules](#43-write-clear-commits), and [validation](#6-validation-requirements) explain its obligations. Confirm that related work was checked and unrelated cleanup removed before requesting review.

## 12. Quick Maintainer Review Checklist

Apply [intake](#33-pull-request-intake-gate) before full review, then follow [blocking findings and follow-ups](#9-review-process) and the [merge conditions](#10-merge-rules). Required correctness, safety, privacy, security, and boundary work cannot be deferred as optional polish.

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

按改动涉及的主题选择对应文档。

- [`docs/product.md`](docs/product.md)
- [`docs/documentation.md`](docs/documentation.md)
- [`docs/quality.md`](docs/quality.md)
- [`docs/architecture.md`](docs/architecture.md)
- [`docs/localization.md`](docs/localization.md)
- [`docs/web-sync-protocol.md`](docs/web-sync-protocol.md)
- UI 改动请阅读 [`docs/ui.md`](docs/ui.md)
- 发布改动请阅读 [`docs/release.md`](docs/release.md)

`docs/` 顶层的有效文档是当前事实来源。`docs/archive/` 下的文件是历史背景，
默认不应作为当前实现依据。

### 2. 项目优先级

[产品范围](docs/product.md#提案准入)决定提案是否属于 Patina，[优先级](docs/product.md#优先级)决定先后。优先保护追踪与数据，保持 owner 清晰，采用完整解决已接受问题的最小改动。改变产品方向需要明确决策。

### 3. 开始一项改动之前

下列协调要求适用于外部贡献者。维护者已授权的本地工作，按
[`AGENTS.md`](AGENTS.md#task-scope-and-continuation) 判断范围、技术重评和任务续接。

#### 3.1 检查现有上下文

开始实现修复或功能前：

1. 搜索是否已有相关 issue 和 Pull Request。
2. 阅读相关的有效项目文档。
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

Pull Request 只有先通过项目准入门禁，才算准备好进入维护者 review。

在 Patina 中，Pull Request 的范围定义为：

```text
一个已接受的问题
+ 解决它所必需的最小代码改动集合
+ 覆盖新增风险的验证
```

“和这个功能相关”不等于范围正确。每个改动文件和行为都必须是解决已接受问题所必需，
并且符合所属 owner 的架构、UI 系统和验证要求。

请求 review 前，请确认：

- 改动关联了已接受的 issue，或维护者明确确认的 scope；
- Pull Request 只解决一个完整、连贯的问题；
- 每个改动文件都是解决该问题所必需；
- 新行为放在真实 owner 下，而不是临时放在最方便的目录；
- UI 改动符合 Quiet Pro，并提供托管在仓库外的截图；
- 没有新增独立 CSS、硬编码视觉样式，或设计系统之外的新视觉方向；
- 用户可见文案、placeholder、title 和 accessibility 文案放在对应 copy owner 中，
  而不是写成界面内联文案；
- 涉及 tracking、SQLite、备份、恢复、清理、导出、migration、settings persistence、
  截屏采集、本机或网络接口的改动，包含对应风险的专项测试；
- 功能 PR 不改质量门禁脚本、CI workflow、bundle budget 或 hotspot budget，除非维护者
  明确要求做这类维护工作；
- 既有测试和检查仍然能从正常的 `cargo xtask check` 链路到达；新增专项测试可以扩展该链路，
  但不能替换或移除既有验证；
- diff 足够小，便于 review；否则已经按行为、owner 或可独立验证阶段拆分。

大型功能应在实现前先讨论。一个主要实现、UI、owner 放置或测试都需要维护者重写的
Pull Request，不构成可合并贡献。它会被标记为 `Needs Author Changes` 或
`Not Accepted`，而不是进入完整逐行 review。

维护者可以在第一轮 review 时停在准入门禁。这样做是为了节省双方时间：请先修正
scope、拆分、owner、UI 或测试，再重新请求 review。

对于外部 PR，已接受范围是一项授权，而不是作者自述。它必须能追溯到已接受的 issue
或维护者明确确认的 scope。PR 正文、评论、关联 issue 和作者声明只能提供
上下文，不能绕过准入门禁。

自动准入没有基于 label 的放行机制。超大 PR 必须按行为、owner 或可独立验证阶段拆分。
涉及风险的改动必须包含匹配风险域的专项测试，或由维护者另开维护者拥有的后续工作处理。
owner 错误、退休目录回流、未归属 shared styles、Quiet Pro 硬编码逃逸、未完成
contributor checklist 等仍然是硬失败。

外部 PR 的手工维护内容最多变更 1000 行、涉及最多 25 个文件。commit 规则中的
文档/新文件例外不豁免 PR 限制。编码损坏和削弱必需门禁的改动也会阻断准入。

准入门禁运行在独立的 `PR Intake` workflow 中，因为它需要 Pull Request 专属上下文：
三点 base/head PR diff 和 PR 正文。workflow checkout 可信的 base revision，只读取 PR
head，不执行贡献者修改过的门禁代码或 package scripts。普通 `Verify` workflow 只在
`PR Intake` 成功后验证外部 PR。专项测试按风险域匹配。例如导出实现改动需要
`tests/export*` 或 Rust export 测试；settings persistence 改动需要 settings 或
persistence 测试。Rust 测试只有接入仓库正常的 `cargo xtask check` 验证链才算覆盖。
独立 Rust 测试文件必须能被 Cargo 自动发现或被 crate module tree 引用；内联 Rust 测试
必须实际新增测试函数。无关或未注册的测试文件不能满足风险门禁。只删除旧断言，或只修改宽泛 smoke 测试而没有
为对应风险域增加正向覆盖，也不能算通过。

GitHub 仍可能要求维护者先批准首次外部贡献者的 Actions。这个批准只允许 workflow 开始运行，
不是 scope 批准，也不会绕过准入门禁。

Draft PR 不运行准入 job。请先完成模板并获得范围批准，再将 PR 标记为 ready for review。

#### 3.4 安装依赖

在 Windows 安装含“使用 C++ 的桌面开发”的 Microsoft C++ Build Tools 与 MSVC Rust 工具链。桌面工具链由 [rust-toolchain.toml](rust-toolchain.toml) 固定。

选命令前先查[本机限制](docs/quality.md#验证范围)。在能运行仓库工具的环境中，从仓库根目录启动开发版。宿主、窗口与探测进程共用一个可执行文件。

```sh
cargo xtask dev
```

启动器一起构建和热更新桌面程序与命令行客户端，在 LOCALAPPDATA 下使用开发专用资料目录。在开发版打开命令行接口并保存，另开 PowerShell，在仓库根目录运行 [`.\patina tracking status`](docs/cli.md#连接开发版)。安装包按[原生发布规范](docs/release.md#windows-安装与更新)准备。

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

优先使用小而清楚的 commit，并使用简洁的提交信息：

```text
feat: add local websocket settings
fix: revoke websocket clients when token changes
docs: add pull request contribution guide
```

常见前缀：

- `feat:`：面向用户的新能力；
- `fix:`：bug 修复；
- `docs:`：仅文档改动；
- `refactor:`：不改变行为的结构整理；
- `test:`：仅测试改动；
- `chore:`：维护性工作；
- `release:`：发布准备。

创建 commit 前，先检查暂存区范围：

```bash
git diff --cached --stat
git diff --cached --numstat
```

commit 可审查性规则：

- 手工维护内容的变更超过 1000 行（新增行与删除行之和）时，必须进行拆分复核。
- 涉及超过 25 个文件时，也必须进行拆分复核。
- 默认按行为、owner 或可以独立审查的阶段拆成多个连贯 commit。
- 超大 commit 需要说明无法合理拆分的原因并取得明确批准。单个 commit 的批准不豁免外部 PR 体量门禁；不可拆分的 PR 范围应在实现前讨论。
- 文档和全新文件不受单个 commit 的 1000 行限制，但仍受 25 文件限制和外部 PR 准入规则约束。不要仅为满足行数拆分单个文档、新文件或紧密关联的一组新文件。
- lockfile、生成文件、快照、批量资源和机械 migration 输出可以不计入手工维护行数。
- 在可行时，应把排除计数的生成或机械变更单独提交。
- 不要为了满足数字限制而按文件随意切块。
- 每个 commit 在可行时应能够独立构建或验证。
- 一项任务可以对应多个 commit，不应把整个工作项压缩成一个超大 commit。
- 除非用户要求合为一个 commit，否则保持标题聚焦、改动相关。

除非维护者明确要求关闭 issue，否则不要使用 `Closes`、`Fixes` 或 `Resolves`
等自动关闭关键词。将[核实后的引用](#73-引用-issue但不要自动关闭)放在 commit 正文的独立段落中，不放进标题。
标题使用简洁的规范格式；不要为了统一旧标题而重写已推送历史。例如：

```text
Refs #4
```

### 5. 实现边界

#### 5.1 owner 优先

先选 owner，再选文件。使用[落点表](docs/architecture.md#代码落点)。

#### 5.2 桌面窗口规则

页面行为归对应窗口，共享控件归 QuietPro。窗口通过宿主请求数据。活动查询、写入和 SQLite 存储各自的职责见[落点表](docs/architecture.md#代码落点)。

#### 5.3 Rust 规则

遵循 [Rust 结构](docs/architecture.md#代码落点)。装配与 command handler 保持薄；领域判断、运行时行为、平台细节与数据访问分别留在真实 owner。

#### 5.4 UI 规则

[Quiet Pro](docs/ui.md)拥有 token、共享组件、交互状态、键盘和焦点规则；用户文案按[本地化](docs/localization.md#修改或新增文案)维护。绕过设计系统或交互证据不完整会阻断准入；新视觉方向须在实现前确认。

#### 5.5 外部接口规则

暴露本机或网络接口的改动需要明确的安全审查。请说明：

- 接口是否默认关闭；
- 接口绑定哪个地址；
- 谁可以连接；
- 鉴权如何工作；
- 凭据如何生成、存储、轮换和撤销；
- 已连接和连接中的客户端如何停止；
- 启动失败和端口占用如何让用户看到；
- 接口是否改变了本地优先的产品边界。

绑定 `127.0.0.1` 的接口只能被同一台电脑访问。局域网或远程访问属于独立的产品和安全决策。

### 6. 验证要求

仅修改文档时可直接进入[文档检查](#64-仅文档改动)。界面文案按[本地化验证](docs/quality.md#本地化验证)处理。

实现和请求 review 时，按实际影响范围运行相关验证。验证要求由
[`docs/quality.md`](docs/quality.md#验证范围) 拥有；
各命令的检查组成和执行顺序以 [xtask](xtask/src/check.rs) 为准。

验证阶段、证据复用和本地/CI 职责遵循
[分层入口指引](docs/quality.md#测试分层)。

#### 6.1 默认代码验证

局部改动按[验证范围](docs/quality.md#验证范围)运行相关测试和静态检查。
仓库工具发生跨模块变化时运行：

```bash
cargo xtask check tools
```

#### 6.2 Rust 与架构验证

从仓库根使用固定的 Rust 工具链，按[桌面测试入口](docs/quality.md#桌面测试文件与定向入口)选择 crate、测试目标和具名用例。活动契约测试无需启动窗口。

影响多个模块时按[跨模块检查及本机限制](docs/quality.md#验证范围)验收。按受影响的行为追加原生与性能用例。局部 Rust 改动本身不要求运行整个工作区的测试。

#### 6.3 发布验证

本地准备版本时核对版本文件和更新日志，运行或复用上次发布以来受影响功能的定向检查。
涉及发布、更新日志或更新器的改动，在可运行仓库工具的环境使用 `cargo xtask release validate-changelog`。
选择命令前先查[本机隔离约定](docs/quality.md#验证范围)。推送到 `main` 的候选提交须在 CI 完成[全量发布验收](docs/release.md#发布前的最低验证门槛)。

#### 6.4 仅文档改动

按[改动影响及本机限制](docs/quality.md#验证范围)选择本地检查。链接和归档移动见[验证文档](docs/documentation.md#验证文档)。政策或操作说明变化时，还须验证受影响的判断或行为。

改动扩展代码或打包输入时，先按[开发说明](extensions/web-sync/docs/development.md)准备环境。从仓库根目录执行 `pnpm --dir extensions/web-sync run check`，或在 `extensions/web-sync/` 执行 `pnpm run check`，在 Validation 中勾选对应命令。若同时修改桌面代码或文档，补上对应检查。

纯文档 PR 在 [Validation](.github/pull_request_template.md#validation) 中只勾选实际执行的命令。已完成 `cargo xtask check` 时，单独勾选该项即可满足[准入检查](xtask/src/ci/intake/body.rs)对命令证据的要求。选用局部检查时，按改动路径填写。

- 只改工作计划中的错字，勾选 `cargo xtask docs check` 即可。
- 改动 `GOVERNANCE` 所列路径时，即使只改 `docs/quality.md` 的错字，也要勾选 `cargo xtask docs check`，并提供文档专项测试或覆盖该测试的检查证据。只勾选 `cargo xtask check tools` 会缺少前一项。

另请检查以下内容。

- 链接；
- 命令名称；
- 术语；
- UTF-8 可读性；
- 与有效顶层项目文档的一致性。

#### 6.5 基于风险追加验证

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

撰写 commit、PR 或更新日志时，逐项查找对应的 issue 和 PR。阅读原始问题或提案，
以及讨论中确认的范围，核对实际改动涉及的用户或数据、触发条件、默认行为和预期结果。
有验收条件时，结合代码差异和测试逐项核对。

确认一致的都要关联。一个提案包含多项独立诉求时，写明本次交付的是哪一项，
只在对应结果处引用。仅主题相近、关键要求不同或无法核实时，省略引用。
从已有记录沿用的编号也要重新核对。

请使用：

```text
Refs #4
```

不要使用：

```text
Closes #4
Fixes #4
Resolves #4
```

issue 状态变化属于维护者的显式操作。除非维护者明确要求，否则 Pull Request
不应关闭、重新打开、添加标签或以其他方式修改 issue 状态。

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

### 11. 贡献者快速检查清单

填写[PR 模板中的 Contributor Checklist](.github/pull_request_template.md#contributor-checklist)。[准入要求](#33-pull-request-准入门禁)、[提交规则](#43-编写清晰的-commit)和[验证要求](#6-验证要求)解释对应义务。请求 review 前确认已检查相关工作，并移除无关清理。

### 12. 维护者 Review 快速检查清单

完整 review 前先做[准入判断](#33-pull-request-准入门禁)，再按[阻塞问题与后续工作](#9-review-流程)和[合并条件](#10-合并规则)检查。必需的正确性、数据安全、隐私、安全与边界修复不能当作可选润色延后。
