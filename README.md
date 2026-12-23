<div align="center">

# Patina

A local-first, quiet, and trustworthy time tracker

English · [简体中文](README.zh-CN.md)

![Platform](https://img.shields.io/badge/platform-Windows-4f6f8f)
![GPUI framework](https://img.shields.io/badge/framework-GPUI-526889)
![Local first](https://img.shields.io/badge/data-local--first-5f7f68)
[![License](https://img.shields.io/badge/license-MIT-6f647a)](LICENSE)
[![GitHub stars](https://img.shields.io/github/stars/Ceceliaee/patina?style=social)](https://github.com/Ceceliaee/patina/stargazers)

</div>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme/hero-dark.png">
    <img src=".github/assets/readme/hero-light.png" alt="Today view showing time by category, hourly activity, and the most-used apps">
  </picture>
</p>

## Download

Patina supports Windows 10 and 11. Choose the **x64** installer for Intel or AMD processors and the **ARM64** installer for ARM processors.

<p align="center">
  <a href="https://github.com/Ceceliaee/patina/releases/latest">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset=".github/assets/download/patina-download-dark.svg">
      <img src=".github/assets/download/patina-download-light.svg" height="36" alt="Download the latest Patina release">
    </picture>
  </a>
</p>

### Browser Extension

Install [Patina Web Sync](extensions/web-sync/README.md) and connect it to the desktop app to track browsing time by website.

<p align="center">
  <a href="https://chromewebstore.google.com/detail/patina-web-sync/gimdckblhckibmeklhemgccabmbnoemd"><img src=".github/assets/store-badges/chrome-web-store.png" height="36" alt="Install Patina Web Sync from the Chrome Web Store"></a>&emsp;<a href="https://addons.mozilla.org/firefox/addon/patina-web-sync/"><img src=".github/assets/store-badges/firefox-add-ons.svg" height="36" alt="Install Patina Web Sync from Firefox Add-ons"></a>&emsp;<a href="https://microsoftedge.microsoft.com/addons/detail/gogmlpjhbfjghilmpcciedplifdiibai"><img src=".github/assets/store-badges/edge-add-ons.png" height="36" alt="Install Patina Web Sync from Microsoft Edge Add-ons"></a>
</p>

## Why Patina

- **Local-first.** Activity records stay on your device by default. You can track and review your time offline without an account.
- **Quiet.** Patina tracks time automatically in the background, so you can keep working without starting or stopping a timer.
- **Trustworthy.** Patina automatically excludes time when your computer is idle, locked, or asleep. You can check the totals against your activity history.

## Core Features

### Automatic Tracking

- Patina automatically records the start time, end time, and duration of each foreground app session.
- During videos or meetings, signals such as audio playback can keep tracking active up to the time limit you set.
- By default, Patina continues tracking app usage in the background after you close the main window.

### Review and Analysis

- See today’s total activity time, your most-used apps, and the share of time spent in each category.
- Choose a date to review the activity timeline, including app switches and saved window titles.
- Filter by date and time of day, then use trend charts and heatmaps to see how your usage changes.
- Use the mini window to see today’s total activity time and a timeline of the past hour.

<a id="management-and-control"></a>

### Classification and Management

- Customize display names, categories, and colors for apps and websites.
- Link several programs to one app to combine their usage time.
- Patina groups websites by main domain. You can display individual subdomains separately.

### Backup and Migration

- Back up locally or to a WebDAV server. Choose how often backups run and at what time.
- Restore your data from a backup on the same PC or move it to another PC.
- Import activity records from CSV files and export them in several formats, manually or on a schedule.

### Command-Line Interface

- Use the [command-line interface](docs/cli.md) to query activity records, check tracking status, and pause or resume tracking.
- Write scripts to automate data processing and run custom analyses.
- Use plain language to ask an external AI assistant to analyze your time and categorize apps and websites.

<a id="plugin-store"></a>
<a id="plugin-market"></a>

## Plugin Ecosystem

Extend Patina by installing and managing the plugins you need through the plugin market.

[Explore the plugin ecosystem](plugins/README.md)

## Interface Preview

<table>
  <tr>
    <td width="50%" align="center"><strong>History</strong></td>
    <td width="50%" align="center"><strong>Data</strong></td>
  </tr>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme/history-dark.png">
        <img src=".github/assets/readme/history-light.png" alt="History view with an activity timeline, daily summary, and app rankings">
      </picture>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme/data-dark.png">
        <img src=".github/assets/readme/data-light.png" alt="Data view with an activity trend chart and a yearly activity heatmap">
      </picture>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center"><strong>Classification</strong></td>
    <td width="50%" align="center"><strong>Plugins</strong></td>
  </tr>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme/classification-dark.png">
        <img src=".github/assets/readme/classification-light.png" alt="Classification view with app cards and category selectors">
      </picture>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme/tools-dark.png">
        <img src=".github/assets/readme/tools-light.png" alt="The Plugins page shows a Browse plugin market button when no plugins are installed">
      </picture>
    </td>
  </tr>
  <tr>
    <td width="50%" align="center"><strong>Settings</strong></td>
    <td width="50%" align="center"><strong>About</strong></td>
  </tr>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme/settings-dark.png">
        <img src=".github/assets/readme/settings-light.png" alt="Settings for idle detection, pausing tracking, and appearance">
      </picture>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset=".github/assets/readme/about-dark.png">
        <img src=".github/assets/readme/about-light.png" alt="About view with the Patina version, release notes, and update controls">
      </picture>
    </td>
  </tr>
</table>

## Reliability and Privacy

- **Time tracking.** Time spent on websites counts only once toward the total.
- **Title recording.** Choose separately whether to record app window titles and web page titles.
- **URL recording.** When web sync is enabled, Patina saves full URLs by default, including paths and query parameters.
- **[Anonymous tracking](docs/product.md#匿名统计).** New records store only the time range and whether the activity was on the web.
- **History cleanup.** Choose a preset number of days to keep, then confirm deletion of older records. This cannot be undone.

## Feedback

Report problems or suggest improvements through GitHub Issues or the Patina QQ channel.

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
    <img src=".github/assets/feedback/qq-channel-light.jpg" width="200" alt="Patina QQ channel QR code">
  </picture>
</div>

## Development and Contributing

### Run from Source

<a id="requirements"></a>
<a id="install-dependencies"></a>
<a id="run-in-development"></a>
<a id="build-installer"></a>

Follow the [first-run guide](CONTRIBUTING.md#34-install-dependencies) to set up the development environment and install dependencies. Run the following command from the repository root to start the development build.

```bash
cargo xtask dev
```

The development and release builds use separate data directories and can run side by side.

For personal use, [download the installer](#download). To prepare an official build, check the [release requirements](docs/release.md#发布前的最低验证门槛) and follow the [release workflow](docs/release.md#默认发布流程). Local preparation grants no permission to sign or publish.

### Tech Stack

- Desktop framework: GPUI
- Language: Rust
- System integration: Windows API
- UI components: Quiet Pro
- Local storage: SQLite

### Contributing

The [contributing guide](CONTRIBUTING.md#english) explains how to discuss the scope of a change, validate it, and submit a pull request.

## Support the Project

If Patina has been useful to you, you can support its ongoing development and maintenance through Ko-fi or WeChat.

<div align="center">
  <a href="https://ko-fi.com/ceceliaee"><img src="apps/patina-ui/assets/about/kofi-button.png" height="36" alt="Buy me a coffee"></a>
  <br><br>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset=".github/assets/support/wechat-reward-dark.png">
    <img src=".github/assets/support/wechat-reward-light.png" width="200" alt="WeChat reward code">
  </picture>
</div>

## Star History

<a href="https://www.star-history.com/?repos=Ceceliaee%2Fpatina">
 <picture>
   <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/chart?repos=Ceceliaee/patina&type=date&theme=dark&legend=top-left&sealed_token=TkOqzStKb8XlqP6BGjPQemnL7ZceKzqtuxfJf7xf_DrzNfgZeW2TjJDSbHigf23UNcY-30x56ZaebW5RV1tbcW2Q_5UczdmmdB2ndfELHsoLcpYL5hIHvw" />
   <img alt="Star History Chart" src="https://api.star-history.com/chart?repos=Ceceliaee/patina&type=date&legend=top-left&sealed_token=TkOqzStKb8XlqP6BGjPQemnL7ZceKzqtuxfJf7xf_DrzNfgZeW2TjJDSbHigf23UNcY-30x56ZaebW5RV1tbcW2Q_5UczdmmdB2ndfELHsoLcpYL5hIHvw" />
 </picture>
</a>

## License

[MIT](LICENSE)
