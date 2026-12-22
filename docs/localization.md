# 本地化

直接修改[文案 JSON](#修改或新增文案)，交接译文时使用 [XLSX](#向非开发者交接-xlsx-翻译包)。下列命令从仓库根目录执行，受[本机限制](quality.md#验证范围)约束。

<a id="1-方案结论"></a>
<a id="1-消息与实现-owner"></a>

## 资源位置

[消息契约](../locales/schema.json)描述参数和使用场景。[各语言目录](../locales/)以语言标签命名，`metadata.json` 记录元数据，业务域 JSON 存放文案。

<a id="2-不变量"></a>
<a id="4-修改或新增文案"></a>

## 插件翻译

[提醒](../plugins/official/reminders/locales)和[专注](../plugins/official/focus/locales)分别维护译文，`plugin.name` 同时用于插件列表和页面标题。[宿主](../crates/plugin-host/src/locales.rs)按当前语言选择词条。安装确认和通用日期选择器使用主程序资源。

要在插件更新弹窗中显示更新说明，请在插件的 `locales/<语言标签>.json` 中用 `plugin.releaseNotes.<目标版本号>` 填写纯文本。例如，发布 0.5.3 时使用 `plugin.releaseNotes.0.5.3`。版本号与 `manifest.json` 一致，不加 `v`。插件包验签后，弹窗只读取目标版本的说明，依次查找当前语言标签、基础语言和 `en-US`。专注 0.5.1 和提醒 0.5.2 的说明由主程序补充，其他版本缺少说明时显示「此版本暂无更新说明」。

即使只改译文，也要递增对应插件的版本，按[官方插件发布流程](release.md#官方插件独立发布)更新锁文件和候选清单。发布时工作流用原发布者密钥自动签名打包。自有插件可按[示例](../plugins/examples/counter/README.md#构建与安装)复用原 Wasm 和自己的签名密钥。

## 修改或新增文案

已有译文可直接修正文案。增改消息时同步契约和调用方。歧义短语、品牌名和无障碍标签在 `description` 或 `translatorNote` 中交代语境，便于译者理解。

新增消息或改动标准原文后逐语言复核，再用 `cargo xtask i18n review en-US --key native.tray.quit` 一类命令记录结果。原文指纹无法证明参数和实际语境正确。提交源文件和以下命令生成的资源。

```sh
cargo xtask i18n generate
cargo xtask i18n check
```

<a id="5-新增内置语言"></a>
<a id="51-开发者直接编辑资源"></a>

## 新增内置语言

选定 BCP 47 标签、语言原名和阅读方向。以英文为参考预览法语资源，确认后去掉 `--dry-run` 再执行。从右到左的语言使用 `--direction rtl`。

```sh
cargo xtask i18n new fr Français --from en-US --dry-run
```

新建和导入的语言均待审。逐条核对译文、参数、复数和结构化说明，完成后运行 `cargo xtask i18n review fr --all`，再[生成和检查](#修改或新增文案)。失败重试前确认目标语言是否已注册，工具不会覆盖已有语言。

设置页从生成的语言列表读取显示顺序和原名。正式发布前需要在界面核对长文本、字体、输入法，以及 RTL 语言所需的镜像布局。

<a id="52-向非开发者交接-xlsx-翻译包"></a>

## 向非开发者交接 XLSX 翻译包

维护者导出工作簿。默认文件名包含目标和参考语言，可以用 `--output` 指定路径。

```sh
cargo xtask i18n export-kit fr Français --from en-US
```

把 `artifacts/i18n/patina-fr-from-en-US-translation-kit.xlsx` 发给译者。译者在 **Translations** 的黄色列填写译文和疑问，保留全部行、消息标识和参考列。**Instructions** 说明如何填写，**Glossary** 提供术语。每个目标语言的 CLDR 复数类别和选择分支有独立翻译行。保留所有 `⟦参数⟧` 及其出现次数，可以因语序调整位置。单元格支持纯文本和换行。

收到工作簿后，在命令行指定可信的目标标签、原名、方向和参考语言。默认把草稿写入 `artifacts/i18n/imported/fr/`，可用 `--output` 指定新的草稿目录。

```sh
cargo xtask i18n import-kit artifacts/i18n/patina-fr-from-en-US-translation-kit.xlsx --target fr --label Français --direction ltr --from en-US
```

[导入器](../tools/xtask/src/i18n/)拒绝不完整或被篡改的工作簿。原文或契约变化时重新导出。核对草稿后用同一命令加 `--apply` 注册，再按[新增语言](#新增内置语言)复核。

<a id="3-消息模型"></a>
<a id="31-静态文案"></a>
<a id="32-参数插值"></a>
<a id="33-业务选择"></a>
<a id="34-cldr-基数复数"></a>

## 消息模型

[现有译文](../locales/en-US/)展示命名参数、选择和复数分支的写法。[消息检查器](../tools/xtask/src/i18n/catalog.rs)按目标语言验证 CLDR 类别。译者按目标语言组织句子，不能从参考语言的复数形式推断所需分支。

<a id="53-前端资源装载与-locale-激活"></a>
<a id="6-rust-原生表面"></a>
<a id="7-硬编码例外"></a>

## 原生资源与回退

界面、辅助名称和面向读者的导出内容使用[本地化资源](../crates/i18n/src/lib.rs)。缓存键包含语言。无效标签回退到标准语言，消息重试仍失败时显示键名。协议字段、用户命名、程序名、URL 和机器可读导出列名保持原值。

<a id="8-验证入口"></a>

## 验证入口

[本地化验证](quality.md#本地化验证)区分资源校验和消费者验证。运行时格式化见[本地化库](../crates/i18n/src/lib.rs)，工作簿、审校和异常输入见[工具测试](../tools/xtask/src/i18n/tests.rs)。
