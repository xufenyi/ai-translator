# AI 翻译器

默认启动 GPUI 翻译窗口。左栏可输入或粘贴多行原文，右栏显示流式译文。可从托盘、主窗口的“设置”按钮或默认的 `Ctrl+,`（macOS 上是 `Command+,`）打开设置。首次使用可在“模型管理”中添加服务商和模型。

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

## 主窗口验收

1. 用中文输入法组词、选词和取消组词。候选未上屏时应暂停自动提交。普通 Enter 换行，`Ctrl+Enter` 或 macOS 的 `Command+Enter` 立即提交。
2. 开启自动提交，输入后等待 2 秒，观察环形进度条，再等 5 秒自动提交。在等待时继续编辑、收起窗口、切换窗口或展开下拉菜单，确认计时取消。确认新选项会重新计时，再次选择当前选项会保持暂停。
3. 接收流式译文时移动指针到按钮上并停止，也可用 `Ctrl+Shift+Enter` 或 `Command+Shift+Enter`。流式片段无法复制，停止后可以复制。等新请求的第一段译文时，仍可复制上一份结果。完整译文支持鼠标选取和整段复制，整段快捷键默认为 `Ctrl+Shift+C` 或 `Command+Shift+C`。
4. 复制另一段纯文本并取用左侧提示卡。无法监听的桌面可点击“剪贴板”读取。右侧提示卡会显示复制、停止、截断和错误等状态。用左上角关闭按钮或 Esc 收起窗口，从托盘或可用的全局呼出键恢复，检查原文和译文是否保留。
5. 确认主窗口和托盘菜单的置顶状态同步，拖动顶栏留白并缩放窗口。用“清空”取消当前请求并清空两栏，确保迟到的译文片段不会重新出现。

下列命令在当前桌面打开窗口测试多行输入和收起恢复，以及使用回环模拟服务测试快捷键提交、组词拦截、复制和清空。第二条命令会把测试译文写入系统剪贴板。

```sh
cargo run --locked -- --smoke-test
cargo test --locked --test translation_window -- --ignored --nocapture
```

`--desktop-smoke-test` 会额外检查托盘注册、可用平台的热键注册与注销，以及置顶请求。该检查不替代实际按键、托盘点击和中文输入法测试。

| 平台 | 支持的入口 | 系统限制 |
| --- | --- | --- |
| Windows | 托盘、`Ctrl+Alt+Space`、剪贴板版本、原生隐藏和置顶 | 托盘和热键均不可用时，收起退回最小化，可从任务栏恢复。 |
| macOS | 菜单栏图标、`Control+Shift+Space`、剪贴板版本、AppKit 隐藏和置顶 | 按系统的剪贴板访问设置验证读取。 |
| Linux X11 | StatusNotifier 托盘、`Ctrl+Alt+Space`、XFixes 剪贴板版本监听、EWMH 置顶请求 | 收起使用最小化。窗口管理器决定是否执行置顶，缺少 XFixes 时可主动读取剪贴板。 |
| Linux Wayland | StatusNotifier 托盘、GlobalShortcuts Portal、主动读写剪贴板 | 全局呼出取决于桌面支持和用户授权。可从任务切换器或可用的托盘恢复。通用置顶和剪贴板版本监听暂不可用。 |

Linux 桌面可以用以下命令查看当前合成器会话和桌面是否暴露全局快捷键 Portal。接口可见与快捷键实际获准是两项检查。

```sh
printf '%s\n' "$XDG_SESSION_TYPE"
gdbus introspect --session --dest org.freedesktop.portal.Desktop \
  --object-path /org/freedesktop/portal/desktop | grep 'GlobalShortcuts'
```

## 设置验收

1. 在“通用设置”录入快捷键，尝试与另一项重复的组合，确认列表提示冲突。把全局呼出设为“无”后尝试原组合，再从托盘打开设置并重启应用检查状态。Wayland 的授权或拒绝会显示在全局呼出这一行。
2. 调整自动提交计时、剪贴板建议和启动选项。登录项分别通过 Windows 当前用户 Run 注册表、macOS LaunchAgents 和 Linux XDG Autostart 管理。固定程序路径后再开启登录自启，由实际登录会话验收。关掉“启动时显示主窗口”且没有可确认的恢复入口时，应用会显示主窗口。
3. 在“模型管理”添加服务商和模型。服务商可用右键或双击编辑，模型可用双击编辑。服务商改名后仍使用原来的 Key，Key 输入框留空时保留已设置的值。删除服务商会在确认后移除其模型和 Key。
4. 在“提示词管理”保存模板。选中映射后，可直接编辑右侧的显示名称和替换内容。有效修改在停止输入后自动保存，主窗口随即刷新。“无”始终采用空值。
5. 开启诊断后检查配置目录的 `diagnostics.log`，关闭时文件会被删除。日志记录时间与固定事件类型，以及可用时的 HTTP 状态码。

设置冒烟测试打开真实窗口，使用独立临时目录和模拟登录项。

```sh
cargo test --locked --test preferences -- --ignored --nocapture
```

## 外观、字体和导航

在“通用设置”的“外观与字体”可为主窗口和设置窗口切换亚克力和实色，并分别选择界面、原文和译文的字体和字号。原文和译文默认跟随界面。迁移到字体尚未安装的系统时，应用用默认字体显示，配置保留原字体名。系统关闭透明效果或使用高对比度时，窗口采用实色。Linux 当前采用实色，Wayland 的窗口位置由合成器管理。

主窗口从托盘或快捷键呼出后将焦点放回原文。可用 Tab 和 Shift+Tab 切换焦点，用 Enter 或空格操作聚焦按钮。普通 Enter 在原文框内换行。需要结束后台进程时，可从托盘选择“退出”。

把自己的正方形 PNG 保存为 `assets/icon.png` 即可替换图标。重新构建后，托盘和发布包会使用这个文件。

## 配置与请求检查

```sh
cargo test --locked
cargo run --locked -- --check-config
```

测试使用本机回环地址和测试密钥，覆盖配置修复、密钥读写、模板替换、两种请求体、SSE 分片、逐行和普通 JSON、错误回退、截断和取消。`--check-config` 只读配置目录，报告恢复的字段和当前模型的密钥状态。可在命令末尾指定测试目录。

### 配置与服务商

在“通用设置”点击“打开配置文件夹”即可打开当前目录。Windows 使用 `%LOCALAPPDATA%\AITranslator`，macOS 使用 `~/Library/Application Support/AITranslator`，Linux 使用 `~/.aitranslator`。配置文件为 `settings.json`。缺失字段采用默认值，快捷键的显式 `null` 表示“无”。读到损坏的 JSON 时先使用默认值。显式保存前保留原始损坏文件。出厂配置包含目标语言与附加要求映射，服务商和模型列表为空。

可把以下示例保存到单独目录的 `settings.json`，然后运行 `--check-config` 检查读取结果。示例网址用于说明格式。

```json
{
  "version": 2,
  "providers": [
    {
      "id": "example",
      "name": "示例服务商",
      "base_url": "https://example.test/v1",
      "protocol": "chat_completions",
      "models": [{"name": "model-name", "alias": "模型别名"}]
    }
  ]
}
```

- `base_url` 可填写到 `/v1` 等基址，或填写完整的 `/responses` 或 `/chat/completions` 端点。接口与完整端点必须匹配。使用 HTTPS，本机回环服务可用 HTTP。请求拒绝带用户信息、查询参数或片段的网址，以及 HTTP 重定向。
- 服务商 ID 用于关联 API Key。服务商名称忽略大小写去重，每个服务商内的 API 模型名保留大小写并按完整名称去重。同名条目保留首个合法值。服务商和模型按显示名称降序排列，模型别名可重复。选中的模型保存在 `selection.model`，值为 API 模型名。
- 应用可读取版本 1 配置，并把选中的模型 ID 换为 API 模型名。主窗口保存选项时写出版本 2，也可执行 `cargo run --locked -- --upgrade-config` 显式保存。已配置可用的 API Key 时，可用 `--check-connection` 发送一次简短合成文本来验证服务。
- `protocol` 支持 `responses` 和 `chat_completions`。默认优化方案为 `generic`，默认不增加厂商专用字段。选择厂商策略并显式启用 `optimize` 时，才应用适配参数。仅在 HTTP 400 或 422 明确拒绝该参数时回退一次。
- API Key 放在使用 XChaCha20-Poly1305 加密的 `apikey.enc`，本地随机加密材料放在同目录的 `apikey.key`。两个文件应受当前用户目录的权限保护。复制整个配置目录会包含两者，不适合用于分享或提交。
- 模板校验要求 `{{target_language}}`、`{{addition}}` 和 `{{input}}` 各一次。两对翻译标签依次出现，第二对包住 `{{input}}`。校验只分析模板，替换值按原文插入。
- 传输默认连接超时 10 秒，等待首段与读取空闲各 60 秒，总上限 300 秒。调用方通过取消令牌停止请求，可保留此前收到的片段。服务明确截断或缺少完成信号时，译文标为未完成。

## 用 Git 迁移

在原仓库运行以下命令，把 ZIP 带到目标系统。解压目录可直接运行 `cargo run --locked`。

```sh
git archive --format=zip --prefix=ai-translator/ -o ai-translator-source.zip HEAD
```

归档包含源码、锁文件、工具链版本和本说明。

## 构建发布包

在对应操作系统上运行构建脚本。默认输出到 `target/packages`，可执行文件以仓库中 `Cargo.toml` 的版本为准。

| 平台 | 构建方式 | 包 |
| --- | --- | --- |
| Windows | 安装 WiX 6 后运行 `pwsh -File packaging/package-windows.ps1` | 当前用户 MSI，默认安装到 `%LOCALAPPDATA%\Programs\AITranslator` |
| Ubuntu 或 Debian | `sh packaging/package-linux.sh` | 当前架构 DEB，最低 glibc 版本由构建产物确定 |
| macOS | `sh packaging/package-macos.sh` | 当前架构 DMG，包含使用本机临时签名的应用 |

Windows 构建脚本调用 WiX 生成 MSI。可双击安装包，或用 `msiexec /i 包名.msi` 安装。 [WiX 构建命令](https://docs.firegiant.com/wix/tools/wixexe/)、[Windows Installer 命令](https://learn.microsoft.com/en-us/windows/desktop/msi/standard-installer-command-line-options)

Windows 可执行文件使用 Visual C++ v14 运行库。 [Microsoft 运行库下载](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist/)

## 发布验收

- 拖动窗口边缘和角落，在最小尺寸、默认尺寸及高 DPI 下检查两栏滚动、操作按钮和下拉菜单。移动到另一显示器再收起呼出，拔掉显示器后重新呼出，确认标题区仍可操作。
- 用原生中文输入法完成组词、候选选择、取消及换行。用屏幕阅读器或系统无障碍检查工具确认原文、译文、翻译、复制、下拉选项和错误提示可识别。
- 从安装包启动应用，检查托盘和图标。切换亚克力与实色，验证设置在重启后生效。最后检查隐藏恢复、退出和登录自启。

下面的命令使用测试输入记录从呼出到原文可编辑的渲染时刻，以及从提交到首段译文进入渲染流程的用时。翻译测试连接本机模拟服务。

```sh
cargo run --release --locked -- --smoke-test
cargo test --release --locked --test translation_window -- --ignored --nocapture
```
