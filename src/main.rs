mod desktop;
mod preferences;
mod probe;
mod shortcuts;
mod workflow;

use ai_translator::settings::{Settings, SettingsStore};

use gpui::{
    App, AppContext as _, Bounds, KeyBinding, WindowBounds, WindowDecorations, WindowOptions,
    actions, px, size,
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
    let store = if let Some(directory) = flow_directory.or(settings_directory) {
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
    gpui_platform::application().run(move |cx: &mut App| {
        gpui_component::init(cx);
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
        let bounds = Bounds::centered(None, size(px(1000.), px(440.)), cx);
        let opened = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(820.), px(380.))),
                window_decorations: Some(WindowDecorations::Client),
                titlebar: None,
                is_minimizable: false,
                focus: show_at_startup,
                show: show_at_startup,
                app_id: Some("io.aitranslator.desktop".into()),
                ..Default::default()
            },
            move |window, cx| {
                window.set_window_title("AI 翻译器");
                let view = cx.new(|cx| {
                    probe::Probe::new(
                        window,
                        cx,
                        probe::Startup {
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
                cx.new(|cx| Root::new(view, window, cx))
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
