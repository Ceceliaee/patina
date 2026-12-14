# 后台切窗时等待光标的排查与修复

2026-12-13 · 本地修复与定向验收完成，已归档。基线为 `d7512333d99c`，候选为同一提交上包含本次修复的工作树。

**后台探测启动触发了 Windows 的应用启动光标。** 改前 5 次间隔切窗都出现蓝圈，改后同样 5 次切窗仍启动名称探测，均未出现蓝圈。原先反馈的点击无响应在本次环境中没有复现。

## 从用户操作推导修复位置

切换窗口时，用户需要立即操作目标应用。Patina 在[写入活动会话](../../crates/activity/src/engine/tracking/active_session.rs)后补全名称与图标，这些工作不应改变其他窗口的光标。名称和图标进程各自空闲 3 秒后退出。延长驻留时间只能减少启动次数，无法保证每次启动都不干扰用户。

[桌面入口](../../apps/patina/src/main.rs)将共享的 `patina.exe` 声明为 GUI 程序。[原生探测](../../crates/windows-integration/src/windows/native_probe/worker.rs)不打开主窗口，仍会受到 Windows 启动反馈的影响。[`CREATE_NO_WINDOW`](https://learn.microsoft.com/en-us/windows/win32/procthread/process-creation-flags) 只适用于控制台程序。修复在创建探测进程时通过 [`STARTUPINFO.dwFlags`](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/ns-processthreadsapi-startupinfow) 关闭启动反馈，保留原有采样频率、进程隔离和回收时机。

## 已有证据

- [x] 维护者在本机复现了 Patina 后台运行时切换窗口出现蓝圈。
- [x] 复核反馈方标注为 v2.1.5 的约 150 秒采样。2,776 个采样点中有 456 个为忙碌。9 个短时 Patina 进程的存活区间覆盖 455 个忙碌点，余下 1 个在进程首次消失的采样点。原始记录合并了两类光标，缺少完整的角色和点击事件。
- [x] 核对[角色分派](../../apps/patina/src/lib.rs)及界面进程身份。首次转圈早于界面进程启动，三次切回 Patina 的界面 PID 相同。连续忙碌期间前台 PID 仍有 12 次变化。

## 一、基线与测量

- [x] 核实环境。本机没有可由测试入口启动的独立交互会话。经维护者明确授权，临时独占当前 Windows 11 24H2 桌面约 108 秒，使用系统默认光标，暂时暂停日常版追踪。两组运行同一调试配置的真实 GUI 程序，分别使用临时资料，无前台模拟数据。结束后已核实追踪恢复、原实例保持运行。
- [x] 用同一单调时钟约每 32 ms 记录前台 PID、父子进程和角色，沿进程树识别嵌套 Shell。通过 [`GetCursorInfo`](https://learn.microsoft.com/en-us/windows/win32/api/winuser/ns-winuser-cursorinfo) 分开记录可见的 [`IDC_APPSTARTING` 与 `IDC_WAIT`](https://learn.microsoft.com/en-us/windows/win32/menurc/about-cursors)。改前、改后各 1,247 帧，最大采样间隔 47 ms。表中时长按相邻采样点估算，极短事件可能漏采。
- [x] 对比无测试宿主、后台冷启动、同一进程内快速切换和主动打开主窗口。全程使用预先打开的自有窗口，先验证鼠标落点。每次间隔约 5.2 秒，核对上一个名称进程已退出，再切换窗口。
- [x] 用系统鼠标输入路径向测试窗口发出编号点击。记录发出、收到、重绘和桌面合成同步完成时刻。每次切换后约 0.67 秒和 1.72 秒追加点击，覆盖改前的蓝圈时段。

| 场景 | 改前 | 修复后 |
| --- | --- | --- |
| 5 次间隔切窗 | 5 次新建名称进程，5 次启动光标，分别约 3,031、3,000、3,000、3,000、3,032 ms | 5 次新建名称进程，启动光标 0 次 |
| 快速切回 | 复用同一名称进程，上一轮启动光标仍可见 | 复用同一名称进程，无启动光标 |
| 由托盘命令打开主窗口，再次唤出 | 界面进程复用，开窗时与既有蓝圈重叠 | 首次打开出现两段约 94、31 ms 的启动光标，再次唤出复用同一界面进程 |
| 活动记录 | 9 条测试窗口记录均正常结束 | 同样 9 条均正常结束，主程序名称与图标可用 |

无测试宿主时 445 帧均为普通箭头。以上各组均未捕获 `IDC_WAIT`。修复保留用户主动打开窗口时的系统反馈。自建测试窗口没有内嵌产品名称和图标，前后均未得到对应名称，元数据成功路径另用具备资源的系统程序验证。

## 二、单变量对照

- [x] 在主窗口和 Mini 均未打开的情况下复现。改前首次切换同时新建名称与图标进程，随后 4 次仅新建名称进程，均出现启动光标。
- [x] 使用同一 GUI 映像、名称角色、系统程序名称请求和退出策略。A 组使用默认反馈，B 组仅增加 `STARTF_FORCEOFFFEEDBACK`。控制台测试宿主最初两组均未触发蓝圈，未将这次阴性结果计为修复成功。
- [x] 用 GUI 子系统测试宿主复测。子进程用 [`GetStartupInfoW`](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getstartupinfow) 回读，A、B 组分别为 `0x5100` 和 `0x5180`。10 次名称结果均非空且相同，进程均正常退出。
- [x] 交替执行 5 对冷启动。A 组 5 次均捕获启动光标，B 组 5 次均只捕获普通箭头。该结果将后台蓝圈定位到启动反馈。空闲期限与显示时长的关联取决于进程生命周期，不能将 3 秒视为系统光标的固定期限。

## 三、实现与失败路径

- [x] 在 [`ProbeProcess::spawn_owned`](../../crates/windows-integration/src/windows/native_probe/process.rs) 统一处理前台、名称、图标、媒体、音频和一次性 Shell。用户主动开窗及更新安装沿用原有反馈策略。
- [x] [仓库工具链](../../rust-toolchain.toml)固定为 Rust 1.100.1，其 [`CommandExt::startupinfo_force_feedback`](https://doc.rust-lang.org/std/os/windows/process/trait.CommandExt.html#tymethod.startupinfo_force_feedback) 仍要求 nightly。[启动器](../../crates/windows-integration/src/windows/native_probe/process/launch.rs)调用 [`CreateProcessW`](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-createprocessw)，将关闭反馈和保留标准流的标志写入启动信息。
- [x] 保留 Unicode 路径和[异常记录](../../crates/windows-integration/src/windows/native_probe/fault.rs)专属环境变量。用[继承清单](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-updateprocthreadattribute)只传入子侧标准流。[并发创建保护](../../crates/windows-integration/src/windows/process.rs)覆盖开窗、重启及更新安装。后台安装在取得创建权后复查用户是否仍处于空闲状态。
- [x] 保留首次请求前纳入 Job、[退出观察](../../crates/windows-integration/src/windows/native_probe/process/exit.rs)及旧进程和通信线程确认回收后再替换的约束。缺失程序仍归入启动错误。
- [x] [故障用例](../../crates/windows-integration/src/windows/native_probe/acceptance.rs)覆盖创建失败、部分初始化、超时、异常退出、宿主退出和恢复。100 轮故障回收后句柄从 122 到 124，线程维持 5 条，符合原有预算。保留六种角色的启动标志断言，移除临时对照代码。

## 四、验收与归档

- [x] 受影响模块的格式、编译和 Clippy 通过。Windows 探测与并发创建单元测试 10 项通过，包括 Unicode 环境、并发继承、管道关闭和断管。新增标志断言在改前名称进程上失败，改后纳入[探测生命周期](../../apps/patina/tests/native_probe.rs)，该目标 2 项均通过。
- [x] [空闲回收](../../apps/patina/tests/resources.rs)具名用例 `idle_metadata_workers_release_resources_and_serve_the_first_new_request` 改前、改后均通过。名称及图标正常释放，后续首个请求结果一致，前台进程复用。
- [x] 候选通过第一节的实际切窗验收和[并发启动、界面崩溃与重开](../../apps/patina/tests/lifecycle.rs)具名用例。测试程序来自 Cargo 目标目录，改前与候选 `patina.exe` 的 SHA-256 前 12 位分别为 `cbeee452554c` 和 `ea532f129500`。
- [x] 核对每次点击的时序。改前蓝圈期间的 10 次追加点击全部收到，最慢约 11.4 ms 收到、27.8 ms 完成桌面合成同步。未复现秒级输入停顿，不能推断反馈方机器上的点击问题已经解决。
- [x] 分别记录光标与输入结论。若后续出现实际漏收或延迟，按输入发出、窗口接收和重绘三段另查。
- [x] 恢复日常追踪并核实未残留测试实例或登录项。已将长期行为写入[原生探测的隔离与回收](../architecture.md#原生探测的隔离与回收)，核对 UTF-8、链接和归档入站引用。

| 点击样本 | 收到 / 发出 | 发出至收到，中位数 / 最大值 | 收到至合成同步完成，中位数 / 最大值 |
| --- | --- | --- | --- |
| 无测试宿主 | 6 / 6 | 9.2 / 21.9 ms | 16.5 / 21.7 ms |
| 改前 | 19 / 19 | 10.0 / 25.9 ms | 16.2 / 21.9 ms |
| 修复后 | 19 / 19 | 9.8 / 24.8 ms | 16.8 / 27.3 ms |

表中未计入一次定位点击。合成同步以测试窗口完成重绘后 `DwmFlush` 返回为准，未测量显示器物理延迟。短样本用于发现漏收和明显停顿，不用于评价细小性能差异。

按[本机限制](../quality.md#验证范围)跳过已有火绒 `Trojan/ShellLoader.gx` 隔离记录的目标及相关聚合命令，包括更新器库测试、`manual_review`、`cargo test-headless` 和 `cargo xtask`。已独立核对文档及归档引用。[Verify](../../.github/workflows/verify.yml) 负责相应的 CI 检查，本次未推送或触发远端运行。
