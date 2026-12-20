<p align="center">
  <img src="assets/icon.png" width="88" alt="AI 翻译器图标">
</p>

<h1 align="center">AI 翻译器</h1>

<p align="center">适用于 Windows、macOS 和 Linux 的桌面翻译工具，使用自己的大语言模型和 API Key。</p>

<p align="center">
  <a href="https://github.com/xufenyi/ai-translator/releases">下载安装</a> ·
  <a href="docs/user-guide.md">使用说明</a> ·
  <a href="docs/development.md">开发者入口</a>
</p>

![主窗口](docs/images/main-window.png)

## 功能

- 输入、粘贴或取用剪贴板里的文本，在同一窗口查看译文。
- 随时点击两栏之间的按钮开始或停止翻译，也可以在停下输入后自动提交。
- 自选兼容 OpenAI Chat Completions 或 Responses 接口的服务商和模型。
- 自定义目标语言、翻译语气和术语要求。常用的附加要求可以保存后反复选用。
- 单独调整界面、原文和译文的字体与字号。支持自定义快捷键和系统允许时的亚克力窗口。

## 下载

请在 [Releases](https://github.com/xufenyi/ai-translator/releases) 页面中找到安装包。请选与系统及处理器架构对应的文件。

| 系统 | 安装包 | 安装方法 |
| --- | --- | --- |
| Windows | `.msi` | 双击安装，从开始菜单打开 |
| macOS | `.dmg` | 打开磁盘映像，把应用拖入「应用程序」 |
| Ubuntu、Debian | `.deb` | 用软件安装器打开，从应用菜单启动 |
| 其他 Linux 发行版 | 源码 | 按[开发者入口](docs/development.md)编译 |

## 快速开始

1. 从模型服务商取得 API Key、基础网址和 API 模型名。
2. 在应用中打开「设置 → 模型管理」，先添加服务商，再为它添加模型。
3. 回到主窗口，选模型和目标语言，输入原文并点击两栏之间的翻译按钮。

原文和翻译要求会发送给所选服务商，费用按该服务商的规则计算。第一次配置可按[使用说明](docs/user-guide.md)逐项填写。
