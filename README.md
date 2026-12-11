# AI 翻译器 · 阶段一原型

这是 GPUI 的桌面能力验证程序。左栏可编辑多行原文，右栏是可选取、可复制的只读样稿。“生成样稿”把当前原文显示在右栏，原文为空时使用内置样稿。全部操作在本机运行。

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

## 用 Git 迁移

在原仓库运行以下命令，把 ZIP 带到目标系统。解压目录可直接运行 `cargo run --locked`。

```sh
git archive --format=zip --prefix=ai-translator/ -o ai-translator-phase1.zip HEAD
```

归档包含源码、锁文件、工具链版本和本说明。原始设计和回应文档保留在原工作区。
