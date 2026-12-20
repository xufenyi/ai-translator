mod appearance;
mod forms;
mod mappings;
mod pages;
mod smoke;

use std::{collections::HashMap, time::Duration};

use ai_translator::{
    autostart, diagnostics,
    settings::{EditError, KeyEdit, Settings, SettingsStore},
};
use async_channel::Sender;
use gpui::{
    AppContext, Context, Entity, FocusHandle, InputPreference, Render, Role, ScrollHandle,
    Subscription, Task, Window, div, prelude::*, px,
};
use gpui_component::{
    ActiveTheme, Sizable,
    button::{Button, ButtonVariants},
    input::{InputEvent, InputState, TextareaState},
};

use crate::{
    CancelEdit, ConfirmEdit,
    desktop::{self, Capabilities, Command},
    shortcuts::{self, Kind},
};

use forms::Editor;
use mappings::{MappingDraft, MappingKey};

const SAVE_DELAY: Duration = Duration::from_millis(350);

#[derive(Clone, Copy, Eq, PartialEq)]
enum Page {
    General,
    Models,
    Prompts,
}

pub(crate) struct Preferences {
    store: SettingsStore,
    settings: Settings,
    commands: Sender<Command>,
    capabilities: Entity<Capabilities>,
    acrylic_available: bool,
    acrylic: bool,
    focus: FocusHandle,
    modal_focus: FocusHandle,
    confirm_focus: FocusHandle,
    _record_keys: Subscription,
    page: Page,
    recording: Option<Kind>,
    status: Option<(bool, String)>,
    idle: Entity<InputState>,
    countdown: Entity<InputState>,
    prompt: Entity<TextareaState>,
    prompt_saved: String,
    prompt_pending: Option<Task<()>>,
    prompt_error: Option<String>,
    typography: appearance::Typography,
    page_scroll: ScrollHandle,
    providers_scroll: ScrollHandle,
    models_scroll: ScrollHandle,
    targets_scroll: ScrollHandle,
    additions_scroll: ScrollHandle,
    mapping_drafts: HashMap<MappingKey, MappingDraft>,
    provider: Option<String>,
    model: Option<String>,
    target_mapping: Option<String>,
    addition_mapping: Option<String>,
    editor: Option<Editor>,
    system_autostart: Result<bool, String>,
    simulate_desktop: bool,
}

impl Preferences {
    pub(crate) fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        store: SettingsStore,
        fallback: Settings,
        capabilities: Entity<Capabilities>,
        commands: Sender<Command>,
        simulate_desktop: bool,
    ) -> Self {
        let (settings, status) = match store.load() {
            Ok(loaded) => (loaded.settings, None),
            Err(error) => (fallback, Some((true, error.to_string()))),
        };
        let idle = number_input(window, cx, settings.general.idle_seconds);
        let countdown = number_input(window, cx, settings.general.countdown_seconds);
        let prompt_saved = settings.prompt_template.clone();
        let prompt =
            cx.new(|cx| TextareaState::new(window, cx).default_value(prompt_saved.clone()));
        cx.subscribe_in(
            &prompt,
            window,
            |view, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::Change) {
                    view.queue_prompt_edit(window, cx);
                }
            },
        )
        .detach();
        let typography = appearance::Typography::new(&settings.appearance, window, cx);
        cx.observe_in(&capabilities, window, |_, _, _, cx| cx.notify())
            .detach();
        cx.observe_window_activation(window, |view, window, cx| {
            if window.is_window_active() {
                view.check_acrylic_support(window, cx);
            }
        })
        .detach();
        cx.observe_window_appearance(window, |view, window, cx| {
            view.check_acrylic_support(window, cx);
        })
        .detach();
        let entity = cx.weak_entity();
        let closing = entity.clone();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = closing.update(cx, |view, cx| view.flush_prompt_edits(cx));
            true
        });
        let window_id = window.window_handle().window_id();
        let record_keys = cx.intercept_keystrokes(move |event, window, cx| {
            if window.window_handle().window_id() != window_id {
                return;
            }
            if entity
                .update(cx, |view, cx| {
                    let Some(kind) = view.recording else {
                        return false;
                    };
                    if event.keystroke.is_modifier_key() {
                        return true;
                    }
                    if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                        view.recording = None;
                        cx.notify();
                        return true;
                    }
                    if event.input_preference == InputPreference::CharacterInput {
                        return true;
                    }
                    let value = event.keystroke.unparse(cx.platform_info().os);
                    view.set_shortcut(kind, Some(value), cx);
                    true
                })
                .unwrap_or(false)
            {
                cx.stop_propagation();
            }
        });
        let acrylic_available = desktop::supports_acrylic(window);
        let acrylic =
            crate::appearance::material(window, settings.appearance.material, acrylic_available);
        let mut view = Self {
            store,
            settings,
            commands,
            capabilities,
            acrylic_available,
            acrylic,
            focus: cx.focus_handle(),
            modal_focus: cx.focus_handle(),
            confirm_focus: cx.focus_handle().tab_stop(true),
            _record_keys: record_keys,
            page: Page::General,
            recording: None,
            status,
            idle,
            countdown,
            prompt,
            prompt_saved,
            prompt_pending: None,
            prompt_error: None,
            typography,
            page_scroll: ScrollHandle::new(),
            providers_scroll: ScrollHandle::new(),
            models_scroll: ScrollHandle::new(),
            targets_scroll: ScrollHandle::new(),
            additions_scroll: ScrollHandle::new(),
            mapping_drafts: HashMap::new(),
            provider: None,
            model: None,
            target_mapping: None,
            addition_mapping: None,
            editor: None,
            system_autostart: if simulate_desktop {
                Ok(false)
            } else {
                autostart::enabled().map_err(|error| error.to_string())
            },
            simulate_desktop,
        };
        view.repair_lists();
        if simulate_desktop {
            Self::run_smoke(window, cx);
        }
        view
    }

    fn apply(&mut self, next: Settings, key: Option<KeyEdit>, cx: &mut Context<Self>) -> bool {
        match self.store.edit(&self.settings, next, key) {
            Ok(settings) => {
                self.settings = settings;
                self.status = Some((false, "设置已保存".into()));
                self.repair_lists();
                let _ = self.commands.try_send(Command::ReloadSettings);
                cx.notify();
                true
            }
            Err(error) => {
                if matches!(error, EditError::Conflict)
                    && let Ok(loaded) = self.store.load()
                {
                    self.settings = loaded.settings;
                    self.repair_lists();
                }
                self.error(error.to_string(), cx);
                false
            }
        }
    }

    fn error(&mut self, error: impl Into<String>, cx: &mut Context<Self>) {
        self.status = Some((true, error.into()));
        cx.notify();
    }

    fn set_shortcut(&mut self, kind: Kind, value: Option<String>, cx: &mut Context<Self>) {
        if let Some(value) = &value
            && let Err(error) = shortcuts::validate(
                kind,
                value,
                &self.settings.general.shortcuts,
                cx.platform_info().os,
            )
        {
            self.error(error, cx);
            return;
        }
        let mut next = self.settings.clone();
        kind.set(&mut next.general.shortcuts, value);
        if self.apply(next, None, cx) {
            self.recording = None;
        }
    }

    fn autostart(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let mut next = self.settings.clone();
        let previous = self
            .system_autostart
            .as_ref()
            .copied()
            .unwrap_or(next.general.launch_at_login);
        if !self.simulate_desktop
            && let Err(error) = autostart::set(enabled)
        {
            self.error(format!("无法修改系统登录项（{error}）"), cx);
            return;
        }
        next.general.launch_at_login = enabled;
        if self.apply(next, None, cx) {
            self.system_autostart = Ok(enabled);
        } else if !self.simulate_desktop
            && let Err(error) = autostart::set(previous)
        {
            self.system_autostart = autostart::enabled().map_err(|error| error.to_string());
            self.error(format!("无法保存设置，也无法恢复原登录项（{error}）"), cx);
        }
    }

    fn set_diagnostics(&mut self, enabled: bool, cx: &mut Context<Self>) {
        let mut next = self.settings.clone();
        next.general.diagnostics = enabled;
        if self.apply(next, None, cx) {
            let result = if enabled {
                diagnostics::write(self.store.directory(), diagnostics::Event::PreferencesSaved)
            } else {
                diagnostics::clear(self.store.directory())
            };
            match result {
                Ok(()) if !enabled => self.status = None,
                Err(error) => self.error(format!("无法更新诊断日志（{error}）"), cx),
                _ => {}
            }
        }
    }

    fn open_config_directory(&mut self, cx: &mut Context<Self>) {
        let directory = self.store.directory();
        if let Err(error) =
            std::fs::create_dir_all(directory).and_then(|()| open::that_detached(directory))
        {
            self.error(format!("无法打开配置文件夹（{error}）"), cx);
        }
    }

    fn refresh_material(&mut self, window: &Window) {
        let requested = self.settings.appearance.material;
        let supported = self.acrylic_available;
        if self.acrylic != (supported && requested == ai_translator::settings::Material::Acrylic) {
            self.acrylic = crate::appearance::material(window, requested, supported);
        }
    }

    fn check_acrylic_support(&mut self, window: &Window, cx: &mut Context<Self>) {
        let supported = desktop::supports_acrylic(window);
        if self.acrylic_available != supported {
            self.acrylic_available = supported;
            cx.notify();
        }
    }

    fn change_page(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        if self.page == page {
            return;
        }
        if self.page == Page::Prompts {
            self.flush_prompt_edits(cx);
        }
        if page == Page::Prompts {
            self.prepare_mapping_editors(window, cx);
        }
        self.page = page;
        self.page_scroll.set_offset(gpui::Point::default());
        self.status = None;
        self.recording = None;
        cx.notify();
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.recording.take().is_some() || self.editor.take().is_some() {
            self.status = None;
            self.focus.focus(window, cx);
            cx.notify();
        } else {
            self.flush_prompt_edits(cx);
            window.remove_window();
        }
    }
}

impl Render for Preferences {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.refresh_material(window);
        let theme = cx.theme();
        let (bg, border, muted, error) = (
            if self.acrylic {
                theme.background.opacity(0.86)
            } else {
                theme.background
            },
            theme.border,
            theme.muted_foreground,
            theme.danger,
        );
        let tabs = [
            (Page::General, "通用设置"),
            (Page::Models, "模型管理"),
            (Page::Prompts, "提示词管理"),
        ];
        div()
            .key_context("TranslatorPreferences")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &CancelEdit, window, cx| this.cancel(window, cx)))
            .on_action(cx.listener(|this, _: &ConfirmEdit, window, cx| this.confirm(window, cx)))
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(bg)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_5()
                    .py_3()
                    .border_b_1()
                    .border_color(border)
                    .children(tabs.into_iter().map(|(page, label)| {
                        Button::new(label)
                            .small()
                            .label(label)
                            .when(page == self.page, |button| button.primary())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.change_page(page, window, cx)
                            }))
                    })),
            )
            .child(
                div()
                    .id("settings-page")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.page_scroll)
                    .p_5()
                    .child(match self.page {
                        Page::General => self.general_page(cx).into_any_element(),
                        Page::Models => self.models_page(cx).into_any_element(),
                        Page::Prompts => self.prompts_page(cx).into_any_element(),
                    }),
            )
            .when(self.editor.is_none(), |view| {
                view.child(
                    div()
                        .min_h(px(34.))
                        .px_5()
                        .py_2()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(div().id("preferences-status").text_sm().flex_1().when_some(
                            self.status.clone(),
                            |view, (failed, message)| {
                                view.role(if failed { Role::Alert } else { Role::Status })
                                    .text_color(if failed { error } else { muted })
                                    .child(message)
                            },
                        )),
                )
            })
            .when(self.editor.is_some(), |view| {
                view.child(self.editor_overlay(cx))
            })
    }
}

fn number_input(
    window: &mut Window,
    cx: &mut Context<Preferences>,
    value: u32,
) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(window, cx)
            .default_value(value.to_string())
            .validate(|value, _| {
                value.is_empty()
                    || value.parse::<u32>().is_ok()
                        && value.bytes().all(|byte| byte.is_ascii_digit())
            })
    })
}
