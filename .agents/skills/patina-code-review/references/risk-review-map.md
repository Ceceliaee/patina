# Reviewing Patina failure paths

Choose the row matching the changed behavior. Follow the linked entry to its current consumers and check who can observe a failure.

| Change | What could go wrong | Discriminating evidence |
|---|---|---|
| [Tracking](../../../../crates/activity/src/engine/tracking/) | A lock, sleep or exit closes a session twice or at the wrong time. | Replay the transition and inspect committed intervals. |
| [Persistence and recovery](../../../../docs/architecture.md#备份与恢复) | A rejected archive, interrupted replacement, merge or cleanup changes the wrong profile or loses data. | Use disposable data. Check rollback, identity remapping, repeat import and settings after failure. |
| [Desktop requests](../../../../apps/patina/src/requests.rs) | A second dispatch path bypasses caller checks. Main and Mini share a process. | Locate the operation's actual authorization rule. Exercise legitimate and denied callers, stale handles and wrong instances where relevant. |
| [CLI](../../../../docs/cli.md) | A valid digest hides a changed preview, a partial commit looks like total failure or a lost reply triggers a retry. | Compare resolved changes against the approved preview. Inspect readback after conflicts or loss. |
| [Web Sync](../../../../docs/web-sync-protocol.md) and external interfaces | Logs, errors or stop messages expose private fields. Optional data exceeds a wire limit. | Check consent off, revocation, rejected credentials and emitted bytes with synthetic Unicode input at each relevant boundary. |
| [Compatibility](../../../../docs/release.md#旧备份读取器的丢弃窗口) | A supported reader, client or upgrader breaks. | Use a released-format fixture and an incompatible counterpart. Verify both acceptance and safe rejection. |
| [Window lifecycle](../../../../docs/architecture.md#窗口与常驻进程) | Late work overwrites a newer view or closes a reopened window. | Force interleaving across close, reopen and cancellation. Observe the consumer and cleanup even after partial setup failure. |
| [Performance](../../../../docs/quality.md#性能与资源生命周期) | A faster first result hides growing background work. | Compare equivalent profiles and real content readiness. Separate resident and window processes across interaction and idle. |

For changed tests, trace registration, feature gates and the selected case. A source scan can enforce a static rule. Runtime protection needs an assertion on the actual request, worker, control or stored result. Check the counterexample through that route. A private helper passing, a fixed sleep, compilation or zero matched cases leaves the behavior unverified.

Weigh reachability and impact. Reserve P0 for broadly catastrophic failures, P1 for serious correctness, data or permission risks, P2 for consequential bounded defects and P3 for smaller actionable faults. Exclude style preferences and scenarios blocked by current guards.
