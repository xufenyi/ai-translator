mod desktop;
mod probe;

use gpui::{
    App, AppContext as _, Bounds, KeyBinding, WindowBounds, WindowDecorations, WindowOptions,
    actions, px, size,
};
use gpui_component::Root;

actions!(translator_probe, [HideWindow, MakeSample, CopyResult]);

const KEY_CONTEXT: &str = "TranslatorProbe";

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|arg| arg == "--check-config") {
        if let Err(error) = check_config(&args[1..]) {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }
    let desktop_test = args.iter().any(|arg| arg == "--desktop-smoke-test");
    let smoke_test = desktop_test || args.iter().any(|arg| arg == "--smoke-test");
    gpui_platform::application().run(move |cx: &mut App| {
        gpui_component::init(cx);
        let (submit, copy) = if cfg!(target_os = "macos") {
            ("cmd-enter", "cmd-shift-c")
        } else {
            ("ctrl-enter", "ctrl-shift-c")
        };
        cx.bind_keys([
            KeyBinding::new("escape", HideWindow, Some(KEY_CONTEXT)),
            KeyBinding::new(submit, MakeSample, Some(KEY_CONTEXT)),
            KeyBinding::new(copy, CopyResult, Some(KEY_CONTEXT)),
        ]);
        let bounds = Bounds::centered(None, size(px(1000.), px(440.)), cx);
        let opened = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(820.), px(380.))),
                window_decorations: Some(WindowDecorations::Client),
                titlebar: None,
                is_minimizable: false,
                app_id: Some("io.aitranslator.Probe".into()),
                ..Default::default()
            },
            move |window, cx| {
                window.set_window_title("AI 翻译器");
                let view = cx.new(|cx| probe::Probe::new(window, cx, smoke_test, desktop_test));
                cx.new(|cx| Root::new(view, window, cx))
            },
        );
        cx.spawn(async move |cx| {
            if let Err(error) = opened.await {
                eprintln!("无法打开 GPUI 窗口：{error:#}");
                std::process::exit(1);
            }
            cx.update(|cx| cx.activate(true));
        })
        .detach();
    });
}

fn check_config(args: &[std::ffi::OsString]) -> Result<(), Box<dyn std::error::Error>> {
    use ai_translator::{
        secrets::SecretStore,
        settings::{RecoveryNotice, SettingsStore},
    };

    let store = match args {
        [] => SettingsStore::for_current_user()?,
        [directory] if !directory.is_empty() => SettingsStore::new(directory),
        _ => return Err("用法：ai-translator --check-config [配置目录]".into()),
    };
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
