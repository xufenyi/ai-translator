use ai_translator::{
    secrets::{ApiKey, SecretStore},
    settings::{KeyEdit, Mapping, Model, Optimization, Protocol, Provider, Settings},
    translation::endpoint::resolve,
};
use gpui::{AppContext, Context, Entity, Role, Window, div, prelude::*, px};
use gpui_component::{
    ActiveTheme, Disableable, FocusTrapElement, Sizable, StyledExt,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, InputState, Textarea, TextareaState},
    menu::{DropdownMenu, PopupMenuItem},
};

use super::Preferences;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum MappingKind {
    Target,
    Addition,
}

impl MappingKind {
    pub(super) fn items(self, settings: &Settings) -> &[Mapping] {
        match self {
            Self::Target => &settings.target_languages,
            Self::Addition => &settings.additions,
        }
    }

    fn items_mut(self, settings: &mut Settings) -> &mut Vec<Mapping> {
        match self {
            Self::Target => &mut settings.target_languages,
            Self::Addition => &mut settings.additions,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Target => "目标语言",
            Self::Addition => "附加要求",
        }
    }

    pub(super) fn removable(self, id: &str, settings: &Settings) -> bool {
        match self {
            Self::Target => self.items(settings).len() > 1,
            Self::Addition => id != "none",
        }
    }
}

#[derive(Clone)]
pub(super) enum Delete {
    Provider(String),
    Model { provider: String, name: String },
    Mapping { kind: MappingKind, id: String },
}

pub(super) enum Editor {
    Provider {
        id: Option<String>,
        name: Entity<InputState>,
        url: Entity<InputState>,
        key: Entity<InputState>,
        key_status: String,
        remove_key: bool,
        protocol: Protocol,
        strategy: Optimization,
        optimize: bool,
    },
    Model {
        provider: String,
        original: Option<String>,
        name: Entity<InputState>,
        alias: Entity<InputState>,
    },
    Mapping {
        kind: MappingKind,
        id: Option<String>,
        name: Entity<InputState>,
        value: Entity<TextareaState>,
    },
    Delete {
        item: Delete,
        label: String,
    },
}

impl Preferences {
    pub(super) fn repair_lists(&mut self) {
        if !self
            .settings
            .providers
            .iter()
            .any(|item| Some(&item.id) == self.provider.as_ref())
        {
            self.provider = self.settings.providers.first().map(|item| item.id.clone());
            self.model = None;
        }
        let model = self.selected_provider().and_then(|provider| {
            provider
                .models
                .iter()
                .find(|item| Some(&item.name) == self.model.as_ref())
                .or_else(|| provider.models.first())
                .map(|item| item.name.clone())
        });
        self.model = model;
        for kind in [MappingKind::Target, MappingKind::Addition] {
            let selection = match kind {
                MappingKind::Target => &mut self.target_mapping,
                MappingKind::Addition => &mut self.addition_mapping,
            };
            let items = kind.items(&self.settings);
            if !items
                .iter()
                .any(|item| Some(&item.id) == selection.as_ref())
            {
                *selection = items.first().map(|item| item.id.clone());
            }
        }
    }

    pub(super) fn selected_provider(&self) -> Option<&Provider> {
        self.settings
            .providers
            .iter()
            .find(|item| Some(&item.id) == self.provider.as_ref())
    }

    pub(super) fn provider_form(
        &mut self,
        id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = id
            .as_ref()
            .and_then(|id| self.settings.providers.iter().find(|item| &item.id == id));
        if id.is_some() && selected.is_none() {
            return;
        }
        let key_status = if let Some(id) = &id {
            match SecretStore::new(self.store.directory()).get(id) {
                Ok(Some(_)) => "已设置，留空保留现有 Key".into(),
                Ok(None) => "尚未设置，可稍后补充".into(),
                Err(error) => error.to_string(),
            }
        } else {
            "可在添加服务商后补充".into()
        };
        let editor = Editor::Provider {
            id,
            name: input(
                window,
                cx,
                selected.map_or("", |item| &item.name),
                "例如 OpenAI",
            ),
            url: input(
                window,
                cx,
                selected.map_or("", |item| &item.base_url),
                "https://example.com/v1",
            ),
            key: cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder("输入新的 API Key")
                    .masked(true)
            }),
            key_status,
            remove_key: false,
            protocol: selected.map_or(Protocol::ChatCompletions, |item| item.protocol),
            strategy: selected.map_or(Optimization::Generic, |item| item.optimization),
            optimize: selected.is_some_and(|item| item.optimize),
        };
        self.open_editor(editor, window, cx);
    }

    pub(super) fn model_form(
        &mut self,
        name: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(provider) = self.selected_provider() else {
            return;
        };
        let selected = name
            .as_ref()
            .and_then(|name| provider.models.iter().find(|item| &item.name == name));
        if name.is_some() && selected.is_none() {
            return;
        }
        let editor = Editor::Model {
            provider: provider.id.clone(),
            original: name,
            name: input(
                window,
                cx,
                selected.map_or("", |item| &item.name),
                "服务商 API 使用的模型名",
            ),
            alias: input(
                window,
                cx,
                selected
                    .and_then(|item| item.alias.as_deref())
                    .unwrap_or_default(),
                "可选",
            ),
        };
        self.open_editor(editor, window, cx);
    }

    pub(super) fn mapping_form(
        &mut self,
        kind: MappingKind,
        id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if kind == MappingKind::Addition && id.as_deref() == Some("none") {
            return;
        }
        let selected = id.as_ref().and_then(|id| {
            kind.items(&self.settings)
                .iter()
                .find(|item| &item.id == id)
        });
        if id.is_some() && selected.is_none() {
            return;
        }
        let editor = Editor::Mapping {
            kind,
            id,
            name: input(
                window,
                cx,
                selected.map_or("", |item| &item.name),
                "下拉菜单中的名称",
            ),
            value: cx.new(|cx| {
                TextareaState::new(window, cx)
                    .default_value(selected.map_or("", |item| item.value.as_str()).to_owned())
                    .placeholder("插入提示词的内容")
            }),
        };
        self.open_editor(editor, window, cx);
    }

    pub(super) fn request_delete(
        &mut self,
        item: Delete,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let label = match &item {
            Delete::Provider(id) => self
                .settings
                .providers
                .iter()
                .find(|item| &item.id == id)
                .map(|item| format!("删除「{}」及其模型和 API Key？", item.name)),
            Delete::Model { name, .. } => Some(format!("删除模型「{name}」？")),
            Delete::Mapping { kind, id } => kind
                .items(&self.settings)
                .iter()
                .find(|item| &item.id == id)
                .map(|item| format!("删除{}「{}」？", kind.label(), item.name)),
        };
        if let Some(label) = label {
            self.open_editor(Editor::Delete { item, label }, window, cx);
        }
    }

    fn open_editor(&mut self, editor: Editor, window: &mut Window, cx: &mut Context<Self>) {
        self.editor = Some(editor);
        self.status = None;
        self.recording = None;
        let focus = self.confirm_focus.clone();
        window.on_next_frame(move |window, cx| focus.focus(window, cx));
        cx.notify();
    }

    pub(super) fn confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &self.editor else { return };
        let mut next = self.settings.clone();
        let (key, selection) = match editor.apply_to(&mut next, cx) {
            Ok(result) => result,
            Err(error) => {
                self.error(error, cx);
                return;
            }
        };
        if self.apply(next, key, cx) {
            self.editor = None;
            match selection {
                Some(Selection::Provider(id)) => {
                    self.provider = Some(id);
                    self.model = None;
                }
                Some(Selection::Model(name)) => self.model = Some(name),
                Some(Selection::Mapping(MappingKind::Target, id)) => self.target_mapping = Some(id),
                Some(Selection::Mapping(MappingKind::Addition, id)) => {
                    self.addition_mapping = Some(id)
                }
                None => {}
            }
            self.repair_lists();
            self.focus.focus(window, cx);
        }
    }

    pub(super) fn editor_overlay(&self, cx: &Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let (bg, border, danger) = (theme.background, theme.border, theme.danger);
        let editor = self.editor.as_ref().expect("visible editor");
        let (title, body, deleting) = match editor {
            Editor::Provider {
                id,
                name,
                url,
                key,
                key_status,
                remove_key,
                protocol,
                strategy,
                optimize,
            } => (
                if id.is_some() {
                    "编辑服务商"
                } else {
                    "添加服务商"
                },
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(field("名称", name))
                    .child(field("基础网址", url))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child("接口")
                            .child(self.protocol_menu(*protocol, cx)),
                    )
                    .child(field("API Key", key))
                    .child(div().text_xs().child(key_status.clone()))
                    .when(id.is_some(), |this| {
                        this.child(
                            Checkbox::new("delete-key")
                                .label("删除现有 Key")
                                .checked(*remove_key)
                                .on_click(cx.listener(|this, checked, _, cx| {
                                    if let Some(Editor::Provider { remove_key, .. }) =
                                        &mut this.editor
                                    {
                                        *remove_key = *checked;
                                        cx.notify();
                                    }
                                })),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                Checkbox::new("use-optimization")
                                    .label("启用请求优化")
                                    .checked(*optimize)
                                    .on_click(cx.listener(|this, checked, _, cx| {
                                        if let Some(Editor::Provider { optimize, .. }) =
                                            &mut this.editor
                                        {
                                            *optimize = *checked;
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(self.strategy_menu(*strategy, *optimize, cx)),
                    ),
                false,
            ),
            Editor::Model {
                original,
                name,
                alias,
                ..
            } => (
                if original.is_some() {
                    "编辑模型"
                } else {
                    "添加模型"
                },
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(field("API 模型名", name))
                    .child(field("显示别名", alias)),
                false,
            ),
            Editor::Mapping {
                id, name, value, ..
            } => (
                if id.is_some() {
                    "编辑变量映射"
                } else {
                    "添加变量映射"
                },
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(field("显示名称", name))
                    .child(div().text_sm().child("替换内容"))
                    .child(Textarea::new(value).h(px(100.))),
                false,
            ),
            Editor::Delete { label, .. } => ("确认删除", div().child(label.clone()), true),
        };
        div()
            .id("settings-modal")
            .occlude()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::black().opacity(0.25))
            .child(
                div()
                    .id("settings-modal-content")
                    .role(Role::Dialog)
                    .aria_label(title)
                    .max_h_full()
                    .overflow_y_scroll()
                    .w(px(490.))
                    .max_w_full()
                    .p_5()
                    .rounded_lg()
                    .bg(bg)
                    .border_1()
                    .border_color(border)
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(div().text_lg().font_semibold().child(title))
                    .child(body)
                    .when_some(
                        self.status.as_ref().filter(|(error, _)| *error),
                        |this, (_, message)| {
                            this.child(div().text_sm().text_color(danger).child(message.clone()))
                        },
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(Button::new("cancel-edit").label("取消").on_click(
                                cx.listener(|this, _, window, cx| this.cancel(window, cx)),
                            ))
                            .child(
                                div()
                                    .key_context("PrefConfirm")
                                    .track_focus(&self.confirm_focus)
                                    .child(
                                        Button::new("confirm-edit")
                                            .primary()
                                            .label(if deleting { "删除" } else { "确定" })
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.confirm(window, cx)
                                            })),
                                    ),
                            ),
                    )
                    .focus_trap("preferences-editor", &self.modal_focus),
            )
    }

    fn protocol_menu(&self, protocol: Protocol, cx: &Context<Self>) -> impl IntoElement {
        let entity = cx.weak_entity();
        Button::new("protocol")
            .label(protocol_name(protocol))
            .small()
            .dropdown_menu(move |menu, _, _| {
                [Protocol::Responses, Protocol::ChatCompletions]
                    .into_iter()
                    .fold(menu, |menu, choice| {
                        let entity = entity.clone();
                        menu.item(
                            PopupMenuItem::new(protocol_name(choice))
                                .checked(choice == protocol)
                                .on_click(move |_, _, cx| {
                                    let _ = entity.update(cx, |view, cx| {
                                        if let Some(Editor::Provider { protocol, .. }) =
                                            &mut view.editor
                                        {
                                            *protocol = choice;
                                            cx.notify();
                                        }
                                    });
                                }),
                        )
                    })
            })
    }

    fn strategy_menu(
        &self,
        strategy: Optimization,
        enabled: bool,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let entity = cx.weak_entity();
        Button::new("strategy")
            .label(strategy_name(strategy))
            .small()
            .disabled(!enabled)
            .dropdown_menu(move |menu, _, _| {
                [
                    Optimization::Generic,
                    Optimization::OpenAi,
                    Optimization::AlibabaCloud,
                    Optimization::Zhipu,
                    Optimization::XiaomiMimo,
                ]
                .into_iter()
                .fold(menu, |menu, choice| {
                    let entity = entity.clone();
                    menu.item(
                        PopupMenuItem::new(strategy_name(choice))
                            .checked(choice == strategy)
                            .on_click(move |_, _, cx| {
                                let _ = entity.update(cx, |view, cx| {
                                    if let Some(Editor::Provider { strategy, .. }) =
                                        &mut view.editor
                                    {
                                        *strategy = choice;
                                        cx.notify();
                                    }
                                });
                            }),
                    )
                })
            })
    }
}

enum Selection {
    Provider(String),
    Model(String),
    Mapping(MappingKind, String),
}

impl Editor {
    fn apply_to(
        &self,
        settings: &mut Settings,
        cx: &gpui::App,
    ) -> Result<(Option<KeyEdit>, Option<Selection>), String> {
        match self {
            Self::Provider {
                id,
                name,
                url,
                key,
                remove_key,
                protocol,
                strategy,
                optimize,
                ..
            } => {
                let name = label(name, cx, "请填写有效的服务商名称")?;
                let url = url.read(cx).value().trim().to_owned();
                resolve(&url, *protocol).map_err(|error| error.to_string())?;
                if settings.providers.iter().any(|item| {
                    Some(&item.id) != id.as_ref() && item.name.to_lowercase() == name.to_lowercase()
                }) {
                    return Err("已有同名服务商".into());
                }
                let key = key.read(cx).value();
                if *remove_key && !key.trim().is_empty() {
                    return Err("请输入替换 Key，或选择删除现有 Key".into());
                }
                let provider_id = if let Some(id) = id {
                    id.clone()
                } else {
                    new_id()?
                };
                let key = if *remove_key {
                    Some(KeyEdit::Remove {
                        provider: provider_id.clone(),
                    })
                } else if !key.trim().is_empty() {
                    Some(KeyEdit::Replace {
                        provider: provider_id.clone(),
                        key: ApiKey::new(key.to_string()).map_err(|error| error.to_string())?,
                    })
                } else {
                    None
                };
                if let Some(item) = settings
                    .providers
                    .iter_mut()
                    .find(|item| item.id == provider_id)
                {
                    item.name = name;
                    item.base_url = url;
                    item.protocol = *protocol;
                    item.optimization = *strategy;
                    item.optimize = *optimize;
                } else if id.is_none() {
                    settings.providers.push(Provider {
                        id: provider_id.clone(),
                        name,
                        base_url: url,
                        protocol: *protocol,
                        optimization: *strategy,
                        optimize: *optimize,
                        models: vec![],
                    });
                } else {
                    return Err("该服务商已不存在".into());
                }
                Ok((key, Some(Selection::Provider(provider_id))))
            }
            Self::Model {
                provider,
                original,
                name,
                alias,
            } => {
                let name = label(name, cx, "请填写 API 模型名")?;
                if name.chars().any(char::is_whitespace) {
                    return Err("API 模型名中不能有空白字符".into());
                }
                let alias = alias.read(cx).value().trim().to_owned();
                if alias.chars().any(char::is_control) {
                    return Err("模型别名含有无效字符".into());
                }
                let model = Model {
                    name: name.clone(),
                    alias: (!alias.is_empty()).then_some(alias),
                };
                let item = settings
                    .providers
                    .iter_mut()
                    .find(|item| &item.id == provider)
                    .ok_or("该服务商已不存在")?;
                if item
                    .models
                    .iter()
                    .any(|item| item.name == name && Some(&item.name) != original.as_ref())
                {
                    return Err("当前服务商已有该 API 模型名".into());
                }
                if let Some(original) = original {
                    let old = item
                        .models
                        .iter_mut()
                        .find(|item| &item.name == original)
                        .ok_or("该模型已不存在")?;
                    *old = model;
                    if settings.selection.provider.as_ref() == Some(provider)
                        && settings.selection.model.as_ref() == Some(original)
                    {
                        settings.selection.model = Some(name.clone());
                    }
                } else {
                    item.models.push(model);
                }
                Ok((None, Some(Selection::Model(name))))
            }
            Self::Mapping {
                kind,
                id,
                name,
                value,
            } => {
                let name = label(name, cx, "请填写映射的显示名称")?;
                let value = value.read(cx).value().trim().to_owned();
                if value.is_empty() {
                    return Err("请填写映射的替换内容".into());
                }
                let items = kind.items_mut(settings);
                if items.iter().any(|item| {
                    Some(&item.id) != id.as_ref() && item.name.to_lowercase() == name.to_lowercase()
                }) {
                    return Err("该列表已有同名映射".into());
                }
                let selection = if let Some(id) = id {
                    let item = items
                        .iter_mut()
                        .find(|item| &item.id == id)
                        .ok_or("该映射已不存在")?;
                    item.name = name;
                    item.value = value;
                    id.clone()
                } else {
                    let id = new_id()?;
                    items.push(Mapping {
                        id: id.clone(),
                        name,
                        value,
                    });
                    id
                };
                Ok((None, Some(Selection::Mapping(*kind, selection))))
            }
            Self::Delete { item, .. } => {
                let key = match item {
                    Delete::Provider(id) => {
                        settings.providers.retain(|item| &item.id != id);
                        Some(KeyEdit::Remove {
                            provider: id.clone(),
                        })
                    }
                    Delete::Model { provider, name } => {
                        let provider = settings
                            .providers
                            .iter_mut()
                            .find(|item| &item.id == provider)
                            .ok_or("该服务商已不存在")?;
                        provider.models.retain(|item| &item.name != name);
                        None
                    }
                    Delete::Mapping { kind, id } => {
                        if !kind.removable(id, settings) {
                            return Err("此映射需保留".into());
                        }
                        kind.items_mut(settings).retain(|item| &item.id != id);
                        None
                    }
                };
                Ok((key, None))
            }
        }
    }
}

fn new_id() -> Result<String, String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| "无法生成稳定 ID")?;
    Ok(format!("{:032x}", u128::from_le_bytes(bytes)))
}

fn input(
    window: &mut Window,
    cx: &mut Context<Preferences>,
    value: &str,
    placeholder: &'static str,
) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(placeholder)
            .default_value(value.to_owned())
    })
}

fn field(title: &'static str, input: &Entity<InputState>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_sm().child(title))
        .child(Input::new(input).aria_label(title))
}

fn label(
    state: &Entity<InputState>,
    cx: &gpui::App,
    invalid: &'static str,
) -> Result<String, String> {
    let text = state.read(cx).value().trim().to_owned();
    if text.is_empty() || text.chars().any(char::is_control) {
        Err(invalid.into())
    } else {
        Ok(text)
    }
}

fn protocol_name(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Responses => "OpenAI Responses",
        Protocol::ChatCompletions => "兼容 Chat Completions",
    }
}

fn strategy_name(strategy: Optimization) -> &'static str {
    match strategy {
        Optimization::Generic => "通用方案",
        Optimization::OpenAi => "OpenAI",
        Optimization::AlibabaCloud => "阿里云百炼",
        Optimization::Zhipu => "智谱 AI",
        Optimization::XiaomiMimo => "小米 MiMo",
    }
}
