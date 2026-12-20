mod flow;
mod presentation;
mod settings_window;
mod view;

use std::time::Duration;

use ai_translator::{
    diagnostics::{self, Event},
    secrets::SecretStore,
    settings::{Settings, SettingsStore},
    translation::{Timeouts, TranslationClient},
};
use gpui::{
    AppContext, ClipboardItem, Context, Entity, EntityInputHandler, Focusable, Keystroke, Task,
    Window, WindowHandle,
};
use gpui_component::{
    Root,
    input::{InputEvent, TextareaState},
};
use tokio::runtime::{Builder, Runtime};

use crate::{
    desktop::{self, Command, Desktop},
    workflow::Workflow,
};

pub(crate) struct Startup {
    pub(crate) store: Option<SettingsStore>,
    pub(crate) settings: Settings,
    pub(crate) notice: Option<String>,
    pub(crate) smoke_test: bool,
    pub(crate) desktop_test: bool,
    pub(crate) flow_test: bool,
    pub(crate) settings_test: bool,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum MenuKind {
    Target,
    Addition,
    Model,
}

#[derive(Clone, Copy, Debug)]
enum Tone {
    Info,
    Warning,
    Error,
}

pub(crate) struct TranslatorWindow {
    source: Entity<TextareaState>,
    output: Entity<TextareaState>,
    #[cfg(target_os = "macos")]
    titlebar_drag: Option<desktop::TitlebarDrag>,
    desktop: Desktop,
    commands: async_channel::Sender<Command>,
    capabilities: Entity<desktop::Capabilities>,
    preferences: Option<WindowHandle<Root>>,
    preferences_opening: bool,
    settings_test: bool,
    pinned: bool,
    clipboard_task: Option<Task<()>>,
    clipboard_version: Option<u64>,
    suggestion: Option<String>,
    notice: Option<String>,
    tone: Tone,
    config_notice: Option<String>,
    settings: Settings,
    store: Option<SettingsStore>,
    secrets: Option<SecretStore>,
    client: Option<(Runtime, TranslationClient)>,
    unavailable: Option<String>,
    workflow: Workflow,
    timer_task: Option<Task<()>>,
    response_task: Option<Task<()>>,
    open_menu: Option<MenuKind>,
    hovering_translate: bool,
    composing: bool,
    hidden: bool,
    presentation: presentation::Presentation,
    timings: presentation::Timings,
}

impl TranslatorWindow {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>, startup: Startup) -> Self {
        let Startup {
            store,
            settings,
            notice,
            smoke_test,
            desktop_test,
            flow_test,
            settings_test,
        } = startup;
        let source = cx.new(|cx| TextareaState::new(window, cx).placeholder("输入或粘贴多行原文…"));
        let output = cx.new(|cx| TextareaState::new(window, cx).placeholder("译文将在此显示"));
        let (sender, receiver) = async_channel::unbounded();
        #[allow(unused_mut)]
        let mut desktop = Desktop::new(
            window,
            sender.clone(),
            flow_test || settings_test || (smoke_test && !desktop_test),
        );
        let capabilities = cx.new(|_| desktop.capabilities());

        cx.spawn_in(window, async move |entity, cx| {
            while let Ok(command) = receiver.recv().await {
                let result = cx.update(|window, cx| {
                    entity.update(cx, |this, cx| this.command(command, window, cx))
                });
                if !matches!(result, Ok(Ok(()))) {
                    break;
                }
            }
        })
        .detach();

        let entity = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            entity.update(cx, |this, cx| this.hide(window, cx)).is_err()
        });

        cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                this.suggestion = None;
                this.cancel_countdown();
                cx.notify();
            } else {
                if window.is_visible() {
                    this.hidden = false;
                }
                if this.clipboard_task.is_some() {
                    this.poll_clipboard(cx);
                }
            }
        })
        .detach();
        cx.observe_window_visibility(window, |this, visibility, window, cx| {
            if !visibility.is_visible() {
                this.cancel_countdown();
                cx.notify();
            } else if window.is_window_active() {
                this.hidden = false;
            }
        })
        .detach();
        cx.observe_window_appearance(window, |this, window, cx| {
            this.refresh_fonts(cx);
            this.refresh_material(window, cx);
        })
        .detach();
        cx.subscribe_in(
            &source,
            window,
            |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    this.input_changed(window, cx);
                }
            },
        )
        .detach();
        cx.observe_in(&source, window, |this, input, window, cx| {
            let composing = input.read(cx).is_composing();
            if this.composing != composing {
                this.composing = composing;
                if composing {
                    this.cancel_countdown();
                    cx.notify();
                } else {
                    this.input_changed(window, cx);
                }
            }
        })
        .detach();

        source.update(cx, |input, cx| input.focus(window, cx));
        if smoke_test {
            Self::run_smoke_test(window, cx, desktop_test);
        }
        if flow_test {
            Self::run_translation_smoke_test(window, cx);
        }

        let secrets = store
            .as_ref()
            .map(|store| SecretStore::new(store.directory()));
        let client = TranslationClient::new(Timeouts::default())
            .ok()
            .and_then(|client| {
                Builder::new_multi_thread()
                    .worker_threads(1)
                    .enable_all()
                    .build()
                    .ok()
                    .map(|runtime| (runtime, client))
            });
        #[cfg(target_os = "linux")]
        if let Some((runtime, _)) = &client {
            desktop.start_portal(runtime);
        }
        let mut view = Self {
            source,
            output,
            #[cfg(target_os = "macos")]
            titlebar_drag: None,
            desktop,
            commands: sender,
            capabilities,
            preferences: None,
            preferences_opening: false,
            settings_test,
            pinned: false,
            clipboard_task: None,
            clipboard_version: None,
            suggestion: None,
            notice: None,
            tone: Tone::Info,
            config_notice: notice,
            settings,
            store,
            secrets,
            client,
            unavailable: None,
            workflow: Workflow::default(),
            timer_task: None,
            response_task: None,
            open_menu: None,
            hovering_translate: false,
            composing: false,
            hidden: false,
            presentation: presentation::Presentation::default(),
            timings: presentation::Timings {
                enabled: smoke_test || flow_test,
                ..Default::default()
            },
        };
        view.refresh_fonts(cx);
        view.refresh_material(window, cx);
        view.check_availability();
        view.register_shortcut(cx);
        if view.settings.general.watch_clipboard
            && view.desktop.capabilities().clipboard
            && !smoke_test
            && !flow_test
            && !settings_test
        {
            view.watch_clipboard(window, cx);
        }
        if view.settings.general.pin_at_startup && desktop::supports_top(window) {
            view.command(Command::ToggleTop, window, cx);
        }
        if !view.settings.general.show_at_startup && !smoke_test && !flow_test && !settings_test {
            if view.desktop.has_restore_shortcut() {
                view.hidden = true;
            } else {
                view.config_notice =
                    Some("当前没有可确认的后台呼出入口，启动时将显示主窗口".into());
                let this = cx.weak_entity();
                window.defer(cx, move |window, cx| {
                    let _ = this.update(cx, |this, cx| this.command(Command::Show, window, cx));
                });
            }
        }
        if !smoke_test && !flow_test && !settings_test {
            view.configure_diagnostics(Event::ApplicationStarted);
        }
        if settings_test {
            let this = cx.weak_entity();
            window.defer(cx, move |window, cx| {
                let _ = this.update(cx, |this, cx| this.open_preferences(window, cx));
            });
        }
        view
    }

    fn run_smoke_test(window: &Window, cx: &Context<Self>, desktop_test: bool) {
        cx.spawn_in(window, async move |entity, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(350))
                .await;
            let started = cx.update(|window, cx| {
                entity.update(cx, |this, cx| {
                    this.source.update(cx, |input, cx| {
                        input.set_value("中文\n第二行 😀", window, cx)
                    });
                    this.output.update(cx, |input, cx| {
                        input.set_value("中文\n第二行 😀", window, cx)
                    });
                    this.hide(window, cx);
                })
            });
            assert!(
                matches!(started, Ok(Ok(()))),
                "GPUI window did not finish opening"
            );
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let finished = cx.update(|window, cx| {
                entity.update(cx, |this, cx| {
                    this.command(Command::Show, window, cx);
                    assert_eq!(this.source.read(cx).value().as_ref(), "中文\n第二行 😀");
                    assert_eq!(this.output.read(cx).value().as_ref(), "中文\n第二行 😀");
                    if desktop_test {
                        assert!(this.desktop.has_tray(), "{}", this.desktop.status());
                        if this.desktop.can_register() {
                            assert!(this.desktop.hotkey_enabled(), "{}", this.desktop.status());
                            #[cfg(target_os = "windows")]
                            this.desktop.verify_conflict(cx.platform_info().os);
                            this.desktop.set_shortcut(None, cx.platform_info().os);
                            assert!(!this.desktop.hotkey_enabled(), "{}", this.desktop.status());
                            this.desktop.set_shortcut(
                                this.settings.general.shortcuts.show_window.as_deref(),
                                cx.platform_info().os,
                            );
                            assert!(this.desktop.hotkey_enabled(), "{}", this.desktop.status());
                        }
                        if desktop::supports_top(window) {
                            this.command(Command::ToggleTop, window, cx);
                            assert!(this.pinned, "{:?}", this.notice);
                            this.command(Command::ToggleTop, window, cx);
                            assert!(!this.pinned, "{:?}", this.notice);
                        }
                        println!("Desktop smoke test passed: {}", this.desktop.status());
                    }
                })
            });
            assert!(matches!(finished, Ok(Ok(()))), "GPUI window was not reused");
            cx.background_executor()
                .timer(Duration::from_millis(130))
                .await;
            cx.update(|window, cx| {
                if window.is_window_active() && window.is_visible() {
                    let focus = entity
                        .update(cx, |this, cx| this.source.focus_handle(cx))
                        .expect("source focus");
                    assert!(focus.is_focused(window), "source is focused after recall");
                    window.dispatch_keystroke(Keystroke::parse("tab").unwrap(), cx);
                    assert!(!focus.is_focused(window), "Tab reaches the next control");
                    window.dispatch_keystroke(Keystroke::parse("shift-tab").unwrap(), cx);
                    assert!(
                        focus.is_focused(window),
                        "Shift+Tab returns to the source editor"
                    );
                }
                window.resize(gpui::size(gpui::px(640.), gpui::px(410.)));
            })
            .expect("resize smoke test window");
            cx.background_executor()
                .timer(Duration::from_millis(180))
                .await;
            cx.update(|window, cx| {
                let checked = entity.update(cx, |this, cx| {
                    if this.timings.show_requested.is_some() {
                        println!("recall-to-input-ready unavailable with current activation state");
                    }
                    assert_eq!(this.source.read(cx).value().as_ref(), "中文\n第二行 😀");
                    assert_eq!(this.output.read(cx).value().as_ref(), "中文\n第二行 😀");
                    assert!(window.viewport_size().width >= gpui::px(300.));
                    println!(
                        "GPUI smoke test passed: window, multiline text, resize, hide and restore"
                    );
                    this.command(Command::Quit, window, cx);
                });
                assert!(checked.is_ok(), "verify resized smoke test window");
            })
            .expect("smoke test window");
        })
        .detach();
    }

    fn run_translation_smoke_test(window: &Window, cx: &Context<Self>) {
        cx.spawn_in(window, async move |entity, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(450))
                .await;
            cx.update(|window, cx| {
                let submit_key = entity
                    .update(cx, |this, cx| {
                        assert!(this.unavailable.is_none(), "{:?}", this.unavailable);
                        this.source.update(cx, |source, cx| {
                            source.replace_and_mark_text_in_range(None, "ni", None, window, cx);
                            assert!(source.is_composing());
                        });
                        this.settings.general.shortcuts.translate.clone().unwrap()
                    })
                    .expect("open translation view");
                let submit = Keystroke::parse_with_os(&submit_key, cx.platform_info().os).unwrap();
                window.dispatch_keystroke(submit.clone(), cx);
                entity
                    .update(cx, |this, cx| {
                        assert!(this.workflow.active_id().is_none());
                        assert!(this.workflow.countdown.is_none());
                        this.source.update(cx, |source, cx| {
                            source.replace_text_in_range(None, "Hello, mock!", window, cx);
                            assert!(!source.is_composing());
                        });
                        assert_eq!(this.source.read(cx).value().as_ref(), "Hello, mock!");

                        this.clear(window, cx);
                        assert!(!this.workflow.can_start());
                        let auto_submit =
                            std::mem::replace(&mut this.settings.general.auto_submit, false);
                        this.suggestion = Some("Hello, mock!".into());
                        this.accept_clipboard(window, cx);
                        assert_eq!(this.source.read(cx).value().as_ref(), "Hello, mock!");
                        assert!(this.suggestion.is_none());
                        assert!(
                            this.workflow.can_start(),
                            "taking a clipboard suggestion should enable translation"
                        );
                        assert!(this.workflow.countdown.is_none());
                        this.settings.general.auto_submit = auto_submit;
                    })
                    .expect("translation view");
                window.dispatch_keystroke(submit.clone(), cx);
                window.dispatch_keystroke(submit, cx);
                entity
                    .update(cx, |this, _| {
                        assert!(this.workflow.active_id().is_some(), "{:?}", this.notice);
                    })
                    .expect("translation view");
            })
            .expect("open smoke test window");
            let deadline = std::time::Instant::now() + Duration::from_secs(8);
            loop {
                assert!(
                    std::time::Instant::now() < deadline,
                    "translation smoke test timed out"
                );
                cx.background_executor()
                    .timer(Duration::from_millis(30))
                    .await;
                let finished = cx
                    .update(|window, cx| {
                        entity.update(cx, |this, cx| {
                            if this.workflow.active_id().is_some() {
                                return false;
                            }
                            assert_eq!(this.output.read(cx).value().as_ref(), "模拟译文");
                            assert!(this.workflow.can_copy());
                            this.submit(None, window, cx);
                            assert!(this.workflow.active_id().is_none());
                            let previous_clipboard = cx.read_from_clipboard();
                            this.copy_result(cx);
                            let copied = cx.read_from_clipboard().and_then(|item| item.text());
                            if let Some(item) = previous_clipboard {
                                cx.write_to_clipboard(item);
                            }
                            assert_eq!(copied.as_deref(), Some("模拟译文"));
                            this.clear(window, cx);
                            assert!(this.source.read(cx).value().is_empty());
                            assert!(this.output.read(cx).value().is_empty());
                            true
                        })
                    })
                    .expect("smoke test window")
                    .expect("translation view");
                if finished {
                    break;
                }
            }

            let deadline = std::time::Instant::now() + Duration::from_secs(8);
            let mut configured = false;
            loop {
                assert!(
                    std::time::Instant::now() < deadline,
                    "automatic translation smoke test timed out"
                );
                cx.background_executor()
                    .timer(Duration::from_millis(30))
                    .await;
                let ready = cx
                    .update(|window, cx| {
                        entity.update(cx, |this, cx| {
                            if !configured && window.is_window_active() && window.is_visible() {
                                this.source.update(cx, |source, cx| {
                                    source.set_value("Draft, mock!", window, cx)
                                });
                                this.input_changed(window, cx);
                                assert!(this.workflow.countdown.is_some());
                                this.menu_opened(MenuKind::Addition, true, cx);
                                this.menu_opened(MenuKind::Addition, false, cx);
                                assert!(this.workflow.countdown.is_none());
                                this.suggestion = Some("Automatic, mock!".into());
                                this.accept_clipboard(window, cx);
                                assert!(this.workflow.countdown.is_some());
                                configured = true;
                            }
                            if this.workflow.streaming() {
                                assert!(!this.workflow.can_copy());
                                this.stop(window, cx);
                                assert_eq!(this.output.read(cx).value().as_ref(), "模拟");
                                assert!(this.workflow.can_copy());
                                return true;
                            }
                            false
                        })
                    })
                    .expect("open smoke test window")
                    .expect("translation view");
                if ready {
                    break;
                }
            }
            cx.update(|_, cx| {
                println!("Translation smoke test passed");
                cx.quit();
            })
            .expect("smoke test window");
        })
        .detach();
    }

    fn command(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        match command {
            Command::Show => self.show_window(window, cx),
            Command::ToggleTop => {
                let pinned = !self.pinned;
                if let Err(error) = desktop::set_top(window, pinned) {
                    self.report(Tone::Error, format!("置顶失败（{error}）"));
                } else {
                    self.pinned = pinned;
                    self.notice = None;
                }
                self.desktop.set_pinned(self.pinned);
                cx.notify();
            }
            Command::Settings => self.open_preferences(window, cx),
            Command::RetryHotkey => self.register_shortcut(cx),
            Command::ReloadSettings => self.reload_settings(window, cx),
            #[cfg(target_os = "linux")]
            Command::PortalStatus {
                generation,
                status,
                active,
            } => {
                self.desktop.portal_status(generation, status, active);
                self.update_capabilities(cx);
                cx.notify();
            }
            #[cfg(target_os = "linux")]
            Command::PortalShow(generation) => {
                if self.desktop.portal_activated(generation) {
                    self.command(Command::Show, window, cx);
                }
            }
            Command::Quit => cx.quit(),
        }
    }

    fn hide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hidden = true;
        self.timings.show_requested = None;
        self.cancel_countdown();
        self.suggestion = None;
        desktop::hide(window, self.desktop.has_restore_shortcut());
        cx.notify();
    }

    fn copy_result(&mut self, cx: &mut Context<Self>) {
        self.cancel_countdown();
        if self.workflow.can_copy() {
            cx.write_to_clipboard(ClipboardItem::new_string(self.workflow.result().into()));
            self.suggestion = None;
            self.report(Tone::Info, "已复制译文");
        }
        self.clipboard_version = self.desktop.clipboard_version();
        cx.notify();
    }

    fn report(&mut self, tone: Tone, text: impl Into<String>) {
        self.tone = tone;
        self.notice = Some(text.into());
    }

    fn configure_diagnostics(&mut self, event: Event) {
        let Some(store) = &self.store else { return };
        let result = if self.settings.general.diagnostics {
            diagnostics::write(store.directory(), event)
        } else {
            diagnostics::clear(store.directory())
        };
        if let Err(error) = result {
            self.config_notice = Some(format!("无法更新诊断日志（{error}）"));
        }
    }

    fn log(&mut self, event: Event) {
        if self.settings.general.diagnostics {
            self.configure_diagnostics(event);
        }
    }

    fn read_clipboard(&mut self, cx: &mut Context<Self>) {
        self.clipboard_version = self.desktop.clipboard_version();
        let source = self.source.read(cx).value();
        let output = self.workflow.result();
        self.suggestion = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .filter(|text| {
                !text.trim().is_empty()
                    && text.as_str() != source.as_ref()
                    && text.as_str() != output
            });
        cx.notify();
    }

    fn poll_clipboard(&mut self, cx: &mut Context<Self>) {
        let current = self.desktop.clipboard_version();
        if current.is_none() && !self.desktop.capabilities().clipboard {
            self.clipboard_task.take();
            self.update_capabilities(cx);
            cx.notify();
        }
        if current.is_some() && self.clipboard_version != current {
            self.read_clipboard(cx);
        }
    }

    fn watch_clipboard(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.clipboard_task = Some(cx.spawn_in(window, async move |entity, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(600))
                    .await;
                let result = cx.update(|window, cx| {
                    entity.update(cx, |this, cx| {
                        if window.is_window_active() && !this.hidden {
                            this.poll_clipboard(cx);
                        }
                    })
                });
                if !matches!(result, Ok(Ok(()))) {
                    break;
                }
            }
        }));
    }

    fn accept_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = self.suggestion.take() {
            self.source.update(cx, |input, cx| {
                input.set_value(text, window, cx);
                input.focus(window, cx);
            });
            // set_value does not emit InputEvent::Change.
            self.input_changed(window, cx);
        }
    }
}
