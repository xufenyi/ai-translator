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
