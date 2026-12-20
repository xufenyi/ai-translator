#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod appearance;
mod desktop;
mod preferences;
mod shortcuts;
mod translator;
mod workflow;

use ai_translator::settings::{Settings, SettingsStore};

use gpui::{
    App, AppContext as _, KeyBinding, Styled, TitlebarOptions, WindowBounds, WindowDecorations,
    WindowOptions, actions, px, size,
};
use gpui_component::Root;

actions!(
    translator,
    [
        HideWindow,
        Translate,
        StopTranslation,
        CopyResult,
        OpenSettings,
        ConfirmEdit,
        CancelEdit
    ]
);

const KEY_CONTEXT: &str = "Translator";

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    #[cfg(all(windows, not(debug_assertions)))]
    if !args.is_empty() {
        use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        // A terminal launch can display diagnostics while an ordinary launch stays graphical.
        let _ = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
    if args.first().is_some_and(|arg| arg == "--version") {
        println!("ai-translator {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if let Some(command @ ("--check-config" | "--upgrade-config" | "--check-connection")) =
        args.first().and_then(|arg| arg.to_str())
    {
        if let Err(error) = config_command(command, &args[1..]) {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }
    let desktop_test = args.iter().any(|arg| arg == "--desktop-smoke-test");
    let smoke_test = desktop_test || args.iter().any(|arg| arg == "--smoke-test");
    let flow_directory = args
        .windows(2)
        .find(|pair| pair[0] == "--translation-smoke-test")
        .map(|pair| &pair[1]);
    let flow_test = flow_directory.is_some();
    let settings_directory = args
        .windows(2)
        .find(|pair| pair[0] == "--settings-smoke-test")
        .map(|pair| &pair[1]);
    let settings_test = settings_directory.is_some();
    let alternate_directory = args
        .windows(2)
        .find(|pair| pair[0] == "--config-dir")
        .map(|pair| &pair[1]);
    let store = if let Some(directory) = flow_directory
        .or(settings_directory)
        .or(alternate_directory)
    {
        Ok(SettingsStore::new(directory))
    } else {
        SettingsStore::for_current_user()
    };
    let (mut settings, mut notice) = match &store {
        Ok(store) => match store.load() {
            Ok(loaded) => (
                loaded.settings,
                (!loaded.notices.is_empty()).then(|| "已恢复部分配置，请检查设置".to_owned()),
            ),
            Err(error) => (Settings::default(), Some(error.to_string())),
        },
        Err(error) => (Settings::default(), Some(error.to_string())),
    };
    if smoke_test {
        settings = Settings::default();
        notice = None;
    }
    let app = gpui_platform::application().with_assets(gpui_kit_assets::AllAssets);
    app.run(move |cx: &mut App| {
        gpui_component::init(cx);
        shortcuts::bind_editor_navigation(cx);
        if !shortcuts::rebind(&settings.general.shortcuts, cx) {
            notice = Some("已忽略无效或重复的主窗口快捷键".into());
        }
        cx.bind_keys([
            KeyBinding::new("escape", CancelEdit, Some("TranslatorPreferences")),
            KeyBinding::new(
                "enter",
                ConfirmEdit,
                Some("TranslatorPreferences > PrefConfirm"),
            ),
        ]);
        let show_at_startup =
            settings.general.show_at_startup || smoke_test || flow_test || settings_test;
        let bounds = desktop::initial_bounds(size(px(1000.), px(520.)), cx);
        let opened = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(620.), px(380.))),
                window_decorations: Some(WindowDecorations::Client),
                // GPUI enables the AppKit resize frame only with a titlebar.
                titlebar: cfg!(target_os = "macos").then(|| TitlebarOptions {
                    appears_transparent: true,
                    ..Default::default()
                }),
                app_owns_titlebar_drag: cfg!(target_os = "macos"),
                is_minimizable: false,
                focus: show_at_startup,
                show: show_at_startup,
                ..desktop::window_options()
            },
            move |window, cx| {
                #[cfg(target_os = "macos")]
                window.set_native_titlebar_visibility(false);
                #[cfg(target_os = "windows")]
                desktop::set_window_icon(window);
                window.set_window_title("AI 翻译器");
                let view = cx.new(|cx| {
                    translator::TranslatorWindow::new(
                        window,
                        cx,
                        translator::Startup {
                            store: store.ok(),
                            settings,
                            notice,
                            smoke_test,
                            desktop_test,
                            flow_test,
                            settings_test,
                        },
                    )
                });
                cx.new(|cx| Root::new(view, window, cx).bg(gpui::transparent_black()))
            },
        );
        cx.spawn(async move |cx| {
            if let Err(error) = opened.await {
                eprintln!("无法打开 GPUI 窗口：{error:#}");
                std::process::exit(1);
            }
            if show_at_startup {
                cx.update(|cx| cx.activate(true));
            }
        })
        .detach();
    });
}

fn config_command(
    command: &str,
    args: &[std::ffi::OsString],
) -> Result<(), Box<dyn std::error::Error>> {
    use ai_translator::{
        secrets::SecretStore,
        settings::{RecoveryNotice, SettingsStore},
    };

    let store = match args {
        [] => SettingsStore::for_current_user()?,
        [directory] if !directory.is_empty() => SettingsStore::new(directory),
        _ => return Err(format!("用法：ai-translator {command} [配置目录]").into()),
    };
    if command == "--upgrade-config" {
        store.update(|_| {})?;
        println!("配置已保存为当前版本");
        return Ok(());
    }
    if command == "--check-connection" {
        return check_connection(&store);
    }
    let loaded = store.load()?;
    println!("配置目录  {}", store.directory().display());
    for notice in loaded.notices {
        match notice {
            RecoveryNotice::InvalidDocument => println!("配置文件无效，当前使用出厂默认值"),
            RecoveryNotice::InvalidField(field) => println!("已恢复无效字段  {field}"),
            RecoveryNotice::InvalidEntry { field, index } => {
                println!("已忽略无效条目  {field}[{index}]")
            }
            RecoveryNotice::SelectionRepaired => println!("已恢复失效的选择"),
        }
    }
    let settings = loaded.settings;
    println!("服务商数量  {}", settings.providers.len());
    if let Some((provider, model)) = settings.selected_model() {
        println!("当前模型  {} · {}", provider.name, model.display_name());
        let configured = SecretStore::new(store.directory())
            .get(&provider.id)?
            .is_some();
        println!(
            "API Key  {}",
            if configured {
                "已配置"
            } else {
                "尚未配置"
            }
        );
    } else {
        println!("尚未选择模型");
    }
    Ok(())
}

fn check_connection(store: &SettingsStore) -> Result<(), Box<dyn std::error::Error>> {
    use std::time::Duration;

    use ai_translator::{
        secrets::SecretStore,
        translation::{CancellationToken, Finish, Timeouts, TranslationClient, TranslationRequest},
    };

    let mut settings = store.load()?.settings;
    // Send a single request and leave the provider's saved optimization setting intact.
    for provider in &mut settings.providers {
        provider.optimize = false;
    }
    let request =
        TranslationRequest::from_settings(&settings, &SecretStore::new(store.directory()), "Hi.")?;
    let client = TranslationClient::new(Timeouts {
        total: Duration::from_secs(20),
        ..Timeouts::default()
    })?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let finish = runtime.block_on(client.translate(&request, &CancellationToken::new(), |_| {}))?;
    if finish != Finish::Completed {
        return Err(format!("测试请求未完整结束（{finish:?}）").into());
    }
    println!("已验证所选模型能返回完整译文");
    Ok(())
}
