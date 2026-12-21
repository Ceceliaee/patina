<div align="center">

# Patina Web Sync

自动将当前网页同步到本机 Patina，按网站统计浏览时长

[English](README.md) · 简体中文 · [返回 Patina](../../README.zh-CN.md)

![Browsers](https://img.shields.io/badge/browsers-Chromium%20%7C%20Firefox-4f6f8f)
![Manifest](https://img.shields.io/badge/manifest-v3-4f7f8f)
![Local first](https://img.shields.io/badge/data-local--first-5f7f68)
[![License](https://img.shields.io/badge/license-MIT-6f647a)](LICENSE)

</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme.zh-CN/hero-dark.png">
    <source media="(prefers-color-scheme: light)" srcset=".github/assets/readme.zh-CN/hero-light.png">
    <img src=".github/assets/readme.zh-CN/hero-light.png" alt="Patina Web Sync 设置页">
  </picture>
</p>

## 安装

安装并运行 [Patina 桌面端](../../README.zh-CN.md)，然后选择对应的浏览器安装扩展。

<p align="center">
  <a href="https://chromewebstore.google.com/detail/patina-web-sync/gimdckblhckibmeklhemgccabmbnoemd"><img src=".github/assets/store-badges/chrome-web-store.png" alt="从 Chrome 应用商店安装 Patina Web Sync" height="36"></a>&emsp;<a href="https://addons.mozilla.org/zh-CN/firefox/addon/patina-web-sync/"><img src=".github/assets/store-badges/firefox-add-ons.svg" alt="从 Firefox 附加组件安装 Patina Web Sync" height="36"></a>&emsp;<a href="https://microsoftedge.microsoft.com/addons/detail/gogmlpjhbfjghilmpcciedplifdiibai"><img src=".github/assets/store-badges/edge-add-ons.png" alt="从 Microsoft Edge 加载项安装 Patina Web Sync" height="36"></a>
</p>

### 手动安装

安装前，可对照 [SHA256SUMS](https://github.com/Ceceliaee/patina/releases/download/web-sync-v0.2.2/SHA256SUMS) 校验下载的 Chromium ZIP 或 Firefox XPI 文件。

**Chromium 系浏览器**

1. 下载并解压 [Chromium ZIP](https://github.com/Ceceliaee/patina/releases/download/web-sync-v0.2.2/patina-chromium-extension-v0.2.2.zip)，找到包含 `manifest.json` 的目录。
2. 打开扩展管理页（Chrome 为 `chrome://extensions`，Edge 为 `edge://extensions`），开启开发者模式，点击「加载已解压的扩展程序」，选择该目录。
3. 安装完成后，请保留解压目录。

**Firefox 系浏览器**

1. 下载[已签名的 Firefox XPI](https://github.com/Ceceliaee/patina/releases/download/web-sync-v0.2.2/patina-firefox-extension-v0.2.2.xpi)（适用于 Firefox 142 及以上版本）。
2. 打开 `about:addons`，点击齿轮图标，选择「从文件安装附加组件」。选中下载的 XPI 文件，确认权限并安装。

## 连接 Patina

1. 在 Patina 桌面端的「设置 → 服务」中开启「网页同步」，点击「保存」。
2. 打开扩展设置，填入桌面端显示的端口和 Token，点击「保存」。
3. 打开普通网页，扩展将自动同步。也可在扩展弹窗中点击「同步当前页」。

如需断开连接，清空扩展设置中的端口或 Token，点击「保存」，确认显示「已断开连接」。

### 排查连接问题

| 提示 | 解决方法 |
|---|---|
| 待同步 | 打开普通网页，等待自动同步或点击「同步当前页」。 |
| 无法连接本机 Patina | 确认桌面端正在运行、网页同步已开启，并核对两端端口。 |
| 网页同步未开启 | 在桌面端的「设置 → 服务」中开启网页同步并保存。 |
| Token 无效 | 从桌面端重新复制 Token，粘贴到扩展设置中并保存。 |
| 未匹配到前台浏览器 | 保持浏览器在前台，稍后点击「同步当前页」。若仍未匹配，请确认桌面端支持该浏览器。 |

「已连接」表示桌面端已收到网页信息，「已同步」表示活动记录已更新。

## 隐私

- **本机同步**　网页数据仅发送至本机 Patina，不会上传至云端或第三方服务器。
- **同步内容**　同步当前网页的完整网址，以及可用的标题和网站图标。网址可能包含搜索词。
- **隐私保护**　自动跳过无痕、私密、InPrivate 窗口及浏览器内部页面。
- **读取范围**　不读取网页正文、表单内容、密码、Cookie 或浏览器历史记录。
- **匿名统计**　桌面端保留活动时段和网页活动标记，不保留网页地址、标题和图标。

更多信息请参阅[隐私政策](PRIVACY.md#简体中文)。

## 从源码运行

开发环境需要 [Node.js](https://nodejs.org/) 24.24.0 和 pnpm 12.30.1，详见[准备工具链](docs/development.md#准备工具链)。

```bash
git clone https://github.com/Ceceliaee/patina.git
cd patina/extensions/web-sync
pnpm install --frozen-lockfile
pnpm run extension:chromium:build
pnpm run extension:firefox:build
```

- **Chromium 系浏览器**　开启开发者模式，加载 `dist/extensions/chromium/unpacked/`。
- **Firefox 系浏览器**　打开 `about:debugging`，选择「此 Firefox → 临时载入附加组件」，加载 `dist/extensions/firefox/unpacked/manifest.json`。

修改源码后，请重新构建并加载扩展。

更多信息请参阅[开发与验证](docs/development.md)。

## 反馈

欢迎通过 [GitHub Issues](https://github.com/Ceceliaee/patina/issues/new/choose) 或 [QQ 频道](../../README.zh-CN.md#反馈) 反馈问题、提出建议。
