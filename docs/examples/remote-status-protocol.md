# 远程状态接收协议

本文供接收端开发者查询 Patina 的 WebSocket 鉴权、快照、图标、心跳和重连约定。用户配置见[使用指南](./remote-status-bridge.md)，示例部署与 HTTP 路由见[Worker README](../../examples/remote-status-bridge-worker/README.md)。本协议只传当前状态；本机浏览器网页采集另由 [Web Activity 协议](../web-sync-protocol.md)定义。

[鉴权](#4-worker-侧最低要求) · [快照字段](#5-快照消息) · [图标](#6-图标发送规则) · [心跳](#7-发送时机) · [离线](#8-worker-离线判定) · [重连](#9-重连行为) · [接收端状态](#10-worker-状态建议) · [安全](#11-安全边界)

<a id="4-worker-侧最低要求"></a>

## Worker 侧最低要求

接收端提供可升级到 WebSocket 的地址。连接后先收 `{"type":"auth","token":"…"}`，以 `{"type":"auth-ok"}` 或 `{"type":"auth-failed"}` 回应。Patina 在鉴权成功后才发送快照，等待期间只保留最新采样。接收端发送 `{"type":"ping"}` 时，Patina 回复 `{"type":"pong"}`。

<a id="5-快照消息"></a>

## 快照消息

[v1 快照样例](../../examples/remote-status-bridge-worker/fixtures/snapshot-v1.json)同时用于发送和接收测试。`presence` 表示本机追踪是否活跃，活跃为 `active`，其余为 `afk`。`offline` 只由接收端判断。

<a id="6-图标发送规则"></a>

## 图标发送规则

鉴权后首帧与图标哈希变化时传送可用的 PNG data URL，重连后不依赖旧缓存。`iconHash` 为 `png:` 加完整 data URL 的 UTF-8 字节的 CRC32，以八位小写十六进制表示。其余帧的 `iconData` 为 `null`，接收端也应兼容字段缺省。无图标时 `iconHash` 为 `png:none`。

<a id="7-发送时机"></a>

## 发送时机

鉴权成功后立即发送当前状态。活动状态、应用名或图标哈希变化时更新，否则每 60 秒发送一次心跳。`sampledAtMs` 是本机采样时间，单位为毫秒。

<a id="8-worker-离线判定"></a>

## Worker 离线判定

按每台机器最后一次收到快照的时间判定离线。建议容忍 150 至 180 秒的间隔。示例在超过 180 秒时标记离线，避免采样时钟偏差影响判定。

<a id="9-重连行为"></a>

## 重连行为

连接中断或鉴权失败后按[发送端退避策略](../../crates/activity/src/engine/remote_status_bridge/mod.rs)重试。重新鉴权后的首帧适用同一[图标规则](#6-图标发送规则)。

<a id="10-worker-状态建议"></a>

## Worker 状态建议

[接收端状态](../../examples/remote-status-bridge-worker/src/lib.rs)以 `machineId` 为键，记录当前快照与接收时间。快照省略图标或传入 `null` 时，只能复用同一台机器上哈希仍匹配的图标。哈希已变或为 `png:none` 时清空旧图标。

Worker 是否把当前状态持久化，取决于展示链路需求。内置示例通过 Durable Object 保持最新状态跨实例恢复；自定义接收端可以采用不同存储，但必须自行说明留存和清理行为。

<a id="11-安全边界"></a>

## 安全边界

Patina 在 `auth` 消息中发送设置里保存的 Token。它可以由客户端生成，也可以由用户填写。接收端须独立配置相同的值，见[开启方式](remote-status-bridge.md#开启方式)。

建议：

- Worker 只接受 `wss://` 连接。
- `Token` 使用足够长的随机字符串。
- Worker 不把令牌写进日志。
- Worker 对不合法消息直接关闭连接或忽略。
- Worker 不把 `iconData` 当作可信 HTML 渲染。

公开当前状态会暴露正在使用的应用名称。公开前与使用者确认显示范围。

## 实现与示例边界

发送端字段与时序由 [Rust bridge](../../crates/activity/src/engine/remote_status_bridge/mod.rs)实现。[示例 Worker](../../examples/remote-status-bridge-worker/src/cloudflare.rs)保存最新状态，读取旧版持久化快照时也会过滤与哈希不符的旧图标。已部署旧版的接收端需要更新后才有此行为。部署后仍需按[使用指南](./remote-status-bridge.md#确认连接与快照)验证。
