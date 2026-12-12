mod layout;

use std::time::Instant;

use gpui::{Anchor, Context, Keystroke, PathBuilder, canvas, div, point, prelude::*, px};
use gpui_component::{
    ActiveTheme, Disableable, Sizable,
    button::{Button, ButtonVariants},
    menu::{DropdownMenu, PopupMenuItem},
    spinner::Spinner,
};

use super::{MenuKind, Probe};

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
        let limit = if kind == MenuKind::Model { 17 } else { 14 };
        let short_title: String = title.chars().take(limit).collect();
        let trigger = format!(
            "{label}  {short_title}{}  ▾",
            if title.chars().count() > limit {
                "…"
            } else {
                ""
            }
        );
        let entity = cx.weak_entity();
        let menu = Button::new(id)
            .small()
            .label(trigger)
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
        let ring = theme.primary;
        let track = theme.border;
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
                    .tooltip(description)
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
