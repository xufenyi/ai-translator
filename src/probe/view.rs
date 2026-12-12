use std::time::Instant;

use gpui::{
    Anchor, Context, MouseButton, PathBuilder, Render, Window, canvas, div, point, prelude::*, px,
};
use gpui_component::{
    ActiveTheme, Disableable, Sizable,
    button::{Button, ButtonVariants},
    input::Textarea,
    menu::{DropdownMenu, PopupMenuItem},
    spinner::Spinner,
};

use crate::{
    CopyResult, HideWindow, KEY_CONTEXT, OpenSettings, StopTranslation, Translate, desktop,
};

use super::{MenuKind, Probe, Tone};

struct Choice {
    label: String,
    value: String,
    provider: Option<String>,
    selected: bool,
}

impl Probe {
    fn choices(&self, kind: MenuKind) -> Vec<Choice> {
        let selection = &self.settings.selection;
        if kind == MenuKind::Model {
            return self
                .settings
                .providers
                .iter()
                .flat_map(|provider| {
                    provider.models.iter().map(|model| {
                        let display = model.display_name();
                        let repeated_label = provider.models.iter().any(|other| {
                            other.name != model.name
                                && other.display_name().to_lowercase() == display.to_lowercase()
                        });
                        Choice {
                            label: if repeated_label {
                                format!("{} · {} ({})", provider.name, display, model.name)
                            } else {
                                format!("{} · {}", provider.name, display)
                            },
                            value: model.name.clone(),
                            provider: Some(provider.id.clone()),
                            selected: selection.provider.as_ref() == Some(&provider.id)
                                && selection.model.as_ref() == Some(&model.name),
                        }
                    })
                })
                .collect();
        }
        let (items, active) = if kind == MenuKind::Target {
            (&self.settings.target_languages, &selection.target_language)
        } else {
            (&self.settings.additions, &selection.addition)
        };
        items
            .iter()
            .map(|item| Choice {
                label: item.name.clone(),
                value: item.id.clone(),
                provider: None,
                selected: item.id == *active,
            })
            .collect()
    }

    fn dropdown(&self, kind: MenuKind, cx: &Context<Self>) -> impl IntoElement {
        let items = self.choices(kind);
        let (id, label, anchor) = match kind {
            MenuKind::Target => ("target", "目标语言", Anchor::TopLeft),
            MenuKind::Addition => ("addition", "附加要求", Anchor::BottomLeft),
            MenuKind::Model => ("model", "模型", Anchor::BottomLeft),
        };
        let title = items
            .iter()
            .find(|item| item.selected)
            .map(|item| item.label.as_str())
            .unwrap_or("未配置");
        let short_title: String = title.chars().take(24).collect();
        let trigger = format!(
            "{label}  {short_title}{}  ▾",
            if title.chars().count() > 24 {
                "…"
            } else {
                ""
            }
        );
        let entity = cx.weak_entity();
        let menu = Button::new(id)
            .small()
            .label(trigger)
            .tooltip(title.to_owned())
            .disabled(items.is_empty())
            .dropdown_menu_with_anchor(anchor, move |menu, _, _| {
                items.iter().fold(menu, |menu, item| {
                    let entity = entity.clone();
                    let provider = item.provider.clone();
                    let value = item.value.clone();
                    menu.item(
                        PopupMenuItem::new(item.label.clone())
                            .checked(item.selected)
                            .on_click(move |_, window, cx| {
                                let _ = entity.update(cx, |this, cx| {
                                    this.select(kind, provider.clone(), value.clone(), window, cx);
                                });
                            }),
                    )
                })
            });
        menu.on_open_change(cx.listener(move |this, open, _, cx| this.menu_opened(kind, *open, cx)))
    }

    fn translate_button(&self, cx: &Context<Self>) -> impl IntoElement {
        let active = self.workflow.active_id();
        let enabled = active.is_some()
            || (self.workflow.can_start() && self.unavailable.is_none() && !self.composing);
        let remaining = self
            .workflow
            .countdown
            .and_then(|timer| timer.remaining_fraction(Instant::now()));
        let theme = cx.theme();
        let ring = theme.primary;
        let track = theme.border;
        let tooltip = if active.is_some() {
            "停止翻译"
        } else {
            "翻译"
        };
        div()
            .id("translate-control")
            .relative()
            .size(px(52.))
            .flex()
            .items_center()
            .justify_center()
            .on_hover(cx.listener(|this, hovered, _, cx| {
                this.hovering_translate = *hovered;
                cx.notify();
            }))
            .when_some(remaining, |view, progress| {
                view.child(
                    canvas(
                        |_, _, _| (),
                        move |bounds, (), window, _| {
                            for (fraction, color) in [(1.0, track), (progress, ring)] {
                                let mut path = PathBuilder::stroke(px(2.));
                                let center = bounds.center();
                                let steps = 64;
                                for index in 0..=steps {
                                    let angle = std::f32::consts::TAU * fraction * index as f32
                                        / steps as f32
                                        - std::f32::consts::FRAC_PI_2;
                                    let vertex = center
                                        + point(px(24. * angle.cos()), px(24. * angle.sin()));
                                    if index == 0 {
                                        path.move_to(vertex);
                                    } else {
                                        path.line_to(vertex);
                                    }
                                }
                                if let Ok(path) = path.build() {
                                    window.paint_path(path, color);
                                }
                            }
                        },
                    )
                    .absolute()
                    .size_full(),
                )
            })
            .child(
                Button::new("translate")
                    .primary()
                    .size(px(40.))
                    .rounded_full()
                    .disabled(!enabled)
                    .accessibility_label(tooltip)
                    .tooltip(tooltip)
                    .when(active.is_some() && !self.hovering_translate, |button| {
                        button.child(Spinner::new().small().color(theme.primary_foreground))
                    })
                    .when(active.is_some() && self.hovering_translate, |button| {
                        button.label("■")
                    })
                    .when(active.is_none(), |button| button.label("▶"))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(id) = active {
                            if this.workflow.active_id() == Some(id) {
                                this.stop(window, cx);
                            }
                        } else {
                            this.submit(None, window, cx);
                        }
                    })),
            )
    }
}

impl Render for Probe {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (background, foreground, border) = (theme.background, theme.foreground, theme.border);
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
        let editor_height = (window.viewport_size().height - px(103.)).max(px(190.));
        let source_empty = self.source.read(cx).value().trim().is_empty();
        let controls = self.translate_button(cx);
        div()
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
                            .child("源语言自动检测"),
                    )
                    .child(self.dropdown(MenuKind::Target, cx))
                    .when(
                        !self.capabilities.read(cx).clipboard
                            || !self.settings.general.watch_clipboard,
                        |view| {
                            view.child(
                                Button::new("clipboard")
                                    .label("剪贴板")
                                    .small()
                                    .tooltip("读取剪贴板并预览")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.cancel_countdown();
                                        this.read_clipboard(cx);
                                    })),
                            )
                        },
                    )
                    .child(Button::new("settings").label("设置").small().on_click(
                        cx.listener(|this, _, window, cx| this.open_preferences(window, cx)),
                    ))
                    .child(
                        Button::new("pin")
                            .label(if self.pinned { "已置顶" } else { "置顶" })
                            .small()
                            .disabled(!desktop::supports_top(window))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.command(desktop::Command::ToggleTop, window, cx)
                            })),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap_2()
                    .px_4()
                    .pt_3()
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .child(
                                Textarea::new(&self.source)
                                    .h(editor_height)
                                    .aria_label("原文"),
                            )
                            .when_some(self.suggestion.as_ref(), |this, text| {
                                let preview: String = text
                                    .split_whitespace()
                                    .collect::<Vec<_>>()
                                    .join(" ")
                                    .chars()
                                    .take(45)
                                    .collect();
                                this.child(
                                    div()
                                        .absolute()
                                        .left_2()
                                        .right_5()
                                        .bottom_2()
                                        .bg(background)
                                        .border_1()
                                        .border_color(border)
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
                                                        .tooltip("将剪贴板内容填入原文")
                                                        .on_click(cx.listener(
                                                            |this, _, window, cx| {
                                                                this.accept_clipboard(window, cx)
                                                            },
                                                        )),
                                                )
                                                .child(
                                                    Button::new("discard-clipboard")
                                                        .label("×")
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
                    .child(div().w(px(1.)).bg(border))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .when_else(
                                self.workflow.streaming(),
                                |view| {
                                    view.child(
                                        div()
                                            .id("streaming-translation")
                                            .h(editor_height)
                                            .overflow_y_scroll()
                                            .px_3()
                                            .py_2()
                                            .child(self.workflow.result().to_owned()),
                                    )
                                },
                                |view| {
                                    view.child(
                                        Textarea::new(&self.output)
                                            .h(editor_height)
                                            .readonly(true)
                                            .aria_label("译文"),
                                    )
                                },
                            )
                            .when_some(notice, |view, (tone, message)| {
                                let tint = match tone {
                                    Tone::Info => theme.primary,
                                    Tone::Warning => theme.warning,
                                    Tone::Error => theme.danger,
                                };
                                view.child(
                                    div()
                                        .absolute()
                                        .bottom_2()
                                        .left_4()
                                        .right_4()
                                        .bg(background)
                                        .border_1()
                                        .border_color(tint.opacity(0.5))
                                        .rounded_md()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .px_3()
                                                .py_2()
                                                .text_sm()
                                                .text_color(foreground)
                                                .bg(tint.opacity(0.08))
                                                .child(
                                                    div().flex_1().min_w_0().child(message.clone()),
                                                )
                                                .when(self.notice.is_some(), |view| {
                                                    view.child(
                                                        Button::new("dismiss-result-notice")
                                                            .label("×")
                                                            .small()
                                                            .accessibility_label("关闭译文提示")
                                                            .on_click(cx.listener(
                                                                |this, _, _, cx| {
                                                                    this.notice = None;
                                                                    cx.notify();
                                                                },
                                                            )),
                                                    )
                                                }),
                                        ),
                                )
                            }),
                    )
                    .child(
                        div()
                            .absolute()
                            .left_1_2()
                            .top_1_2()
                            .ml(px(-26.))
                            .mt(px(-26.))
                            .child(controls),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_4()
                    .py_2()
                    .child(
                        Button::new("clear")
                            .label("清空")
                            .small()
                            .disabled(source_empty)
                            .on_click(cx.listener(|this, _, window, cx| this.clear(window, cx))),
                    )
                    .child(
                        Button::new("auto")
                            .label(if self.settings.general.auto_submit {
                                "☑ 自动提交"
                            } else {
                                "☐ 自动提交"
                            })
                            .small()
                            .on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.toggle_automatic(window, cx)
                                }),
                            ),
                    )
                    .child(self.dropdown(MenuKind::Addition, cx))
                    .child(self.dropdown(MenuKind::Model, cx))
                    .child(div().flex_1())
                    .child(
                        Button::new("copy")
                            .label("复制")
                            .small()
                            .disabled(!self.workflow.can_copy())
                            .on_click(cx.listener(|this, _, _, cx| this.copy_result(cx))),
                    ),
            )
    }
}
