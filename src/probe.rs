mod flow;
mod view;

use std::time::Duration;

use ai_translator::{
    secrets::SecretStore,
    settings::{Settings, SettingsStore},
    translation::{Timeouts, TranslationClient},
};
use gpui::{
    AppContext, ClipboardItem, Context, Entity, EntityInputHandler, Keystroke, Task, Window,
};
use gpui_component::input::{InputEvent, TextareaState};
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
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum MenuKind {
    Target,
    Addition,
    Model,
}

pub(crate) struct Probe {
    source: Entity<TextareaState>,
    output: Entity<TextareaState>,
    desktop: Desktop,
    pinned: bool,
    clipboard_task: Option<Task<()>>,
    clipboard_version: Option<u64>,
    suggestion: Option<String>,
    notice: Option<String>,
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
}

impl Probe {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>, startup: Startup) -> Self {
        let Startup {
            store,
            settings,
            notice,
            smoke_test,
            desktop_test,
            flow_test,
        } = startup;
        let source = cx.new(|cx| TextareaState::new(window, cx).placeholder("输入或粘贴多行原文…"));
        let output = cx.new(|cx| TextareaState::new(window, cx).placeholder("译文将在此显示"));
        let (sender, receiver) = async_channel::unbounded();
        let desktop = Desktop::new(
            window,
            sender,
            flow_test || (smoke_test && !desktop_test),
            settings.general.shortcuts.show_window.as_deref(),
        );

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
        let mut view = Self {
            source,
            output,
            desktop,
            pinned: false,
            clipboard_task: None,
            clipboard_version: None,
            suggestion: None,
            notice: None,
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
        };
        view.check_availability();
        if view.settings.general.watch_clipboard
            && desktop::SUPPORTS_CLIPBOARD_VERSION
            && !smoke_test
            && !flow_test
        {
            view.watch_clipboard(window, cx);
        }
        if view.settings.general.pin_at_startup && desktop::supports_top(window) {
            view.command(Command::ToggleTop, window, cx);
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
                let result = entity.update(cx, |this, cx| {
                    this.command(Command::Show, window, cx);
                    assert_eq!(this.source.read(cx).value().as_ref(), "中文\n第二行 😀");
                    assert_eq!(this.output.read(cx).value().as_ref(), "中文\n第二行 😀");
                    if desktop_test {
                        assert!(this.desktop.has_tray(), "{}", this.desktop.status());
                        if this.desktop.can_register() {
                            assert!(this.desktop.hotkey_enabled(), "{}", this.desktop.status());
                            this.desktop.set_hotkey(false);
                            assert!(!this.desktop.hotkey_enabled(), "{}", this.desktop.status());
                            this.desktop.set_hotkey(true);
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
                });
                if result.is_ok() {
                    println!("GPUI smoke test passed: window, multiline text, hide and restore");
                    cx.quit();
                }
                result
            });
            assert!(matches!(finished, Ok(Ok(()))), "GPUI window was not reused");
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
                                this.source.update(cx, |source, cx| {
                                    source.set_value("Automatic, mock!", window, cx)
                                });
                                this.input_changed(window, cx);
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
            Command::Show => {
                self.hidden = false;
                cx.activate(true);
                desktop::show(window);
                self.source.update(cx, |input, cx| input.focus(window, cx));
            }
            Command::ToggleTop => {
                let pinned = !self.pinned;
                if let Err(error) = desktop::set_top(window, pinned) {
                    self.notice = Some(format!("置顶失败：{error}"));
                } else {
                    self.pinned = pinned;
                    self.notice = None;
                }
                self.desktop.set_pinned(self.pinned);
                cx.notify();
            }
            Command::Quit => cx.quit(),
        }
    }

    fn hide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.hidden = true;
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
            self.notice = Some("已复制译文".into());
        }
        self.clipboard_version = desktop::clipboard_version();
        cx.notify();
    }

    fn read_clipboard(&mut self, cx: &mut Context<Self>) {
        self.clipboard_version = desktop::clipboard_version();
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
        let current = desktop::clipboard_version();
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
            cx.notify();
        }
    }
}
