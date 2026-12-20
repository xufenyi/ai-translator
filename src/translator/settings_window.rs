use ai_translator::diagnostics::Event;
use gpui::{AppContext, Bounds, Context, Styled, Window, WindowBounds, WindowOptions, px, size};
use gpui_component::Root;

use crate::{desktop, preferences::Preferences, shortcuts};

use super::{Tone, TranslatorWindow};

impl TranslatorWindow {
    pub(super) fn register_shortcut(&mut self, cx: &mut Context<Self>) {
        let bindings = &self.settings.general.shortcuts;
        let value = bindings.show_window.as_deref();
        let os = cx.platform_info().os;
        if value.is_some_and(|value| {
            shortcuts::validate(shortcuts::Kind::ShowWindow, value, bindings, os).is_err()
        }) {
            self.desktop.set_shortcut(None, os);
            self.desktop.report_invalid_shortcut();
        } else {
            self.desktop.set_shortcut(value, os);
        }
        self.update_capabilities(cx);
    }

    pub(super) fn update_capabilities(&self, cx: &mut Context<Self>) {
        self.capabilities.update(cx, |view, cx| {
            *view = self.desktop.capabilities();
            cx.notify();
        });
    }

    pub(super) fn open_preferences(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.cancel_countdown();
        if let Some(handle) = self.preferences
            && handle
                .update(cx, |_, window, cx| {
                    cx.activate(true);
                    desktop::show(window);
                })
                .is_ok()
        {
            cx.notify();
            return;
        }
        if self.preferences_opening {
            return;
        }
        let Some(store) = self.store.clone() else {
            self.report(Tone::Error, "找不到当前用户的配置目录");
            cx.notify();
            return;
        };
        let fallback = self.settings.clone();
        let capabilities = self.capabilities.clone();
        let commands = self.commands.clone();
        let settings_test = self.settings_test;
        let bounds = Bounds::centered(None, size(px(760.), px(645.)), cx);
        let opened = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(590.), px(460.))),
                ..desktop::window_options()
            },
            move |window, cx| {
                #[cfg(target_os = "windows")]
                desktop::set_window_icon(window);
                window.set_window_title("AI 翻译器设置");
                let view = cx.new(|cx| {
                    Preferences::new(
                        window,
                        cx,
                        store,
                        fallback,
                        capabilities,
                        commands,
                        settings_test,
                    )
                });
                cx.new(|cx| Root::new(view, window, cx).bg(gpui::transparent_black()))
            },
        );
        self.preferences_opening = true;
        cx.spawn_in(window, async move |entity, cx| {
            let opened = opened.await;
            let _ = cx.update(|_, cx| {
                entity.update(cx, |this, cx| {
                    this.preferences_opening = false;
                    match opened {
                        Ok(handle) => {
                            this.preferences = Some(handle);
                            cx.activate(true);
                        }
                        Err(_) => this.report(Tone::Error, "无法打开设置窗口"),
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }

    pub(super) fn reload_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(store) = self.store.as_ref() else {
            return;
        };
        let loaded = match store.load() {
            Ok(loaded) => loaded,
            Err(error) => {
                self.config_notice = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let previous = std::mem::replace(&mut self.settings, loaded.settings);
        if previous.appearance != self.settings.appearance {
            self.refresh_fonts(cx);
            self.refresh_material(window, cx);
        }
        self.config_notice =
            (!loaded.notices.is_empty()).then(|| "部分配置已恢复，请检查设置".into());
        if previous.general.shortcuts != self.settings.general.shortcuts {
            if !shortcuts::rebind(&self.settings.general.shortcuts, cx) {
                self.config_notice = Some("部分应用内快捷键无效或重复".into());
            }
            if previous.general.shortcuts.show_window != self.settings.general.shortcuts.show_window
            {
                self.register_shortcut(cx);
            }
        }
        if previous.general.watch_clipboard != self.settings.general.watch_clipboard {
            self.clipboard_task.take();
            self.suggestion = None;
            self.clipboard_version = None;
            if self.settings.general.watch_clipboard && self.desktop.capabilities().clipboard {
                self.watch_clipboard(window, cx);
            }
        }
        self.cancel_countdown();
        if !self.source.read(cx).is_composing() {
            self.sync_input(window, cx);
        }
        self.check_availability();
        self.configure_diagnostics(Event::PreferencesSaved);
        cx.notify();
    }
}
