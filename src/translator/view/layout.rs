#[cfg(not(target_os = "windows"))]
use gpui::MouseButton;
#[cfg(target_os = "windows")]
use gpui::WindowControlArea;
use gpui::{Context, Focusable, Render, Role, Window, div, prelude::*, px, relative};
use gpui_component::{
    ActiveTheme, Disableable, Sizable, StyledExt,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::Textarea,
};
use gpui_kit_assets::IconName;

use crate::{
    CopyResult, HideWindow, KEY_CONTEXT, OpenSettings, StopTranslation, Translate, desktop,
};

use super::{MenuKind, TranslatorWindow};
use crate::translator::Tone;

impl Render for TranslatorWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.measure_render(window, cx);
        let theme = cx.theme();
        let background = if self.presentation.acrylic {
            theme.background.opacity(0.86)
        } else {
            theme.background
        };
        let panel = if self.presentation.acrylic {
            theme.background.opacity(0.22)
        } else {
            theme.background
        };
        let editing = self.source.focus_handle(cx).is_focused(window)
            || self.output.focus_handle(cx).is_focused(window);
        let content = div();
        #[cfg(target_os = "macos")]
        let content =
            content.on_mouse_move(cx.listener(|this, event: &gpui::MouseMoveEvent, _, _| {
                if event.pressed_button != Some(MouseButton::Left) {
                    this.titlebar_drag = None;
                } else if this
                    .titlebar_drag
                    .as_ref()
                    .is_some_and(|drag| drag.moved(event.position))
                    && let Some(drag) = this.titlebar_drag.take()
                {
                    drag.start();
                }
            }));
        content
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(|this, _: &HideWindow, window, cx| {
                if this.open_menu.is_some() || this.composing || this.source.read(cx).is_composing()
                {
                    cx.propagate();
                } else {
                    this.hide(window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Translate, window, cx| this.submit(None, window, cx)))
            .on_action(cx.listener(|this, _: &StopTranslation, window, cx| this.stop(window, cx)))
            .on_action(cx.listener(|this, _: &CopyResult, _, cx| this.copy_result(cx)))
            .on_action(
                cx.listener(|this, _: &OpenSettings, window, cx| this.open_preferences(window, cx)),
            )
            .size_full()
            .flex()
            .flex_col()
            .rounded_lg()
            .bg(background)
            .text_color(theme.foreground)
            .child(self.title_bar(window, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .px_3()
                    .pt_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .min_h(px(34.))
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_w_0()
                                    .items_center()
                                    .gap_2()
                                    .px_1()
                                    .child(div().text_sm().font_semibold().child("原文"))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.muted_foreground)
                                            .child("自动检测"),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_w_0()
                                    .items_center()
                                    .justify_between()
                                    .gap_1()
                                    .px_1()
                                    .child(div().text_sm().font_semibold().child("译文"))
                                    .child(self.dropdown(MenuKind::Target, cx)),
                            ),
                    )
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_1()
                            .min_h_0()
                            .rounded_md()
                            .border_1()
                            .border_color(if editing { theme.ring } else { theme.border })
                            .bg(panel)
                            .child(self.original_panel(cx))
                            .child(self.translation_panel(cx))
                            .child(
                                div()
                                    .absolute()
                                    .top_0()
                                    .bottom_0()
                                    .left_1_2()
                                    .w(px(1.))
                                    .bg(theme.border),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .left_1_2()
                                    .top_1_2()
                                    .ml(px(-29.))
                                    .mt(px(-29.))
                                    .child(self.translate_button(cx)),
                            ),
                    ),
            )
            .child(self.bottom_bar(cx))
    }
}

impl TranslatorWindow {
    fn title_bar(&self, window: &Window, cx: &Context<Self>) -> impl IntoElement {
        let caption = div()
            .flex_1()
            .min_w_0()
            .self_stretch()
            .flex()
            .items_center()
            .child(
                div()
                    .truncate()
                    .text_sm()
                    .font_semibold()
                    .child("AI 翻译器"),
            );
        #[cfg(target_os = "windows")]
        // Let Windows enter its move loop after GPUI has returned from input dispatch.
        let caption = caption.window_control_area(WindowControlArea::Drag);
        #[cfg(target_os = "macos")]
        let caption = caption
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, window, _| {
                    this.titlebar_drag = desktop::TitlebarDrag::begin(event.position, window);
                }),
            )
            .on_mouse_down_out(cx.listener(|this, _, _, _| this.titlebar_drag = None))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.titlebar_drag = None),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.titlebar_drag = None),
            );
        #[cfg(target_os = "linux")]
        let caption =
            caption.on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move());

        div()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .min_h(px(44.))
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                Button::new("hide")
                    .label("×")
                    .ghost()
                    .small()
                    .accessibility_label("隐藏主窗口")
                    .tooltip("隐藏主窗口")
                    .on_click(cx.listener(|this, _, window, cx| this.hide(window, cx))),
            )
            .child(caption)
            .when(
                !self.capabilities.read(cx).clipboard || !self.settings.general.watch_clipboard,
                |view| {
                    view.child(
                        Button::new("clipboard")
                            .label("剪贴板")
                            .ghost()
                            .small()
                            .tooltip("读取剪贴板并预览")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cancel_countdown();
                                this.read_clipboard(cx);
                            })),
                    )
                },
            )
            .child(
                Button::new("pin")
                    .ghost()
                    .small()
                    .icon(if self.pinned {
                        IconName::PinOff
                    } else {
                        IconName::Pin
                    })
                    .when(self.pinned, |button| button.secondary())
                    .tooltip(if self.pinned {
                        "取消窗口置顶"
                    } else {
                        "窗口置顶"
                    })
                    .accessibility_label(if self.pinned {
                        "取消窗口置顶"
                    } else {
                        "窗口置顶"
                    })
                    .disabled(!desktop::supports_top(window))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.command(desktop::Command::ToggleTop, window, cx)
                    })),
            )
            .child(
                Button::new("settings")
                    .icon(IconName::Settings)
                    .ghost()
                    .small()
                    .accessibility_label("打开设置")
                    .tooltip("打开设置")
                    .on_click(cx.listener(|this, _, window, cx| this.open_preferences(window, cx))),
            )
    }

    fn original_panel(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        div().flex().flex_col().flex_1().min_w_0().min_h_0().child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(
                    self.presentation.original_font.style(
                        Textarea::new(&self.source)
                            .appearance(false)
                            .bordered(false)
                            .h(relative(1.))
                            .aria_label("原文输入"),
                    ),
                )
                .when_some(self.suggestion.as_ref(), |view, text| {
                    let preview: String = text
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .chars()
                        .take(65)
                        .collect();
                    view.child(
                        div()
                            .id("clipboard-suggestion")
                            .absolute()
                            .bottom_2()
                            .left_2()
                            .right_2()
                            .role(Role::Group)
                            .aria_label("剪贴板建议")
                            .bg(theme.background)
                            .border_1()
                            .border_color(theme.border)
                            .rounded_md()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .p_1()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_sm()
                                            .pl_2()
                                            .child(preview),
                                    )
                                    .child(
                                        Button::new("accept-clipboard")
                                            .label("取用")
                                            .small()
                                            .accessibility_label("将剪贴板内容填入原文")
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.accept_clipboard(window, cx)
                                            })),
                                    )
                                    .child(
                                        Button::new("discard-clipboard")
                                            .label("×")
                                            .ghost()
                                            .small()
                                            .accessibility_label("关闭剪贴板建议")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.suggestion = None;
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    )
                }),
        )
    }

    fn translation_panel(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let notice = self
            .notice
            .as_ref()
            .map(|message| (self.tone, message))
            .or_else(|| {
                self.unavailable
                    .as_ref()
                    .map(|message| (Tone::Warning, message))
            })
            .or_else(|| {
                self.config_notice
                    .as_ref()
                    .map(|message| (Tone::Warning, message))
            });
        div().flex().flex_col().flex_1().min_w_0().min_h_0().child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .when_else(
                    self.workflow.streaming(),
                    |view| {
                        view.child(
                            self.presentation.translation_font.style(
                                div()
                                    .id("streaming-translation")
                                    .role(Role::Group)
                                    .aria_label("正在接收译文")
                                    .size_full()
                                    .overflow_y_scroll()
                                    .px_3()
                                    .py_2()
                                    .child(self.workflow.result().to_owned()),
                            ),
                        )
                    },
                    |view| {
                        view.child(
                            self.presentation.translation_font.style(
                                Textarea::new(&self.output)
                                    .appearance(false)
                                    .bordered(false)
                                    .h(relative(1.))
                                    .readonly(true)
                                    .aria_label("只读译文"),
                            ),
                        )
                    },
                )
                .when_some(notice, |view, (tone, message)| {
                    let (tint, role) = match tone {
                        Tone::Info => (theme.info, Role::Status),
                        Tone::Warning => (theme.warning, Role::Alert),
                        Tone::Error => (theme.danger, Role::Alert),
                    };
                    view.child(
                        div()
                            .absolute()
                            .bottom_2()
                            .left_2()
                            .right_2()
                            .bg(theme.background)
                            .border_1()
                            .border_color(tint.opacity(0.55))
                            .rounded_md()
                            .child(
                                div()
                                    .id("result-message")
                                    .role(role)
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .px_3()
                                    .py_2()
                                    .text_sm()
                                    .bg(tint.opacity(0.1))
                                    .child(div().min_w_0().flex_1().child(message.clone()))
                                    .when(self.notice.is_some(), |card| {
                                        card.child(
                                            Button::new("dismiss-result-notice")
                                                .label("×")
                                                .ghost()
                                                .small()
                                                .accessibility_label("关闭译文提示")
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.notice = None;
                                                    cx.notify();
                                                })),
                                        )
                                    }),
                            ),
                    )
                }),
        )
    }

    fn bottom_bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let source_empty = self.source.read(cx).value().trim().is_empty();
        div()
            .flex()
            .items_end()
            .gap_2()
            .px_3()
            .py_2()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(
                        Button::new("clear")
                            .icon(IconName::Eraser)
                            .label("清空")
                            .ghost()
                            .small()
                            .disabled(source_empty)
                            .tooltip("清空原文和译文")
                            .on_click(cx.listener(|this, _, window, cx| this.clear(window, cx))),
                    )
                    .child(
                        Checkbox::new("auto")
                            .label("自动提交")
                            .small()
                            .checked(self.settings.general.auto_submit)
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.toggle_automatic(window, cx)
                                }),
                            ),
                    )
                    .child(self.dropdown(MenuKind::Addition, cx))
                    .child(self.dropdown(MenuKind::Model, cx)),
            )
            .child(
                Button::new("copy")
                    .icon(IconName::Copy)
                    .label("复制")
                    .ghost()
                    .small()
                    .accessibility_label("复制整段译文")
                    .disabled(!self.workflow.can_copy())
                    .on_click(cx.listener(|this, _, _, cx| this.copy_result(cx))),
            )
    }
}
