# AI 翻译器

默认启动 GPUI 桌面原型。左栏可编辑多行原文，右栏是可选取、可复制的只读样稿。“生成样稿”把当前原文显示在右栏，原文为空时使用内置样稿。第二阶段的配置、提示词和流式请求通过无界面的命令与本地模拟服务验证。桌面翻译流程在第三阶段接入。

## 构建和运行

解压后进入含有 `Cargo.toml` 的目录。安装 Rustup 后执行下列命令。项目固定了 Rust 1.100.0、GPUI 快照与依赖版本，首次构建需要访问 Rust 工具链和 crates.io。

```sh
cargo run --locked
```

- Windows 使用 MSVC Rust 目标，安装带 C++ 桌面开发工作负载和 Windows SDK 的 Visual Studio Build Tools。
- macOS 安装 Xcode Command Line Tools（`xcode-select --install`）。在桌面会话中运行。
- Linux 安装本机编译器、pkg-config、Fontconfig、X11、Wayland 和 xkbcommon 开发包，并准备可用的图形驱动。Ubuntu 和 Debian 可以从下面的命令开始。测试中文时可安装 `fonts-noto-cjk`。

```sh
sudo apt install build-essential pkg-config libfontconfig-dev libwayland-dev \
  libx11-dev libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev libvulkan1
```

## 实机检查

1. 用中文输入法输入多行文字。测试候选、取消组词、换行、Emoji、撤销、光标移动、`Tab` 和 `Shift+Tab`。输入焦点初始在原文，呼出后返回原文。
2. 点“生成样稿”，或按 Windows/Linux 的 `Ctrl+Enter`、macOS 的 `Command+Enter`。确认右栏可以框选部分文字，粘贴或输入会被拒绝。点“复制”复制整段。
3. 把另一段纯文本复制到系统剪贴板，点“读取剪贴板”，接受左栏底部建议。Windows 和 macOS 还可开启版本监听。已复制的原文或样稿应被过滤。
4. 用左上角的关闭按钮或 `Esc` 收起窗口。通过托盘或全局呼出打开，验证两栏内容仍在。点“呼出键设为无”后，原热键应当失效。呼出键在此原型内按运行会话生效。
5. 确认主窗口和托盘菜单的置顶状态同步。拖动顶栏留白，缩放窗口，然后在“试用模糊背景”和“改用实色”间切换，观察底层窗口是否透出。

自动冒烟测试在当前桌面打开真实窗口，写入中英文多行文本、生成样稿、收起并恢复后检查两栏内容。它跳过托盘、热键和系统剪贴板。

```sh
cargo run --locked -- --smoke-test
```

`--desktop-smoke-test` 会额外检查托盘注册、可用平台的热键注册与注销，以及置顶请求。该检查不替代实际按键、托盘点击和中文输入法测试。

| 平台 | 原型提供的验证路径 | 系统限制和可用入口 |
| --- | --- | --- |
| Windows | 托盘、`Ctrl+Alt+Space`、剪贴板版本、原生隐藏和置顶、模糊请求 | 托盘和热键均不可用时，收起退回最小化，可从任务栏恢复。 |
| macOS | 菜单栏图标、`Control+Shift+Space`、剪贴板版本、AppKit 隐藏和置顶、模糊请求 | 按系统的剪贴板访问设置验证读取。 |
| Linux X11 | StatusNotifier 托盘、`Ctrl+Alt+Space`、主动读写剪贴板、EWMH 置顶请求 | 收起使用最小化。系统面板决定是否显示托盘，窗口管理器决定是否执行置顶。 |
| Linux Wayland | StatusNotifier 托盘、主动读写剪贴板、客户端窗口装饰、模糊请求 | 从任务切换器或可用的托盘恢复。此版原型将全局快捷键标为需要 Portal，通用置顶和剪贴板监听入口禁用。 |

Linux 桌面可以用以下命令查看当前合成器会话和桌面是否暴露全局快捷键 Portal。接口可见与快捷键实际获准是两项检查。

```sh
printf '%s\n' "$XDG_SESSION_TYPE"
gdbus introspect --session --dest org.freedesktop.portal.Desktop \
  --object-path /org/freedesktop/portal/desktop | grep 'GlobalShortcuts'
```

## 阶段二验收

```sh
cargo test --locked --test phase2
cargo run --locked -- --check-config
```

测试使用本机回环地址和测试密钥，覆盖配置修复、密钥读写、模板替换、两种请求体、SSE 分片、逐行和普通 JSON、错误回退、截断和取消。`--check-config` 只读配置目录，报告恢复的字段和当前模型的密钥状态。可在命令末尾指定测试目录。

### 配置与服务商

Windows 使用 `%LOCALAPPDATA%\AITranslator`，macOS 使用 `~/Library/Application Support/AITranslator`，Linux 使用 `~/.aitranslator`。配置文件为 `settings.json`。缺失字段采用默认值，快捷键的显式 `null` 表示“无”。读到损坏的 JSON 时先使用默认值。显式保存前保留原始损坏文件。出厂配置包含目标语言与附加要求映射，服务商和模型列表为空。

可把以下示例保存到单独目录的 `settings.json`，然后运行 `--check-config` 检查读取结果。示例网址用于说明格式。

```json
{
  "version": 1,
  "providers": [
    {
      "id": "example",
      "name": "示例服务商",
      "base_url": "https://example.test/v1",
      "protocol": "chat_completions",
      "models": [{"id": "example-model", "name": "model-name", "alias": "模型别名"}]
    }
  ]
}
```

- `base_url` 可填写到 `/v1` 等基址，或填写完整的 `/responses` 或 `/chat/completions` 端点。接口与完整端点必须匹配。使用 HTTPS，本机回环服务可用 HTTP。请求拒绝带用户信息、查询参数或片段的网址，以及 HTTP 重定向。
- `protocol` 支持 `responses` 和 `chat_completions`。默认优化方案为 `generic`，默认不增加厂商专用字段。选择厂商策略并显式启用 `optimize` 时，才应用适配参数。仅在 HTTP 400 或 422 明确拒绝该参数时回退一次。
- API Key 放在使用 XChaCha20-Poly1305 加密的 `apikey.enc`，本地随机加密材料放在同目录的 `apikey.key`。两个文件应受当前用户目录的权限保护。复制整个配置目录会包含两者，不适合用于分享或提交。
- 模板校验要求 `{{target_language}}`、`{{addition}}` 和 `{{input}}` 各一次。两对翻译标签依次出现，第二对包住 `{{input}}`。校验只分析模板，替换值按原文插入。
- 传输默认连接超时 10 秒，等待首段与读取空闲各 60 秒，总上限 300 秒。调用方通过取消令牌停止请求，可保留此前收到的片段。服务明确截断或缺少完成信号时，译文标为未完成。

## 用 Git 迁移

在原仓库运行以下命令，把 ZIP 带到目标系统。解压目录可直接运行 `cargo run --locked`。

```sh
git archive --format=zip --prefix=ai-translator/ -o ai-translator-phase2.zip HEAD
```

归档包含源码、锁文件、工具链版本和本说明。原始设计和回应文档保留在原工作区。
