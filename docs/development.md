# 开发者入口

[返回项目首页](../README.md) · [使用说明](user-guide.md)

AI 翻译器是使用 [Rust](https://github.com/rust-lang/rust) 和 [GPUI](https://github.com/zed-industries/gpui) 编写的桌面应用。建议在目标操作系统上编译并运行，以便验证窗口、剪贴板、通知区域和全局快捷键。以下命令都在包含 `Cargo.toml` 的项目根目录执行。

## 准备编译环境

三个平台都通过 Rustup 安装 Rust。项目固定工具链 **1.100.0**，并通过 `Cargo.lock` 锁定依赖。首次构建需要下载工具链和依赖。运行 `rustc -vV` 可核对版本和目标架构。[工具链配置](../rust-toolchain.toml)

### Windows

1. 安装 Visual Studio 或 Visual Studio Build Tools，选择「使用 C++ 的桌面开发」，包含 MSVC 工具链和 Windows SDK。SDK 的资源编译工具用于给可执行文件嵌入图标。
2. 用 Rustup 安装 Windows **MSVC** 目标。一般 Intel 或 AMD 电脑使用 `x86_64-pc-windows-msvc`，Windows on ARM 可使用 `aarch64-pc-windows-msvc`，并安装对应架构的 MSVC 工具。
3. 打开 PowerShell 执行下面的 Cargo 命令。若找不到 MSVC 链接器或资源编译器，使用对应架构的 Developer PowerShell 重试。

### Linux

安装 C/C++ 构建工具、`pkg-config` 和 Fontconfig、X11、Wayland、xkbcommon 的开发库。Ubuntu 和 Debian 可用以下命令准备构建依赖，其他发行版使用对应的包名。

~~~sh
sudo apt install build-essential pkg-config libfontconfig-dev libwayland-dev \
  libx11-dev libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev libvulkan1
~~~

在可用的 X11 或 Wayland 图形会话中运行应用，确认系统有可用的 Vulkan 或 EGL 图形驱动。测试中文字体时可安装 `fonts-noto-cjk`。全局快捷键和托盘需要在目标桌面环境中单独验证。

### macOS

1. 运行 `xcode-select --install` 安装 Xcode Command Line Tools。
2. 用 Rustup 安装本机架构的工具链。Apple 芯片使用 `aarch64-apple-darwin`，Intel 芯片使用 `x86_64-apple-darwin`。
3. 在 macOS 的桌面会话中执行下面的命令，随后验证菜单栏图标、全局快捷键、剪贴板和窗口材质。

## 构建与运行

这些 Cargo 命令在 Windows PowerShell、Linux 和 macOS 终端中使用相同的写法。

~~~sh
# Debug
cargo build --locked
cargo run --locked

# Release
cargo build --release --locked
cargo run --release --locked
~~~

| 平台 | Debug 可执行文件 | Release 可执行文件 |
| --- | --- | --- |
| Windows | `target/debug/ai-translator.exe` | `target/release/ai-translator.exe` |
| Linux、macOS | `target/debug/ai-translator` | `target/release/ai-translator` |

以上路径使用 Cargo 默认的输出目录。显式指定 `--target` 时，输出目录会多一层目标三元组。项目的 Debug 配置默认省略调试符号，使用调试器时可将环境变量 `CARGO_PROFILE_DEV_DEBUG` 设为 `2` 后重建。

需要带源码到另一台电脑时，可以在 Git 仓库中导出指定提交。压缩包包含源码和构建配置，解压后在目标系统构建。

~~~sh
git archive --format=zip --prefix=ai-translator/ -o ai-translator-source.zip HEAD
~~~

## 替换图标和打包

将正方形 PNG 保存为 `assets/icon.png`，然后重新构建。建议使用 1024 × 1024 的透明 PNG，便于生成大图标及缩放。Windows 构建脚本会生成多尺寸 ICO 并嵌入可执行文件。托盘图标也取自该 PNG。macOS 打包脚本会生成 ICNS，Linux 打包脚本会把 PNG 放入桌面图标目录。[原始图标](../assets/icon.png) · [Windows 图标构建脚本](../build.rs)

发布包在目标系统上构建。脚本默认输出到 `target/packages`，版本号取自 `Cargo.toml`。[项目清单](../Cargo.toml)

| 平台 | 运行命令 | 产物 |
| --- | --- | --- |
| Windows | 安装 PowerShell 7 和 WiX 6，运行 `pwsh -File packaging/package-windows.ps1`。ARM64 包添加 `-Architecture arm64`。 | 当前用户 MSI，默认安装到 `%LOCALAPPDATA%\Programs\AITranslator` |
| Ubuntu、Debian | 安装 `dpkg-deb` 和 `readelf` 所在的系统工具包，运行 `sh packaging/package-linux.sh`。 | 当前架构的 DEB。脚本根据可执行文件计算最低 glibc 依赖 |
| macOS | 运行 `sh packaging/package-macos.sh`。 | 当前架构的 DMG，包含使用临时签名的 `.app` |

Windows 包应在没有开发工具的机器上验证 Visual C++ v14 运行库和开始菜单入口。Linux 包应在计划支持的最旧目标发行版上构建和试装。macOS 脚本目前使用 ad hoc 签名，面向用户发布时需要单独安排签名和公证。三个脚本的参数和生成过程可在 [packaging/](../packaging) 查看。

## 代码从哪里读起

| 想修改的行为 | 从这里开始 |
| --- | --- |
| 启动窗口、读取配置、命令行检查 | [src/main.rs](../src/main.rs) |
| 主窗口、剪贴板建议、按钮和菜单 | [src/translator.rs](../src/translator.rs)、[src/translator/view.rs](../src/translator/view.rs)、[src/translator/view/layout.rs](../src/translator/view/layout.rs) |
| 自动提交、取消、流式接收与旧结果管理 | [src/workflow.rs](../src/workflow.rs)、[src/translator/flow.rs](../src/translator/flow.rs) |
| 设置页面、服务商表单、映射自动保存 | [src/preferences.rs](../src/preferences.rs)、[src/preferences/forms.rs](../src/preferences/forms.rs)、[src/preferences/mappings.rs](../src/preferences/mappings.rs) |
| 配置加载和修复、并发保存、密钥存储 | [src/settings.rs](../src/settings.rs)、[src/settings/recovery.rs](../src/settings/recovery.rs)、[src/settings/edit.rs](../src/settings/edit.rs)、[src/secrets.rs](../src/secrets.rs) |
| 提示词、HTTP 请求、流式解码、译文提取 | [src/prompt.rs](../src/prompt.rs)、[src/translation.rs](../src/translation.rs)、[src/translation/wire.rs](../src/translation/wire.rs)、[src/translation/output.rs](../src/translation/output.rs) |
| 托盘、全局快捷键、剪贴板、亚克力和置顶 | [src/desktop.rs](../src/desktop.rs)、[src/desktop/](../src/desktop)、[src/shortcuts.rs](../src/shortcuts.rs) |

主窗口把原文和当前选项组成快照，交给 `Workflow` 管理倒计时、活动请求和已完成结果。提交时以当前配置渲染提示词，在 Tokio 运行时发起请求。分片回到 GPUI 窗口时按请求 ID 更新，避免停止后的旧响应覆盖新译文。修改程序化填入原文的逻辑时，也应让它走 `input_changed`，使翻译按钮和倒计时同步。

### 添加服务商的请求优化

兼容接口的服务商通常可以直接配置。需要为特定协议和模型增加厂商参数时，再添加优化方案。扩展步骤、代码位置和测试方法见[请求优化开发指南](provider-optimization.md)。

## 配置和验证

默认配置目录为 Windows 的 `%LOCALAPPDATA%\AITranslator`、macOS 的 `~/Library/Application Support/AITranslator`、Linux 的 `~/.aitranslator`。开发时可以用 `--config-dir` 指定独立的配置目录。

~~~sh
cargo run --locked -- --config-dir ./target/dev-config
cargo run --locked -- --check-config ./target/dev-config
~~~

`--check-config` 只读取配置并报告所选模型及密钥配置状态。需要显式迁移旧配置时可对专用测试目录执行 `--upgrade-config`。配置有效且已填入密钥后，`--check-connection` 会发送一次短文本请求，使用基础请求体测试连接。

`settings.json` 当前为版本 2。服务商 ID 用于关联加密存储中的 Key，服务商改名时应保留 ID。模型以完整 API 名作为选择值，显示别名可独立修改。快捷键的 `null` 表示已停用。真实 Key 由 [SecretStore](../src/secrets.rs) 保存到 `apikey.enc`，本地解密材料在同目录的 `apikey.key`。测试和截图使用模拟值。

### 检查命令

~~~sh
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
~~~

以下测试打开真实窗口，需要在图形会话里运行。翻译测试连接本机模拟服务并会短暂使用系统剪贴板，设置测试使用独立配置目录和模拟登录项。

~~~sh
cargo run --locked -- --smoke-test
cargo run --locked -- --desktop-smoke-test
cargo test --locked --test translation_window -- --ignored --nocapture
cargo test --locked --test preferences -- --ignored --nocapture
cargo test --release --locked --test translation_window -- --ignored --nocapture
~~~

发行前建议从安装包运行一次，检查原生输入法、剪贴板取用、自动和手动提交、流式停止、键盘导航，以及高 DPI、多显示器、登录自启和呼出。报告 Linux 桌面问题时记录 X11 或 Wayland，以及是否允许了全局快捷键。
