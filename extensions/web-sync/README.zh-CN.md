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

## 安装

先安装并打开 [Windows 版 Patina](../../README.zh-CN.md)，再到浏览器对应的商店安装扩展。

<p align="center">
  <a href="https://chromewebstore.google.com/detail/patina-web-sync/gimdckblhckibmeklhemgccabmbnoemd"><img src=".github/assets/store-badges/chrome-web-store.png" alt="从 Chrome 应用商店安装 Patina Web Sync" height="36"></a>
  <a href="https://addons.mozilla.org/zh-CN/firefox/addon/patina-web-sync/"><img src=".github/assets/store-badges/firefox-add-ons.svg" alt="从 Firefox 附加组件安装 Patina Web Sync" height="36"></a>
  <a href="https://microsoftedge.microsoft.com/addons/detail/gogmlpjhbfjghilmpcciedplifdiibai"><img src=".github/assets/store-badges/edge-add-ons.png" alt="从 Microsoft Edge 加载项安装 Patina Web Sync" height="36"></a>
</p>

### 手动安装

请按浏览器下载 [Patina Web Sync 0.2.2](https://github.com/Ceceliaee/patina/releases/tag/web-sync-v0.2.2) 的对应附件，安装前对照 [SHA256SUMS](https://github.com/Ceceliaee/patina/releases/download/web-sync-v0.2.2/SHA256SUMS) 核对文件。[原扩展仓库](https://github.com/Ceceliaee/patina-web-sync/releases)保留历史版本。

- **Chrome** — 解压 [Chromium zip](https://github.com/Ceceliaee/patina/releases/download/web-sync-v0.2.2/patina-chromium-extension-v0.2.2.zip)。zip 根目录直接包含 `manifest.json`。打开 `chrome://extensions`，开启「开发者模式」，选择「加载已解压的扩展程序」，选中包含 `manifest.json` 的目录。加载后请保留此目录。
- **Edge** — 解压同一份 [Chromium zip](https://github.com/Ceceliaee/patina/releases/download/web-sync-v0.2.2/patina-chromium-extension-v0.2.2.zip)。打开 `edge://extensions`，开启「开发人员模式」，选择「加载已解压的扩展程序」，选中包含 `manifest.json` 的目录。加载后请保留此目录。
- **Firefox 142 及以上版本** — 下载[已签名的 Firefox XPI](https://github.com/Ceceliaee/patina/releases/download/web-sync-v0.2.2/patina-firefox-extension-v0.2.2.xpi)。打开 `about:addons`，在齿轮菜单选择「从文件安装附加组件」，选中 XPI 并查看数据权限。发布附件沿用 AMO 同版本公开 listed XPI。正式 GitHub Release XPI 不在本地重新签名。

## 连接 Patina

**已安装 0.2.1 的用户**请在 Patina 设置中启用网页同步，把本机端口和 Token 填入扩展设置。要停止请求，请在浏览器里停用或卸载扩展。这个版本清空输入框后仍可能沿用旧配对。

在 Firefox 中未同意提供可选技术信息时，从其他浏览器切回已打开的网页，首次上报可能早于 Patina 识别前台窗口。0.2.1 要等下一次页面事件或周期上报，短暂访问可能漏记。保持 Firefox 在前台，稍等片刻后打开扩展弹窗，选择「同步当前页」。计时从匹配成功的上报开始，之前的时间不会补记。

**使用 0.2.2 时**，按以下步骤操作。

1. 在 Patina 设置中启用网页同步，将端口和 Token 复制到扩展设置页。请妥善保管 Token。
2. 选择「保存」或按 Enter。「设置已保存」表示配对已存入本机。保存成功前，原设置继续生效。
3. 在当前聚焦的窗口打开普通 `http` 或 `https` 网页，扩展会自动同步。如需手动发送，请打开扩展弹窗，选择「同步当前页」。
4. 如需停止新请求，请清空任一项，保存后确认显示「已断开连接」。已发出的请求仍可能到达 Patina。在 Patina 中关闭网页同步可阻止桌面端接收新记录。

### 排查连接问题

- 「已连接」表示 Patina 收到了网页信息，未报告记录变化。「已同步」表示 Patina 报告记录有变化。若提示「未匹配到前台浏览器」，请保持浏览器窗口在前台后重试。
- 连接失败时，先确认 Patina 正在运行且已启用网页同步，再核对两端端口。若提示 Token 无效，重新复制当前 Token，保存后返回普通网页。扩展设置页会保留尚未解决的连接错误。
- 扩展支持简体中文、英语、俄语和西班牙语。切换语言时立即保存语言偏好，连接设置草稿仍待保存。浏览器管理页中的扩展描述跟随浏览器语言。

## 隐私

- 扩展只把聚焦窗口中的普通活动网页发送给本机 Patina（`127.0.0.1` 或 `localhost`）。完整 URL 可能包含搜索词，并可随具名记录导出。匿名记录不保留网页身份。扩展不发送标签页/窗口 ID、采集时间或事件原因。
- 同步内容包括可用的网页标题和图标信息。Chrome 和 Edge 使用本机图标缓存，Firefox 使用标签页元数据。Chromium 默认发送浏览器客户端标识、浏览器类型和扩展版本。Firefox 仅在用户允许可选技术数据后发送这三项。
- 扩展跳过无痕、私密、InPrivate 和内部页。离开普通网页后，扩展可能发送固定的 `about:blank` 停止通知，其中不含真实页面信息。若 Patina 无法确认来源，例如 Firefox 省略了客户端标识，旧网页可能持续计时到下一条有效观察、前台会话结束或[上次观察满 45 秒](../../docs/web-sync-protocol.md#活动资格与有效截止)，以先到者为准。

数据处理、存储和控制方式见[隐私政策](PRIVACY.md#简体中文)。

## 从源码运行

扩展开发使用 [Node.js](https://nodejs.org/) 24.23.0 和 pnpm 12.15.0。请先用 `node --version` 和 `pnpm --version` 核对版本。如需在本次终端中安装指定的 pnpm，见[准备工具链](docs/development.md#准备工具链)。安装依赖时只使用扩展目录内的锁文件。

```bash
git clone https://github.com/Ceceliaee/patina.git
cd patina/extensions/web-sync
pnpm install --frozen-lockfile
pnpm run check
pnpm run extension:chromium:build
pnpm run extension:firefox:build
```

浏览器脚本使用 TypeScript 编写。`pnpm run check` 包含严格类型检查。构建命令会生成浏览器运行的 JavaScript。修改源码后请重新构建，再到浏览器中重新加载扩展。

Chrome 和 Edge 按上方步骤加载 `dist/extensions/chromium/unpacked/`。临时调试 Firefox 时，打开 `about:debugging`，在「此 Firefox」里选择「临时载入附加组件」，选中 `dist/extensions/firefox/unpacked/manifest.json`。重启浏览器后临时安装即失效。未签名的开发 zip 只用于测试。

构建目录、Firefox 权限和检查见[开发与验证](docs/development.md)。分发方式见[打包与发布](docs/release.md)。

## 反馈

请在 [Patina Issues](https://github.com/Ceceliaee/patina/issues) 提供浏览器与扩展版本。提交前请从示例和截图中移除 Token 与私人网址。

## 许可证

[MIT](LICENSE)
