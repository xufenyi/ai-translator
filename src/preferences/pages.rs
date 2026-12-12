use ai_translator::{
    prompt::{DEFAULT_TEMPLATE, PromptTemplate},
    settings::Shortcuts,
};
use gpui::{Context, Keystroke, div, prelude::*, px};
use gpui_component::{
    ActiveTheme, Disableable, Sizable, StyledExt,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, Textarea},
    menu::{ContextMenuExt, PopupMenuItem},
};

use crate::{
    desktop::Command,
    shortcuts::{self, Kind},
};

use super::{
    Preferences,
    forms::{Delete, MappingKind},
};

impl Preferences {
    pub(super) fn general_page(&self, cx: &Context<Self>) -> impl IntoElement {
        let caps = self.capabilities.read(cx);
        let settings = &self.settings.general;
        let muted = cx.theme().muted_foreground;
        let actual_autostart = self
            .system_autostart
            .as_ref()
            .copied()
            .unwrap_or(settings.launch_at_login);
        let autostart_note = match &self.system_autostart {
            Ok(true) => "当前用户已配置系统登录项".to_owned(),
            Ok(false) => "当前用户未配置系统登录项".to_owned(),
            Err(error) => format!("无法读取系统登录项（{error}）"),
        };
        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(self.appearance_section(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(section("启动与窗口"))
                    .child(
                        Checkbox::new("login")
                            .label("登录后运行")
                            .checked(actual_autostart)
                            .on_click(
                                cx.listener(|this, checked, _, cx| this.autostart(*checked, cx)),
                            ),
                    )
                    .child(div().text_xs().text_color(muted).child(autostart_note))
                    .child(
                        Checkbox::new("show-startup")
                            .label("启动时显示主窗口")
                            .checked(settings.show_at_startup)
                            .on_click(cx.listener(|this, value, _, cx| {
                                let mut settings = this.settings.clone();
                                settings.general.show_at_startup = *value;
                                this.apply(settings, None, cx);
                            })),
                    )
                    .child(
                        Checkbox::new("pin-startup")
                            .label("启动时置顶")
                            .checked(settings.pin_at_startup)
                            .disabled(!caps.pin)
                            .on_click(cx.listener(|this, value, _, cx| {
                                let mut settings = this.settings.clone();
                                settings.general.pin_at_startup = *value;
                                this.apply(settings, None, cx);
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(format!("托盘 · {}", caps.tray)),
                    )
                    .when(!caps.pin, |view| {
                        view.child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child("当前桌面后端未提供通用窗口置顶"),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(section("剪贴板与诊断"))
                    .child(
                        Checkbox::new("watch-clipboard")
                            .label("显示剪贴板建议")
                            .checked(settings.watch_clipboard)
                            .disabled(!caps.clipboard)
                            .on_click(cx.listener(|this, value, _, cx| {
                                let mut settings = this.settings.clone();
                                settings.general.watch_clipboard = *value;
                                this.apply(settings, None, cx);
                            })),
                    )
                    .when(!caps.clipboard, |view| {
                        view.child(
                            div()
                                .text_xs()
                                .text_color(muted)
                                .child("当前桌面可在主窗口主动读取剪贴板"),
                        )
                    })
                    .child(
                        Checkbox::new("diagnostics")
                            .label("保留诊断日志")
                            .checked(settings.diagnostics)
                            .on_click(cx.listener(|this, checked, _, cx| {
                                this.set_diagnostics(*checked, cx)
                            })),
                    )
                    .when(settings.diagnostics, |view| {
                        view.child(
                            div().text_xs().text_color(muted).child(
                                self.store
                                    .directory()
                                    .join(ai_translator::diagnostics::LOG_FILE)
                                    .display()
                                    .to_string(),
                            ),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(section("自动提交"))
                    .child(
                        Checkbox::new("auto-submit")
                            .label("启用自动提交")
                            .checked(settings.auto_submit)
                            .on_click(cx.listener(|this, value, _, cx| {
                                let mut settings = this.settings.clone();
                                settings.general.auto_submit = *value;
                                this.apply(settings, None, cx);
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child("静默等待（秒）")
                                    .child(
                                        Input::new(&self.idle)
                                            .w(px(135.))
                                            .aria_label("静默等待秒数"),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child("环形倒计时（秒）")
                                    .child(
                                        Input::new(&self.countdown)
                                            .w(px(135.))
                                            .aria_label("环形倒计时秒数"),
                                    ),
                            )
                            .child(
                                Button::new("save-timers")
                                    .label("保存计时")
                                    .small()
                                    .on_click(cx.listener(|this, _, _, cx| this.save_timers(cx))),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(section("快捷键"))
                    .children(
                        Kind::ALL
                            .into_iter()
                            .map(|kind| self.shortcut_row(kind, cx)),
                    ),
            )
    }

    pub(super) fn save_timers(&mut self, cx: &mut Context<Self>) {
        let idle = self.idle.read(cx).value().parse::<u32>();
        let countdown = self.countdown.read(cx).value().parse::<u32>();
        match (idle, countdown) {
            (Ok(idle), Ok(countdown)) if idle >= 1 && countdown >= 3 => {
                let mut settings = self.settings.clone();
                settings.general.idle_seconds = idle;
                settings.general.countdown_seconds = countdown;
                self.apply(settings, None, cx);
            }
            _ => self.error("静默等待至少 1 秒，环形倒计时至少 3 秒", cx),
        }
    }

    fn shortcut_row(&self, kind: Kind, cx: &Context<Self>) -> impl IntoElement {
        let shortcut = kind.get(&self.settings.general.shortcuts);
        let os = cx.platform_info().os;
        let display = if self.recording == Some(kind) {
            "请按快捷键 · Esc 取消".into()
        } else if let Some(key) = shortcut {
            Keystroke::parse_with_os(key, os)
                .map_or_else(|_| key.to_owned(), |key| key.display(os).to_string())
        } else {
            "无".into()
        };
        let validation = shortcut.and_then(|shortcut| {
            shortcuts::validate(kind, shortcut, &self.settings.general.shortcuts, os).err()
        });
        let hotkey = (kind == Kind::ShowWindow).then(|| self.capabilities.read(cx).hotkey.clone());
        let theme = cx.theme();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(90.)).child(kind.label()))
                    .child(div().flex_1().child(display))
                    .child(
                        Button::new((kind.label(), 1u32))
                            .label(if self.recording == Some(kind) {
                                "取消录入"
                            } else {
                                "录入"
                            })
                            .small()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.recording = if this.recording == Some(kind) {
                                    None
                                } else {
                                    Some(kind)
                                };
                                this.status = None;
                                this.focus.focus(window, cx);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new((kind.label(), 2u32))
                            .label("设为无")
                            .small()
                            .on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.set_shortcut(kind, None, cx)
                                }),
                            ),
                    )
                    .child(
                        Button::new((kind.label(), 3u32))
                            .label("恢复默认")
                            .small()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_shortcut(
                                    kind,
                                    kind.get(&Shortcuts::default()).map(str::to_owned),
                                    cx,
                                );
                            })),
                    ),
            )
            .when_some(validation, |view, warning| {
                view.child(div().text_xs().text_color(theme.danger).child(warning))
            })
            .when_some(hotkey, |view, status| {
                view.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(status),
                        )
                        .when(shortcut.is_some(), |row| {
                            row.child(
                                Button::new("retry-hotkey")
                                    .label("重试注册")
                                    .small()
                                    .on_click(cx.listener(|this, _, _, _| {
                                        let _ = this.commands.try_send(Command::RetryHotkey);
                                    })),
                            )
                        }),
                )
            })
    }

    pub(super) fn models_page(&self, cx: &Context<Self>) -> impl IntoElement {
        let provider = self.selected_provider();
        let theme = cx.theme();
        let border = theme.border;
        let muted = theme.muted_foreground;
        let selected_provider_id = self.provider.clone();
        let selected_model_name = self.model.clone();
        let delete_model =
            provider
                .zip(self.model.as_ref())
                .map(|(provider, name)| Delete::Model {
                    provider: provider.id.clone(),
                    name: name.clone(),
                });
        div()
            .flex()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .flex_col()
                    .gap_3()
                    .child(section("服务商"))
                    .child(
                        div()
                            .id("providers-list")
                            .h(px(350.))
                            .overflow_y_scroll()
                            .border_1()
                            .border_color(border)
                            .rounded_md()
                            .p_2()
                            .when(self.settings.providers.is_empty(), |list| {
                                list.child(
                                    div().text_sm().text_color(muted).child("尚未添加服务商"),
                                )
                            })
                            .children(self.settings.providers.iter().map(|provider| {
                                let id = provider.id.clone();
                                let menu_id = id.clone();
                                let entity = cx.weak_entity();
                                Button::new(gpui::SharedString::from(format!("provider-{id}")))
                                    .w_full()
                                    .justify_start()
                                    .ghost()
                                    .label(provider.name.clone())
                                    .when(self.provider.as_ref() == Some(&provider.id), |row| {
                                        row.secondary()
                                    })
                                    .on_click(cx.listener(
                                        move |this, event: &gpui::ClickEvent, window, cx| {
                                            if this.provider.as_ref() != Some(&id) {
                                                this.provider = Some(id.clone());
                                                this.model = None;
                                                this.repair_lists();
                                            }
                                            if event.click_count() == 2 {
                                                this.provider_form(Some(id.clone()), window, cx);
                                            }
                                            cx.notify();
                                        },
                                    ))
                                    .context_menu(move |menu, _, _| {
                                        let delete = entity.clone();
                                        let edit = entity.clone();
                                        let delete_id = menu_id.clone();
                                        let edit_id = menu_id.clone();
                                        menu.item(PopupMenuItem::new("编辑").on_click(
                                            move |_, window, cx| {
                                                let _ = edit.update(cx, |view, cx| {
                                                    view.provider_form(
                                                        Some(edit_id.clone()),
                                                        window,
                                                        cx,
                                                    )
                                                });
                                            },
                                        ))
                                        .item(
                                            PopupMenuItem::new("删除").danger().on_click(
                                                move |_, window, cx| {
                                                    let _ = delete.update(cx, |view, cx| {
                                                        view.request_delete(
                                                            Delete::Provider(delete_id.clone()),
                                                            window,
                                                            cx,
                                                        )
                                                    });
                                                },
                                            ),
                                        )
                                    })
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("add-provider")
                                    .label("添加")
                                    .small()
                                    .primary()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.provider_form(None, window, cx)
                                    })),
                            )
                            .child(
                                Button::new("edit-provider")
                                    .label("编辑")
                                    .small()
                                    .disabled(provider.is_none())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.provider_form(selected_provider_id.clone(), window, cx)
                                    })),
                            )
                            .child(
                                Button::new("delete-provider")
                                    .label("删除")
                                    .small()
                                    .disabled(provider.is_none())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        if let Some(id) = this.provider.clone() {
                                            this.request_delete(Delete::Provider(id), window, cx);
                                        }
                                    })),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .flex_col()
                    .gap_3()
                    .child(section("模型"))
                    .child(
                        div()
                            .id("models-list")
                            .h(px(350.))
                            .overflow_y_scroll()
                            .border_1()
                            .border_color(border)
                            .rounded_md()
                            .p_2()
                            .when(provider.is_none(), |list| {
                                list.child(div().text_sm().text_color(muted).child("请选择服务商"))
                            })
                            .when(
                                provider.is_some_and(|item| item.models.is_empty()),
                                |list| {
                                    list.child(
                                        div()
                                            .text_sm()
                                            .text_color(muted)
                                            .child("当前服务商没有模型"),
                                    )
                                },
                            )
                            .children(
                                provider
                                    .into_iter()
                                    .flat_map(|provider| &provider.models)
                                    .map(|model| {
                                        let name = model.name.clone();
                                        Button::new(gpui::SharedString::from(format!(
                                            "model-{name}"
                                        )))
                                        .w_full()
                                        .justify_start()
                                        .ghost()
                                        .label(model.display_name().to_owned())
                                        .tooltip(name.clone())
                                        .accessibility_label(format!(
                                            "{}，{}",
                                            model.display_name(),
                                            name
                                        ))
                                        .when(self.model.as_ref() == Some(&name), |row| {
                                            row.secondary()
                                        })
                                        .on_click(cx.listener(
                                            move |this, event: &gpui::ClickEvent, window, cx| {
                                                this.model = Some(name.clone());
                                                if event.click_count() == 2 {
                                                    this.model_form(Some(name.clone()), window, cx);
                                                }
                                                cx.notify();
                                            },
                                        ))
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("add-model")
                                    .label("添加")
                                    .small()
                                    .primary()
                                    .disabled(provider.is_none())
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.model_form(None, window, cx)
                                    })),
                            )
                            .child(
                                Button::new("edit-model")
                                    .label("编辑")
                                    .small()
                                    .disabled(self.model.is_none())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.model_form(selected_model_name.clone(), window, cx)
                                    })),
                            )
                            .child(
                                Button::new("delete-model")
                                    .label("删除")
                                    .small()
                                    .disabled(delete_model.is_none())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        if let Some(item) = &delete_model {
                                            this.request_delete(item.clone(), window, cx);
                                        }
                                    })),
                            ),
                    ),
            )
    }

    pub(super) fn prompts_page(&self, cx: &Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(section("主提示词"))
                    .child(
                        Textarea::new(&self.prompt)
                            .h(px(235.))
                            .aria_label("主提示词"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("save-template")
                                    .primary()
                                    .small()
                                    .label("保存提示词")
                                    .on_click(cx.listener(|this, _, _, cx| this.save_prompt(cx))),
                            )
                            .child(
                                Button::new("default-template")
                                    .small()
                                    .label("载入默认模板")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.prompt.update(cx, |input, cx| {
                                            input.set_value(DEFAULT_TEMPLATE, window, cx)
                                        });
                                        this.status = None;
                                        cx.notify();
                                    })),
                            ),
                    ),
            )
            .child(self.mapping_panel(MappingKind::Target, cx))
            .child(self.mapping_panel(MappingKind::Addition, cx))
    }

    pub(super) fn save_prompt(&mut self, cx: &mut Context<Self>) {
        let value = self.prompt.read(cx).value();
        if let Err(error) = PromptTemplate::parse(&value) {
            self.error(error.to_string(), cx);
            return;
        }
        let mut settings = self.settings.clone();
        settings.prompt_template = value.to_string();
        self.apply(settings, None, cx);
    }

    fn mapping_panel(&self, kind: MappingKind, cx: &Context<Self>) -> impl IntoElement {
        let items = kind.items(&self.settings);
        let selected = match kind {
            MappingKind::Target => self.target_mapping.as_ref(),
            MappingKind::Addition => self.addition_mapping.as_ref(),
        };
        let current = items.iter().find(|item| Some(&item.id) == selected);
        let editable =
            current.is_some_and(|item| kind != MappingKind::Addition || item.id != "none");
        let removable = current.is_some_and(|item| kind.removable(&item.id, &self.settings));
        let edit_id = selected.cloned();
        let delete_id = selected.cloned();
        let theme = cx.theme();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(section(kind.label()))
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(
                        div()
                            .id((kind.label(), 4u32))
                            .w(px(200.))
                            .h(px(145.))
                            .overflow_y_scroll()
                            .border_1()
                            .border_color(theme.border)
                            .rounded_md()
                            .p_1()
                            .children(items.iter().map(|item| {
                                let id = item.id.clone();
                                Button::new(gpui::SharedString::from(format!(
                                    "{}-{id}",
                                    kind.label()
                                )))
                                .w_full()
                                .justify_start()
                                .ghost()
                                .label(item.name.clone())
                                .when(Some(&id) == selected, |row| row.secondary())
                                .on_click(cx.listener(
                                    move |this, event: &gpui::ClickEvent, window, cx| {
                                        match kind {
                                            MappingKind::Target => {
                                                this.target_mapping = Some(id.clone())
                                            }
                                            MappingKind::Addition => {
                                                this.addition_mapping = Some(id.clone())
                                            }
                                        }
                                        if event.click_count() == 2 {
                                            this.mapping_form(kind, Some(id.clone()), window, cx);
                                        }
                                        cx.notify();
                                    },
                                ))
                            })),
                    )
                    .child(
                        div()
                            .id((kind.label(), 5u32))
                            .flex_1()
                            .min_w_0()
                            .h(px(145.))
                            .overflow_y_scroll()
                            .border_1()
                            .border_color(theme.border)
                            .rounded_md()
                            .p_3()
                            .child(current.map(|item| item.value.clone()).unwrap_or_default()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new((kind.label(), 6u32))
                            .small()
                            .label("添加")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.mapping_form(kind, None, window, cx)
                            })),
                    )
                    .child(
                        Button::new((kind.label(), 7u32))
                            .small()
                            .label("编辑")
                            .disabled(!editable)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.mapping_form(kind, edit_id.clone(), window, cx)
                            })),
                    )
                    .child(
                        Button::new((kind.label(), 8u32))
                            .small()
                            .label("删除")
                            .disabled(!removable)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(id) = &delete_id {
                                    this.request_delete(
                                        Delete::Mapping {
                                            kind,
                                            id: id.clone(),
                                        },
                                        window,
                                        cx,
                                    );
                                }
                            })),
                    ),
            )
    }
}

fn section(title: &'static str) -> impl IntoElement {
    div().text_base().font_semibold().child(title)
}
