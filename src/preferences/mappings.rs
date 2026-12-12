use std::time::Duration;

use ai_translator::settings::{EditError, Mapping};
use gpui::{
    AppContext, Context, Div, ElementId, Entity, Pixels, Role, ScrollHandle, Stateful, Task,
    Window, div, prelude::*, px,
};
use gpui_component::{
    ActiveTheme, Disableable, InteractiveElementExt, Sizable, StyledExt,
    button::{Button, ButtonVariants},
    input::{Input, InputEvent, InputState, Textarea, TextareaState},
    scroll::ScrollableElement,
};

use super::{
    Preferences,
    forms::{Delete, MappingKind},
};

const SAVE_DELAY: Duration = Duration::from_millis(350);

pub(super) type MappingKey = (MappingKind, String);

pub(super) struct MappingDraft {
    pub(super) name: Entity<InputState>,
    pub(super) value: Entity<TextareaState>,
    saved: Mapping,
    pending: Option<Task<()>>,
    error: Option<String>,
}

impl MappingDraft {
    fn composing(&self, cx: &gpui::App) -> bool {
        self.name.read(cx).is_composing() || self.value.read(cx).is_composing()
    }
}

impl Preferences {
    fn selected_mapping(&self, kind: MappingKind) -> Option<&str> {
        match kind {
            MappingKind::Target => self.target_mapping.as_deref(),
            MappingKind::Addition => self.addition_mapping.as_deref(),
        }
    }

    pub(super) fn prepare_mapping_editors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for kind in [MappingKind::Target, MappingKind::Addition] {
            let Some(id) = self.selected_mapping(kind).map(str::to_owned) else {
                continue;
            };
            self.prepare_mapping_editor(kind, id, window, cx);
        }
    }

    fn prepare_mapping_editor(
        &mut self,
        kind: MappingKind,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if kind == MappingKind::Addition && id == "none" {
            return;
        }
        let key = (kind, id);
        if self.mapping_drafts.contains_key(&key) {
            return;
        }
        let Some(saved) = kind
            .items(&self.settings)
            .iter()
            .find(|item| item.id == key.1)
            .cloned()
        else {
            return;
        };
        let name = cx.new(|cx| InputState::new(window, cx).default_value(saved.name.clone()));
        let value = cx.new(|cx| TextareaState::new(window, cx).default_value(saved.value.clone()));

        let edited = key.clone();
        cx.subscribe_in(
            &name,
            window,
            move |view, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    view.queue_mapping_edit(edited.clone(), window, cx);
                }
            },
        )
        .detach();
        let edited = key.clone();
        cx.subscribe_in(
            &value,
            window,
            move |view, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    view.queue_mapping_edit(edited.clone(), window, cx);
                }
            },
        )
        .detach();

        self.mapping_drafts.insert(
            key,
            MappingDraft {
                name,
                value,
                saved,
                pending: None,
                error: None,
            },
        );
    }

    pub(super) fn select_mapping(
        &mut self,
        kind: MappingKind,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(previous) = self
            .selected_mapping(kind)
            .filter(|previous| *previous != id)
        {
            let previous = (kind, previous.to_owned());
            if self
                .mapping_drafts
                .get(&previous)
                .is_some_and(|draft| draft.pending.is_some())
            {
                self.save_mapping(&previous, cx);
            }
        }
        match kind {
            MappingKind::Target => self.target_mapping = Some(id.clone()),
            MappingKind::Addition => self.addition_mapping = Some(id.clone()),
        }
        self.prepare_mapping_editor(kind, id, window, cx);
        cx.notify();
    }

    fn queue_mapping_edit(&mut self, key: MappingKey, window: &Window, cx: &mut Context<Self>) {
        let Some(draft) = self.mapping_drafts.get_mut(&key) else {
            return;
        };
        let edited = key.clone();
        draft.error = None;
        draft.pending = Some(cx.spawn_in(window, async move |entity, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            let _ = cx.update(|window, cx| {
                entity.update(cx, |view, cx| {
                    if view
                        .mapping_drafts
                        .get(&edited)
                        .is_some_and(|draft| draft.composing(cx))
                    {
                        view.queue_mapping_edit(edited, window, cx);
                    } else {
                        view.save_mapping(&edited, cx);
                    }
                })
            });
        }));
        cx.notify();
    }

    pub(super) fn flush_mapping_edits(&mut self, cx: &mut Context<Self>) {
        let pending: Vec<_> = self
            .mapping_drafts
            .iter()
            .filter(|(_, draft)| draft.pending.is_some())
            .map(|(key, _)| key.clone())
            .collect();
        for key in pending {
            self.save_mapping(&key, cx);
        }
    }

    fn save_mapping(&mut self, key: &MappingKey, cx: &mut Context<Self>) {
        let Some(draft) = self.mapping_drafts.get_mut(key) else {
            return;
        };
        if draft.composing(cx) {
            return;
        }
        draft.pending.take();
        let name = draft.name.read(cx).value().trim().to_owned();
        let value = draft.value.read(cx).value().trim().to_owned();
        let saved = &draft.saved;
        draft.error = if name.is_empty() || name.chars().any(char::is_control) {
            Some("显示名称需要包含有效文字".into())
        } else if value.is_empty() {
            Some("替换内容不能为空".into())
        } else if name == saved.name && value == saved.value {
            None
        } else {
            let replacement = Mapping {
                id: saved.id.clone(),
                name,
                value,
            };
            match self.store.edit_current(|settings| {
                let items = key.0.items_mut(settings);
                if items.iter().any(|item| {
                    item.id != saved.id
                        && item.name.to_lowercase() == replacement.name.to_lowercase()
                }) {
                    return Err(EditError::DuplicateMappingName);
                }
                let current = items
                    .iter_mut()
                    .find(|item| item.id == saved.id)
                    .filter(|current| *current == saved)
                    .ok_or(EditError::Conflict)?;
                *current = replacement.clone();
                Ok(())
            }) {
                Ok(settings) => {
                    draft.saved = replacement;
                    self.settings = settings;
                    let _ = self
                        .commands
                        .try_send(crate::desktop::Command::ReloadSettings);
                    None
                }
                Err(error) => {
                    if matches!(error, EditError::Conflict)
                        && let Ok(loaded) = self.store.load()
                        && let Some(current) = key
                            .0
                            .items(&loaded.settings)
                            .iter()
                            .find(|item| item.id == key.1)
                    {
                        draft.saved.clone_from(current);
                        self.settings = loaded.settings;
                    }
                    Some(error.to_string())
                }
            }
        };
        cx.notify();
    }

    pub(super) fn mapping_panel(&self, kind: MappingKind, cx: &Context<Self>) -> impl IntoElement {
        let selected = self.selected_mapping(kind);
        let selected_key = selected.map(|id| (kind, id.to_owned()));
        let removable = selected.is_some_and(|id| kind.removable(id, &self.settings));
        let draft = selected_key
            .as_ref()
            .and_then(|key| self.mapping_drafts.get(key));
        let scroll = match kind {
            MappingKind::Target => &self.targets_scroll,
            MappingKind::Addition => &self.additions_scroll,
        };
        let theme = cx.theme();
        let group = ElementId::from(kind.label());
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_base().font_semibold().child(kind.label()))
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(
                        scroll_list(
                            (group.clone(), "mapping-list"),
                            px(180.),
                            scroll,
                            theme.border,
                        )
                        .w(px(200.))
                        .child(div().flex().flex_col().flex_none().children(
                            kind.items(&self.settings).iter().map(|item| {
                                let id = item.id.clone();
                                Button::new(gpui::SharedString::from(format!(
                                    "{}-{id}",
                                    kind.label()
                                )))
                                .w_full()
                                .flex_none()
                                .justify_start()
                                .ghost()
                                .label(item.name.clone())
                                .when(Some(id.as_str()) == selected, |row| row.secondary())
                                .on_click(cx.listener(
                                    move |view, _, window, cx| {
                                        view.select_mapping(kind, id.clone(), window, cx);
                                    },
                                ))
                            }),
                        ))
                        .vertical_scrollbar(scroll),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap_2()
                            .when_some(draft, |view, draft| {
                                view.child(Input::new(&draft.name).small().aria_label("显示名称"))
                                    .child(
                                        Textarea::new(&draft.value)
                                            .h(px(118.))
                                            .aria_label("替换内容"),
                                    )
                                    .child(
                                        div()
                                            .id((group.clone(), "autosave-status"))
                                            .text_xs()
                                            .role(if draft.error.is_some() {
                                                Role::Alert
                                            } else {
                                                Role::Status
                                            })
                                            .text_color(if draft.error.is_some() {
                                                theme.danger
                                            } else {
                                                theme.muted_foreground
                                            })
                                            .child(draft.error.clone().unwrap_or_else(|| {
                                                if draft.pending.is_some() {
                                                    "正在保存…"
                                                } else {
                                                    "自动保存"
                                                }
                                                .into()
                                            })),
                                    )
                            })
                            .when(draft.is_none(), |view| {
                                view.child(
                                    div()
                                        .h(px(118.))
                                        .border_1()
                                        .border_color(theme.border)
                                        .rounded_md()
                                        .p_3()
                                        .text_sm()
                                        .text_color(theme.muted_foreground)
                                        .child(if selected.is_some() {
                                            "无附加要求"
                                        } else {
                                            "请选择映射"
                                        }),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new((group.clone(), "add"))
                            .small()
                            .label("添加")
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.mapping_form(kind, window, cx)
                            })),
                    )
                    .child(
                        Button::new((group, "delete"))
                            .small()
                            .label("删除")
                            .disabled(!removable)
                            .on_click(cx.listener(move |view, _, window, cx| {
                                if let Some((kind, id)) = &selected_key {
                                    view.request_delete(
                                        Delete::Mapping {
                                            kind: *kind,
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

pub(super) fn scroll_list(
    id: impl Into<ElementId>,
    height: Pixels,
    scroll: &ScrollHandle,
    border: gpui::Hsla,
) -> Stateful<Div> {
    // An independent hitbox keeps the settings page from receiving the wheel
    // event behind this list, including when the list reaches either end.
    div()
        .id(id)
        .relative()
        .occlude()
        .h(height)
        .overflow_y_scroll()
        .lock_scroll_axis()
        .track_scroll(scroll)
        .border_1()
        .border_color(border)
        .rounded_md()
        .pl_1()
        .pr_3()
        .py_1()
}
