use std::time::Duration;

use gpui::{
    AppContext, ClipboardItem, Context, Entity, MouseButton, Render, Task, Window,
    WindowBackgroundAppearance, div, prelude::*, px,
};
use gpui_component::{
    ActiveTheme, Disableable, Sizable,
    button::{Button, ButtonVariants},
    input::{Textarea, TextareaState},
};

use crate::{
    CopyResult, HideWindow, KEY_CONTEXT, MakeSample,
    desktop::{self, Command, Desktop},
};

const SAMPLE: &str = "这是一段只读样稿，可以选择其中的文字。\n\nSelect and copy just this line.";

pub(crate) struct Probe {
    source: Entity<TextareaState>,
    output: Entity<TextareaState>,
    desktop: Desktop,
    pinned: bool,
    blur: bool,
    clipboard_task: Option<Task<()>>,
    clipboard_version: Option<u64>,
    suggestion: Option<String>,
    notice: Option<String>,
}

impl Probe {
    pub(crate) fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        smoke_test: bool,
        desktop_test: bool,
    ) -> Self {
        let source = cx.new(|cx| TextareaState::new(window, cx).placeholder("输入或粘贴多行原文…"));
        let output = cx.new(|cx| TextareaState::new(window, cx).default_value(SAMPLE));
        let (sender, receiver) = async_channel::unbounded();
        let desktop = Desktop::new(window, sender, smoke_test && !desktop_test);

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
            if window.is_window_active() && this.clipboard_task.is_some() {
                this.poll_clipboard(cx);
            }
        })
        .detach();

        source.update(cx, |input, cx| input.focus(window, cx));
        if smoke_test {
            Self::run_smoke_test(window, cx, desktop_test);
        }

        Self {
            source,
            output,
            desktop,
            pinned: false,
            blur: false,
            clipboard_task: None,
            clipboard_version: None,
            suggestion: None,
            notice: None,
        }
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
                    this.make_sample(window, cx);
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

    fn command(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        match command {
            Command::Show => {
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
        self.suggestion = None;
        desktop::hide(window, self.desktop.has_restore_shortcut());
        cx.notify();
    }

    fn make_sample(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = self.source.read(cx).value();
        let value = if value.trim().is_empty() {
            SAMPLE.into()
        } else {
            value
        };
        self.output
            .update(cx, |output, cx| output.set_value(value, window, cx));
        self.notice = Some("已更新本地样稿".into());
        cx.notify();
    }

    fn copy_result(&mut self, cx: &mut Context<Self>) {
        let value = self.output.read(cx).value();
        if !value.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(value.to_string()));
            self.clipboard_version = desktop::clipboard_version();
            self.suggestion = None;
            self.notice = Some("已复制样稿".into());
            cx.notify();
        }
    }

    fn read_clipboard(&mut self, cx: &mut Context<Self>) {
        self.clipboard_version = desktop::clipboard_version();
        let source = self.source.read(cx).value();
        let output = self.output.read(cx).value();
        self.suggestion = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .filter(|text| {
                !text.trim().is_empty()
                    && text.as_str() != source.as_ref()
                    && text.as_str() != output.as_ref()
            });
        cx.notify();
    }

    fn poll_clipboard(&mut self, cx: &mut Context<Self>) {
        let current = desktop::clipboard_version();
        if current.is_some() && self.clipboard_version != current {
            self.read_clipboard(cx);
        }
    }

    fn toggle_clipboard_watch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.clipboard_task.take().is_some() {
            self.suggestion = None;
        } else {
            self.read_clipboard(cx);
            self.clipboard_task = Some(cx.spawn_in(window, async move |entity, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(600))
                        .await;
                    let result = cx.update(|window, cx| {
                        entity.update(cx, |this, cx| {
                            if window.is_window_active() {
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
        cx.notify();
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

    fn toggle_blur(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.blur = !self.blur;
        let appearance = if self.blur {
            WindowBackgroundAppearance::Blurred
        } else {
            WindowBackgroundAppearance::Opaque
        };
        window.set_background_appearance(appearance);
        cx.notify();
    }
}

impl Render for Probe {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let foreground = theme.foreground;
        let muted = theme.muted_foreground;
        let border = theme.border;
        let background = if self.blur {
            theme.background.opacity(0.88)
        } else {
            theme.background
        };
        let panel = theme.background.opacity(0.92);
        let editor_height = (window.viewport_size().height - px(165.)).max(px(190.));

        div()
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(|this, _: &HideWindow, window, cx| this.hide(window, cx)))
            .on_action(cx.listener(|this, _: &MakeSample, window, cx| this.make_sample(window, cx)))
            .on_action(cx.listener(|this, _: &CopyResult, _, cx| this.copy_result(cx)))
            .size_full()
            .flex()
            .flex_col()
            .bg(background)
            .text_color(foreground)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .h(px(48.))
                    .px_3()
                    .border_b_1()
                    .border_color(border)
                    .child(
                        Button::new("hide")
                            .label("×")
                            .tooltip("隐藏主窗口")
                            .small()
                            .on_click(cx.listener(|this, _, window, cx| this.hide(window, cx))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .flex()
                            .items_center()
                            .on_mouse_down(MouseButton::Left, |_, window, _| {
                                desktop::start_drag(window)
                            })
                            .child("AI 翻译器"),
                    )
                    .child(
                        Button::new("pin")
                            .label(if self.pinned { "已置顶" } else { "置顶" })
                            .small()
                            .disabled(!desktop::supports_top(window))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.command(Command::ToggleTop, window, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap_3()
                    .px_4()
                    .pt_3()
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(div().text_sm().child("原文"))
                            .child(
                                Textarea::new(&self.source)
                                    .h(editor_height)
                                    .tab_index(0)
                                    .aria_label("原文"),
                            )
                            .when_some(self.suggestion.as_ref(), |this, text| {
                                let preview: String = text
                                    .split_whitespace()
                                    .collect::<Vec<_>>()
                                    .join(" ")
                                    .chars()
                                    .take(65)
                                    .collect();
                                this.child(
                                    div()
                                        .absolute()
                                        .left_2()
                                        .right_2()
                                        .bottom_3()
                                        .p_1()
                                        .bg(panel)
                                        .rounded_md()
                                        .border_1()
                                        .border_color(border)
                                        .child(
                                            Button::new("accept-clipboard")
                                                .label(format!("取用剪贴板 · {preview}"))
                                                .small()
                                                .on_click(cx.listener(|this, _, window, cx| {
                                                    this.accept_clipboard(window, cx)
                                                })),
                                        ),
                                )
                            }),
                    )
                    .child(div().w(px(1.)).bg(border))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(div().text_sm().child("只读样稿"))
                            .child(
                                Textarea::new(&self.output)
                                    .h(editor_height)
                                    .tab_index(0)
                                    .readonly(true)
                                    .aria_label("只读样稿"),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .pt_2()
                    .child(
                        Button::new("sample")
                            .primary()
                            .label("生成样稿")
                            .small()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.make_sample(window, cx)),
                            ),
                    )
                    .child(
                        Button::new("clipboard")
                            .label("读取剪贴板")
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| this.read_clipboard(cx))),
                    )
                    .child(
                        Button::new("watch")
                            .label(if self.clipboard_task.is_some() {
                                "停止监听"
                            } else {
                                "监听剪贴板"
                            })
                            .small()
                            .disabled(desktop::clipboard_version().is_none())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_clipboard_watch(window, cx)
                            })),
                    )
                    .child(
                        Button::new("hotkey")
                            .label(if self.desktop.hotkey_enabled() {
                                "呼出键设为无"
                            } else {
                                "启用呼出键"
                            })
                            .small()
                            .disabled(!self.desktop.can_register())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.desktop.set_hotkey(!this.desktop.hotkey_enabled());
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("material")
                            .label(if self.blur {
                                "改用实色"
                            } else {
                                "试用模糊背景"
                            })
                            .small()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.toggle_blur(window, cx)),
                            ),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("copy")
                            .label("复制")
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| this.copy_result(cx))),
                    )
                    .child(Button::new("quit").label("退出").small().on_click(
                        cx.listener(|this, _, window, cx| this.command(Command::Quit, window, cx)),
                    )),
            )
            .child(
                div()
                    .px_4()
                    .py_2()
                    .flex()
                    .gap_3()
                    .items_center()
                    .text_xs()
                    .text_color(muted)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(self.desktop.status()),
                    )
                    .when_some(self.notice.clone(), |this, notice| {
                        this.child(div().child(notice))
                    }),
            )
    }
}
