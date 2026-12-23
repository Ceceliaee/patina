# 远程推送使用文档

本指南帮助用户把 Patina 当前状态推送到自己的接收端，并确认连接是否工作。它不传历史记录，不是数据库同步。开发接收端请查[协议参考](./remote-status-protocol.md)；部署示例请查 [Worker README](../../examples/remote-status-bridge-worker/README.md)。

[适用范围](#1-功能定位) · [公开留存](#公开展示与留存) · [开启方式](#开启方式) · [部署示例](#部署示例接收端) · [确认成功](#确认连接与快照) · [排障](#13-排障)

## 公开展示与留存

**此示例用于公开状态展示。** Token 只保护 `/ws` 上传鉴权；`/state` 无读取鉴权且允许跨域读取。最新状态包含机器标识、应用名称、图标与时间戳。关闭 Patina 推送或断开连接不会删除远端状态，离线标记也不是删除；示例没有自动过期删除或清理接口。仅供自己读取的需求需要另行实现读取鉴权；需要删除留存数据时，应通过 Cloudflare 的存储管理能力处理并核实结果。

示例使用 Durable Object 持久化每台机器的最新状态，并在实例恢复时读取；不保存历史序列，不使用独立 D1 或 KV。部署前需要可部署 Worker 和 Durable Object 的 Cloudflare 账号，账号权限、服务限制与费用以所用账号为准。

<a id="1-功能定位"></a>

## 功能定位

远程推送把本机当前追踪状态发到用户自己的 `WebSocket` 服务，比如 Cloudflare Worker。

这条链路只发当前状态，不发历史记录，也不直接接入远端数据库。本项目只负责 `Windows -> Worker` 这一段。Worker 后面要怎么转发到网页或别的展示系统，由 Worker 项目自己处理。

它不会替代现有能力：

- 网页记录仍通过本机 HTTP 浏览器桥接链路处理。
- 本地 SQLite 仍是 Patina 历史记录、设置、备份和恢复的主数据源。

<a id="2-适用场景"></a>

## 适用场景

适合这些场景：

- 在公网屏幕上只读展示当前正在使用的应用。
- 多台 Windows 机器分别推送状态，由同一个 Worker 汇总后展示。
- 希望外部系统只知道当前状态，不拿到本地历史记录。

它不解决这些问题：

- 同步历史时间记录。
- 跨设备合并本地数据库。
- 远端恢复、补历史或做团队报表。

<a id="3-开启方式"></a>

## 开启方式

先准备接收端。使用[示例 Worker](#部署示例接收端)前，请确认可以[公开展示并保留最新状态](#公开展示与留存)。

1. 在 Patina 的「设置 → 服务」中打开默认关闭的「远程推送」，展开配置项。
2. 填写「接收地址」。示例使用 `wss://<your-worker-host>/ws`，请换成自己的主机名。
3. 核对两端的 Token。若原值为空，Patina 会在打开开关时生成一个。将生成的值配置到接收端，或在 Patina 填入接收端已有的值。「本机标识」由 Patina 自动生成并保存，只供查看和核对。
4. 点击「保存」，再到接收端[确认本机的新快照](#确认连接与快照)。

## 部署示例接收端

按 [Worker 部署说明](../../examples/remote-status-bridge-worker/README.md#部署)部署接收端，配置上传密钥 `REMOTE_STATUS_BRIDGE_TOKEN`，再按[开启方式](#开启方式)设置 Patina。

## 确认连接与快照

保存后，读取示例的 [`/state` 响应](../../examples/remote-status-bridge-worker/README.md#122-http-路由示例)，找到 `machineId` 与「本机标识」相同的一项。等应用切换或[下一次心跳](./remote-status-protocol.md#7-发送时机)后再读一次，确认 `lastReceivedAtMs` 增大。机器列表可能保留旧快照，WebSocket 升级成功也只说明握手通过。

关闭开关并保存后，Patina 停止推送。示例仍[公开保留最新状态](#公开展示与留存)。

<a id="13-排障"></a>

## 排障

**无法保存。** 启用期间，空地址、`https://` 地址、带 `#` 片段的地址或空 Token 都会阻止普通保存和退出前保存。继续编辑，填入有主机名且无片段的 `ws://` 或 `wss://` 地址和非空 Token，公网使用 `wss://`。暂时不启用时，关闭开关后再保存其他改动。

**已保存，Worker 没收到连接。** 核对主机名和 `/ws` 路径，检查网络能否访问该 Worker，以及 Worker 是否支持 [WebSocket 升级](../../examples/remote-status-bridge-worker/README.md#123-websocket-握手示例)。

**已连接，快照缺失或接收时间没变。** 检查双方 Token 是否一致、Worker 是否返回合法的 `{"type":"auth-ok"}`，以及是否按 `machineId` 保存新快照和接收时间。排查时不要记录或输出 Token。

**保存后没有重新握手。** 远程推送配置未变时，保存不会重启已有连接任务。保持启用，修改接收地址或 Token 并保存后，Patina 会停止旧任务并按新配置连接。连接中断或鉴权失败后会[自动重试](./remote-status-protocol.md#9-重连行为)。

Worker 只看到机器离线：

- 检查 Worker 的离线阈值是否短于 60 秒心跳。
- 推荐使用 150 到 180 秒作为离线阈值。
- 检查 Worker 是否按 `machineId` 更新最后接收时间。

图标丢失：

- 先核对[图标发送规则](./remote-status-protocol.md#6-图标发送规则)：本机没有可用图标时会发送 `png:none` 与 `iconData: null`，重连不会凭空补出图标。
- 核对同一台机器的 `iconHash`。未重发图标时，示例只复用与当前哈希相符的缓存。换应用后仍显示旧图标时，请确认已部署[新版示例](../../examples/remote-status-bridge-worker/README.md#部署)。
- Worker 冷启动或实例切换后，等待 Patina 重连首帧提供当前可用图标。

## 接收端参考入口

以下入口保留原使用文档的章节锚点，完整内容已归到对应参考，避免两处维护同一消息。

<a id="4-worker-侧最低要求"></a>

- [4. Worker 侧最低要求](./remote-status-protocol.md#4-worker-侧最低要求)

<a id="5-快照消息"></a>

- [5. 快照消息](./remote-status-protocol.md#5-快照消息)

<a id="6-图标发送规则"></a>

- [6. 图标发送规则](./remote-status-protocol.md#6-图标发送规则)

<a id="7-发送时机"></a>

- [7. 发送时机](./remote-status-protocol.md#7-发送时机)

<a id="8-worker-离线判定"></a>

- [8. Worker 离线判定](./remote-status-protocol.md#8-worker-离线判定)

<a id="9-重连行为"></a>

- [9. 重连行为](./remote-status-protocol.md#9-重连行为)

<a id="10-worker-状态建议"></a>

- [10. Worker 状态建议](./remote-status-protocol.md#10-worker-状态建议)

<a id="11-安全边界"></a>

- [11. 安全边界](./remote-status-protocol.md#11-安全边界)

<a id="12-示例-worker-接口"></a>

- [12. 示例 Worker 接口](../../examples/remote-status-bridge-worker/README.md#12-示例-worker-接口)

<a id="121-路由总览"></a>

- [12.1 路由总览](../../examples/remote-status-bridge-worker/README.md#121-路由总览)

<a id="122-http-路由示例"></a>

- [12.2 HTTP 路由示例](../../examples/remote-status-bridge-worker/README.md#122-http-路由示例)

<a id="123-websocket-握手示例"></a>

- [12.3 WebSocket 握手示例](../../examples/remote-status-bridge-worker/README.md#123-websocket-握手示例)

<a id="124-websocket-消息示例"></a>

- [12.4 WebSocket 消息示例](../../examples/remote-status-bridge-worker/README.md#124-websocket-消息示例)
