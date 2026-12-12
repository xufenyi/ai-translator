mod layout;

use std::time::{Duration, Instant};

use gpui::{
    Anchor, Animation, AnimationExt, BoxShadow, Context, Keystroke, PathBuilder, canvas, div,
    ease_out_quint, point, prelude::*, px,
};
use gpui_component::{
    ActiveTheme, Disableable, Sizable,
    button::{Button, ButtonCustomVariant, ButtonVariants},
    menu::{DropdownMenu, PopupMenuItem},
    spinner::Spinner,
};
use gpui_kit_assets::IconName;

use super::{MenuKind, TranslatorWindow};

struct Choice {
    label: String,
    button_label: String,
    value: String,
    provider: Option<String>,
    selected: bool,
}

impl TranslatorWindow {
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
                            button_label: display.to_owned(),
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
                button_label: item.name.clone(),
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
            .map(|item| item.button_label.as_str())
            .unwrap_or("未配置");
        let trigger = if kind == MenuKind::Model {
            title.to_owned()
        } else {
            format!("{label}  {title}")
        };
        let entity = cx.weak_entity();
        let menu = Button::new(id)
            .small()
            .max_w(px(216.))
            .label(trigger)
            .dropdown_caret(true)
            .accessibility_label(format!("{label}，{title}"))
            .tooltip(format!("{label} · {title}"))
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
        let ring = theme.info;
        let track = theme.border;
        let face = if self.presentation.acrylic {
            theme.background.opacity(0.87)
        } else {
            theme.background
        };
        let surface = ButtonCustomVariant::new(cx)
            .color(ring)
            .foreground(theme.foreground)
            .hover_foreground(ring)
            .hover(ring.opacity(0.20))
            .active(ring.opacity(0.28));
        let shadow =
            BoxShadow::new(px(0.), px(3.), gpui::black().opacity(0.21)).blur_radius(px(10.));
        let tooltip = if active.is_some() {
            "停止翻译"
        } else {
            "翻译"
        };
        let keys = if active.is_some() {
            self.settings.general.shortcuts.stop.as_deref()
        } else {
            self.settings.general.shortcuts.translate.as_deref()
        };
        let os = cx.platform_info().os;
        let description = keys
            .and_then(|keys| Keystroke::parse_with_os(keys, os).ok())
            .map_or_else(
                || tooltip.to_owned(),
                |key| format!("{tooltip} · {}", key.display(os)),
            );
        div()
            .id("translate-control")
            .relative()
            .size(px(58.))
            .flex()
            .items_center()
            .justify_center()
            .on_hover(cx.listener(|this, hovered, _, cx| {
                this.hovering_translate = *hovered;
                cx.notify();
            }))
            .when(self.hovering_translate && enabled, |view| {
                view.child(div().absolute().inset_1().rounded_full().with_animation(
                    "translate-emphasis",
                    Animation::new(Duration::from_millis(180)).with_easing(ease_out_quint()),
                    move |halo, progress| halo.bg(ring.opacity(0.16 * progress)),
                ))
            })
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
                                        + point(px(27. * angle.cos()), px(27. * angle.sin()));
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
                div()
                    .size(px(42.))
                    .rounded_full()
                    .bg(face)
                    .border_1()
                    .border_color(track)
                    .shadow(vec![shadow])
                    .child(
                        Button::new("translate")
                            .custom(surface)
                            .size(px(40.))
                            .rounded_full()
                            .disabled(!enabled)
                            .accessibility_label(tooltip)
                            .tooltip(description)
                            .icon(if active.is_some() {
                                IconName::Square
                            } else {
                                IconName::Play
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(id) = active {
                                    if this.workflow.active_id() == Some(id) {
                                        this.stop(window, cx);
                                    }
                                } else {
                                    this.submit(None, window, cx);
                                }
                            })),
                    ),
            )
            .when(active.is_some(), |view| {
                view.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            Spinner::new()
                                .icon(IconName::LoaderCircle)
                                .with_size(px(58.))
                                .color(ring),
                        ),
                )
            })
    }
}
