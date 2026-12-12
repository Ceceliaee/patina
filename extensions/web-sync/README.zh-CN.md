<div align="center">

# Patina Web Sync

Patina 的本地网页活动同步扩展。

[English](README.md) · 简体中文

![Targets](https://img.shields.io/badge/targets-Chromium%20%7C%20Firefox-4f6f8f)
![Manifest](https://img.shields.io/badge/manifest-v3-4f7f8f)
![Local first](https://img.shields.io/badge/data-local--first-5f7f68)
[![License](https://img.shields.io/badge/license-MIT-6f647a)](LICENSE)

</div>

<p align="center">
将当前网页发送给本机 Patina，用于补全桌面时间记录。
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme.zh-CN/hero-dark.png">
    <source media="(prefers-color-scheme: light)" srcset=".github/assets/readme.zh-CN/hero-light.png">
    <img src=".github/assets/readme.zh-CN/hero-light.png" alt="Patina Web Sync 设置页">
  </picture>
</p>

## 为什么需要 Patina Web Sync

Patina 可以自动记录前台应用，但浏览器通常只会显示为 Chrome、Edge 或 Firefox。Patina Web Sync 会补充当前页面的完整 URL、页面标题和网站图标，让浏览器时间记录不只停留在“正在使用浏览器”。

- 识别当前活动网页，把完整 URL、标题和网站图标信息同步给本机 Patina，使完整 URL 可以进入数据导出。
- 使用 Patina Settings 里的本机端口和 token 配对，不需要账号。
- 只连接 `127.0.0.1` 或 `localhost`，不连接云端服务。
- 在扩展弹出窗口和设置页里显示当前连接与同步状态。
- 在发送前跳过 Incognito/private/InPrivate 标签页。
- 保持扩展界面轻量，只承担浏览器侧伴生任务。

## 安装

Patina Web Sync 需要和 Patina 桌面应用配合使用。请先安装并打开 Patina。

选择所用浏览器，从对应扩展商店安装 Patina Web Sync：

<p align="center">
  <a href="https://chromewebstore.google.com/detail/patina-web-sync/gimdckblhckibmeklhemgccabmbnoemd"><img src=".github/assets/store-badges/chrome-web-store.png" alt="从 Chrome 应用商店安装 Patina Web Sync" height="36"></a>
  <a href="https://addons.mozilla.org/zh-CN/firefox/addon/patina-web-sync/"><img src=".github/assets/store-badges/firefox-add-ons.svg" alt="从 Firefox 附加组件安装 Patina Web Sync" height="36"></a>
  <a href="https://microsoftedge.microsoft.com/addons/detail/gogmlpjhbfjghilmpcciedplifdiibai"><img src=".github/assets/store-badges/edge-add-ons.png" alt="从 Microsoft Edge 加载项安装 Patina Web Sync" height="36"></a>
</p>

无法使用上述商店时，可前往 [GitHub Releases](https://github.com/Ceceliaee/patina-web-sync/releases/latest) 手动安装。

## 连接 Patina

1. 打开 Patina。
2. 在 Patina Settings 中启用 Web Sync。
3. 复制 Patina 显示的本机端口和 token。
4. 打开 Patina Web Sync 的扩展设置页。
5. 填入端口和 Token，选择「保存」或按 Enter。保存成功前，原设置继续生效。
6. 在当前聚焦的浏览器窗口打开普通 `http` 或 `https` 网页。扩展会自动同步。如需手动发送，请打开扩展弹窗，选择「同步当前页」。

使用新版配对界面时，「设置已保存」表示端口和 Token 已在本机保存。「已连接」表示 Patina 收到了网页信息，未报告记录变化。「已同步」表示 Patina 报告记录有变化。若提示「未匹配到前台浏览器」，请将浏览器窗口保持在前台。扩展设置页会保留尚未解决的连接错误，方便排查。

如需停止新请求，请清空任一项，保存后确认显示「已断开连接」。已发出的请求仍可能到达 Patina。**如果使用 0.2.1，请在浏览器里停用或卸载扩展来停止请求。** 该版本清空输入框后仍可能沿用旧配对。在 Patina 中关闭网页同步可阻止桌面端接收新记录。

当前源码支持简体中文、英语、俄语和西班牙语。语言选择立即保存，不会提交正在编辑的连接设置。浏览器管理页中的扩展描述跟随浏览器语言。

## 核心能力

### 活动网页同步

- 启动、切换标签页或窗口、网页变化、保存的配对变更以及定时刷新时，扩展会检查当前聚焦窗口里的活动标签页。
- 同步完整 URL 和可用的标题、网站图标信息。查询参数可能包含搜索词。Patina 可以导出具名记录的完整 URL，匿名记录不保留网页身份。
- Chromium 会发送本机浏览器客户端标识、浏览器类型和扩展版本，用于兼容与诊断；Firefox 仅在用户允许可选技术数据后发送这些字段。
- 只同步普通 `http` / `https` 页面；浏览器内部页面不会作为网页活动同步。

### 本机配对

- 使用 Patina Settings 生成的本机端口和 bearer token。
- 请求只发送到 `127.0.0.1` 或 `localhost`。
- 扩展在本机保存配对、客户端标识、语言偏好、最近同步状态和待停止标记。网页活动记录由 Patina 桌面应用保存。

### 私密浏览保护

- Incognito/private/InPrivate 标签页会在扩展端发送前被跳过。
- 跳过时不会向 Patina 发送该标签页的网页地址、标题或网站图标信息。
- 浏览器失焦、切到私密页或内部页时，扩展可能为之前的普通网页发送固定的 `about:blank` 停止通知，其中不含真实页面信息。
- Patina 会核对来源再结束记录。例如 Firefox 未发送客户端标识时，桌面端可能无法确认来源。旧网页可能持续计时，直到收到下一条有效观察、前台会话结束或[上次观察满 45 秒](docs/web-sync-protocol.md#活动资格与有效截止)。

### 跨浏览器目标

- Chromium 系目标支持 Chrome、Edge 等 Manifest V3 浏览器，并使用浏览器本地 favicon cache。
- Firefox 目标要求 Firefox 142 或以上版本，保留稳定 Gecko id，使用内置数据同意，且不请求 Chromium-only 的 `favicon` permission。

## 可靠性与隐私

Patina Web Sync 的边界很窄：它只做浏览器侧的本机网页活动信息同步。

- **本机通信**：扩展只向本机 Patina 发送请求。
- **用途限定数据**：同步非私密活动标签页及完整 URL 导出所需的完整 URL、标题、网站图标信息和最少的本机兼容元数据。
- **没有页面采集**：不读取网页正文、表单内容、密码、截图、剪贴板、cookies、下载历史或浏览器历史数据库。
- **没有远程服务**：不提供账号、云同步、团队空间、analytics 或远程采集。
- 各种同步状态与本机 Patina 响应的对应关系见[响应判断](docs/web-sync-protocol.md#response-body)。

完整隐私说明见 [PRIVACY.md](./PRIVACY.md)。

## 当前范围

Patina Web Sync 当前专注于 Patina 的浏览器伴生同步：

- Chromium 系浏览器扩展目标
- Firefox 系浏览器扩展目标
- 本机 Patina Web Sync 配对与同步
- 通过 Chrome 应用商店、Firefox 附加组件和 Microsoft Edge 加载项发布

它不负责 Patina 桌面应用运行时、SQLite 存储、备份恢复、History、Data、Settings 或 Classification 读模型。这些能力由 Patina 主仓库维护。

## 从源码运行

### 环境要求

- [Node.js](https://nodejs.org/) 24.23.0
- npm 11.21.3

### 安装依赖

```bash
git clone https://github.com/Ceceliaee/patina-web-sync.git
cd patina-web-sync
npm install
```

### 本地检查

```bash
npm run check
```

### 构建未打包扩展

```bash
npm run extension:chromium:build
npm run extension:firefox:build
```

### 生成本地 package

```bash
npm run extension:chromium:package
npm run extension:firefox:package
```

Chromium package 会生成在：

```text
dist/extensions/chromium/
```

Firefox package 会生成在：

```text
dist/extensions/firefox/
```

## 反馈

如果你遇到问题，或发现网页同步行为异常，可以通过 GitHub Issues 反馈：

- <https://github.com/Ceceliaee/patina-web-sync/issues>

## 许可证

[MIT](LICENSE)
