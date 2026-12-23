<div align="center">

# Patina

本地、安静、可信的时间追踪工具

[English](README.md) · 简体中文

![Platform](https://img.shields.io/badge/platform-Windows-4f6f8f)
![GPUI 桌面框架](https://img.shields.io/badge/framework-GPUI-526889)
![Local first](https://img.shields.io/badge/data-local--first-5f7f68)
[![License](https://img.shields.io/badge/license-MIT-6f647a)](LICENSE)
[![GitHub stars](https://img.shields.io/github/stars/Ceceliaee/patina?style=social)](https://github.com/Ceceliaee/patina/stargazers)

</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme.zh-CN/hero-dark.png">
    <img src=".github/assets/readme.zh-CN/hero-light.png" alt="Patina 今天页，显示各分类的使用时长、每小时活动和应用排行">
  </picture>
</p>

## 下载

Patina 支持 Windows 10/11。Intel 或 AMD 处理器请选择 **x64** 安装包，ARM 处理器请选择 **ARM64** 安装包。

<p align="center">
  <a href="https://github.com/Ceceliaee/patina/releases/latest">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset=".github/assets/download/patina-download-dark.svg">
      <img src=".github/assets/download/patina-download-light.svg" height="36" alt="下载 Patina 最新版">
    </picture>
  </a>
</p>

### 浏览器扩展

安装 [Patina Web Sync](extensions/web-sync/README.zh-CN.md) 并连接桌面端，即可按网站统计浏览时长。

<p align="center">
  <a href="https://chromewebstore.google.com/detail/patina-web-sync/gimdckblhckibmeklhemgccabmbnoemd"><img src=".github/assets/store-badges/chrome-web-store.png" height="36" alt="前往 Chrome 应用商店安装 Patina Web Sync"></a>&emsp;<a href="https://addons.mozilla.org/zh-CN/firefox/addon/patina-web-sync/"><img src=".github/assets/store-badges/firefox-add-ons.svg" height="36" alt="前往 Firefox 附加组件安装 Patina Web Sync"></a>&emsp;<a href="https://microsoftedge.microsoft.com/addons/detail/gogmlpjhbfjghilmpcciedplifdiibai"><img src=".github/assets/store-badges/edge-add-ons.png" height="36" alt="前往 Microsoft Edge 加载项安装 Patina Web Sync"></a>
</p>

## 为什么选择 Patina

- **本地**　活动记录默认保存在本机，无需账号即可离线追踪和回看。
- **安静**　在后台自动记录，无需手动计时，不打断日常工作。
- **可信**　自动排除空闲、锁屏和睡眠时段，统计结果可通过历史记录核对。

## 核心能力

### 自动追踪

- 自动识别前台应用，记录每次使用的开始时间、结束时间和时长。
- 观看视频或参加会议时，可根据音频等信号在设定时限内继续计时。
- 关闭主窗口后，Patina 默认在后台运行，继续记录应用使用时长。

### 回看与分析

- 查看今日活动总时长、应用使用排行和各分类的时间占比。
- 按日期回看活动时间线，查看应用切换记录和已保存的窗口标题。
- 按日期和时段筛选数据，通过趋势图和热力图了解用时变化。
- 通过迷你窗查看今日累计时长和最近一小时的活动时间线。

<a id="管理与控制"></a>

### 分类与管理

- 自定义应用和网站的显示名称、所属分类和颜色。
- 将多个程序关联到同一应用，合并统计使用时长。
- 网站按主域名自动分组，也可将指定子域名单独显示。

### 备份与迁移

- 支持本地和 WebDAV 备份，可设置备份频率和执行时间。
- 从已有备份恢复数据，支持在不同设备之间迁移。
- 从 CSV 文件导入活动记录，支持多种格式的手动和定时导出。

### 命令行接口

- 通过[命令行接口](docs/cli.md)查询活动记录，查看和控制追踪状态。
- 结合脚本实现自动化数据处理和自定义统计分析。
- 接入外部 AI 助手，通过自然语言分析用时、整理分类。

<a id="插件市场"></a>

## 插件生态

通过插件市场按需安装和管理插件，扩展 Patina 的功能。

[探索插件生态](plugins/README.zh-CN.md)

## 界面预览

<table>
  <tr>
    <td width="50%" align="center"><strong>历史</strong></td>
    <td width="50%" align="center"><strong>数据</strong></td>
  </tr>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme.zh-CN/history-dark.png">
        <img src=".github/assets/readme.zh-CN/history-light.png" alt="历史页的活动时间线、当日摘要和应用排行">
      </picture>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme.zh-CN/data-dark.png">
        <img src=".github/assets/readme.zh-CN/data-light.png" alt="数据页的活动趋势折线图和年度活动热力图">
      </picture>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center"><strong>分类</strong></td>
    <td width="50%" align="center"><strong>插件</strong></td>
  </tr>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme.zh-CN/classification-dark.png">
        <img src=".github/assets/readme.zh-CN/classification-light.png" alt="分类页中的应用卡片与分类选择器">
      </picture>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme.zh-CN/tools-dark.png">
        <img src=".github/assets/readme.zh-CN/tools-light.png" alt="尚未安装插件时，「插件」页显示「前往插件市场」按钮">
      </picture>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center"><strong>设置</strong></td>
    <td width="50%" align="center"><strong>关于</strong></td>
  </tr>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme.zh-CN/settings-dark.png">
        <img src=".github/assets/readme.zh-CN/settings-light.png" alt="设置页中的空闲识别、暂停追踪和外观选项">
      </picture>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme.zh-CN/about-dark.png">
        <img src=".github/assets/readme.zh-CN/about-light.png" alt="关于页中的 Patina 版本号、更新说明和检查更新入口">
      </picture>
    </td>
  </tr>
</table>

## 可靠性与隐私

- **时长统计**　网页用时不会重复计入总时长。
- **标题记录**　可分别控制应用窗口标题和网站页面标题的记录。
- **网址记录**　启用网页同步后，默认保存完整网址，包括路径和查询参数。
- **[匿名统计](docs/product.md#匿名统计)**　新记录仅保留活动时段和网页标记。
- **历史清理**　可按预设天数清理历史记录，确认删除后无法撤销。

## 反馈

欢迎通过 GitHub Issues 或 QQ 频道反馈问题、提出建议。

<div align="center">
  <a href="https://github.com/Ceceliaee/patina/issues/new/choose">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset=".github/assets/feedback/github-issues-button-dark.svg">
      <img src=".github/assets/feedback/github-issues-button-light.svg" height="36" alt="GitHub Issues">
    </picture>
  </a>
  <br><br>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/feedback/qq-channel-dark.jpg">
    <img src=".github/assets/feedback/qq-channel-light.jpg" width="200" alt="Patina QQ 频道二维码">
  </picture>
</div>

## 开发与贡献

### 从源码运行

<a id="环境要求"></a>
<a id="安装依赖"></a>
<a id="开发运行"></a>
<a id="构建安装包"></a>

按照[首次运行指南](CONTRIBUTING.md#34-安装依赖)配置开发环境并安装依赖，在仓库根目录执行以下命令启动开发版。

```bash
cargo xtask dev
```

开发版与正式版使用独立的数据目录，可同时运行。

个人使用请[下载安装包](#下载)。准备正式安装包时先核对[发布门槛](docs/release.md#发布前的最低验证门槛)，再按[发布流程](docs/release.md#默认发布流程)操作。本地准备不包含签名或发布授权。

### 技术栈

- 桌面框架：GPUI
- 开发语言：Rust
- 系统集成：Windows API
- 界面组件：Quiet Pro
- 本地存储：SQLite

### 贡献

参与开发前，请阅读[贡献指南](CONTRIBUTING.md#zh-cn)，了解如何讨论改动范围、验证修改和提交 Pull Request。

## 支持项目

如果 Patina 对你有帮助，欢迎通过 Ko-fi 或微信赞赏支持项目的持续开发与维护。

<div align="center">
  <a href="https://ko-fi.com/ceceliaee"><img src="apps/patina-ui/assets/about/kofi-button.png" height="36" alt="Buy me a coffee"></a>
  <br><br>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/support/wechat-reward-dark.png">
    <img src=".github/assets/support/wechat-reward-light.png" width="200" alt="微信赞赏码">
  </picture>
</div>

## Star History

<a href="https://www.star-history.com/?repos=Ceceliaee%2Fpatina">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=Ceceliaee/patina&type=date&theme=dark&legend=top-left&sealed_token=TkOqzStKb8XlqP6BGjPQemnL7ZceKzqtuxfJf7xf_DrzNfgZeW2TjJDSbHigf23UNcY-30x56ZaebW5RV1tbcW2Q_5UczdmmdB2ndfELHsoLcpYL5hIHvw" />
   <img alt="Star History Chart" src="https://api.star-history.com/chart?repos=Ceceliaee/patina&type=date&legend=top-left&sealed_token=TkOqzStKb8XlqP6BGjPQemnL7ZceKzqtuxfJf7xf_DrzNfgZeW2TjJDSbHigf23UNcY-30x56ZaebW5RV1tbcW2Q_5UczdmmdB2ndfELHsoLcpYL5hIHvw" />
 </picture>
</a>

## 许可证

[MIT](LICENSE)
