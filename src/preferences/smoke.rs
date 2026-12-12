use std::time::Duration;

use ai_translator::{diagnostics::LOG_FILE, secrets::SecretStore, settings::SETTINGS_FILE};
use gpui::{Context, Keystroke, Window};

use crate::shortcuts::Kind;

use super::{
    Page, Preferences,
    forms::{Editor, MappingKind},
};

impl Preferences {
    pub(super) fn run_smoke(window: &Window, cx: &Context<Self>) {
        cx.spawn_in(window, async move |entity, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            cx.update(|window, cx| {
                entity
                    .update(cx, |view, cx| {
                        view.typography
                            .original
                            .size
                            .update(cx, |input, cx| input.set_value("20", window, cx));
                        view.typography
                            .translation
                            .size
                            .update(cx, |input, cx| input.set_value("23", window, cx));
                        view.save_typography(cx);
                        assert_eq!(view.settings.appearance.original.size, Some(20));
                        assert_eq!(view.settings.appearance.translation.size, Some(23));
                        view.idle
                            .update(cx, |input, cx| input.set_value("0", window, cx));
                        view.save_timers(cx);
                        assert!(view.status.as_ref().is_some_and(|(error, _)| *error));
                        view.idle
                            .update(cx, |input, cx| input.set_value("3", window, cx));
                        view.save_timers(cx);
                        assert_eq!(view.settings.general.idle_seconds, 3);
                        view.autostart(true, cx);
                        assert!(view.settings.general.launch_at_login);
                        view.autostart(false, cx);
                        view.set_shortcut(Kind::ShowWindow, None, cx);
                        view.recording = Some(Kind::Settings);
                        view.focus.focus(window, cx);
                    })
                    .expect("settings view");
                let os = cx.platform_info().os;
                let duplicate = ai_translator::settings::Shortcuts::default()
                    .translate
                    .unwrap();
                window.dispatch_keystroke(Keystroke::parse_with_os(&duplicate, os).unwrap(), cx);
                entity
                    .update(cx, |view, _| {
                        assert_eq!(view.recording, Some(Kind::Settings));
                        assert!(view.status.as_ref().is_some_and(|(error, _)| *error));
                    })
                    .expect("settings view");
                window
                    .dispatch_keystroke(Keystroke::parse_with_os("ctrl-shift-y", os).unwrap(), cx);
                entity
                    .update(cx, |view, cx| {
                        assert_eq!(
                            view.settings.general.shortcuts.show_settings.as_deref(),
                            Some("ctrl-shift-y")
                        );
                        assert!(view.recording.is_none());
                        view.set_diagnostics(true, cx);
                        assert!(view.store.directory().join(LOG_FILE).is_file());
                        view.change_page(Page::Models, cx);
                        view.provider_form(None, window, cx);
                        let Some(Editor::Provider { name, url, key, .. }) = &view.editor else {
                            panic!("provider form")
                        };
                        name.update(cx, |input, cx| input.set_value("本地测试", window, cx));
                        url.update(cx, |input, cx| {
                            input.set_value("http://127.0.0.1:12345/v1", window, cx)
                        });
                        key.update(cx, |input, cx| {
                            input.set_value("mock-settings-key", window, cx)
                        });
                    })
                    .expect("settings view");
            })
            .expect("settings window");

            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            cx.update(|window, cx| {
                window.dispatch_keystroke(Keystroke::parse("enter").unwrap(), cx);
                entity
                    .update(cx, |view, cx| {
                        assert!(view.editor.is_none(), "{:?}", view.status);
                        let provider_id = view.provider.clone().expect("selected provider");
                        let secrets = SecretStore::new(view.store.directory());
                        assert!(secrets.get(&provider_id).unwrap().is_some());
                        view.provider_form(Some(provider_id.clone()), window, cx);
                        let Some(Editor::Provider { name, .. }) = &view.editor else {
                            panic!("provider form")
                        };
                        name.update(cx, |input, cx| input.set_value("已改名", window, cx));
                        view.confirm(window, cx);
                        assert_eq!(view.provider.as_deref(), Some(provider_id.as_str()));
                        assert!(secrets.get(&provider_id).unwrap().is_some());
                        view.model_form(None, window, cx);
                        let Some(Editor::Model { name, alias, .. }) = &view.editor else {
                            panic!("model form")
                        };
                        name.update(cx, |input, cx| input.set_value("org/Model.1", window, cx));
                        alias.update(cx, |input, cx| input.set_value("示例模型", window, cx));
                        view.confirm(window, cx);
                        assert_eq!(
                            view.settings.selected_model().unwrap().1.name,
                            "org/Model.1"
                        );
                        assert!(
                            !std::fs::read_to_string(view.store.directory().join(SETTINGS_FILE))
                                .unwrap()
                                .contains("mock-settings-key")
                        );
                        view.change_page(Page::Prompts, cx);
                    })
                    .expect("settings view");
            })
            .expect("settings window");

            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            cx.update(|window, cx| {
                entity
                    .update(cx, |view, cx| {
                        view.prompt
                            .update(cx, |input, cx| input.set_value("无效模板", window, cx));
                        view.save_prompt(cx);
                        assert!(view.status.as_ref().is_some_and(|(error, _)| *error));
                        let template = format!(
                            "{}\n保持术语一致。",
                            ai_translator::prompt::DEFAULT_TEMPLATE
                        );
                        view.prompt
                            .update(cx, |input, cx| input.set_value(template, window, cx));
                        view.save_prompt(cx);
                        assert!(view.settings.prompt_template.ends_with("保持术语一致。"));
                        view.mapping_form(MappingKind::Addition, None, window, cx);
                        let Some(Editor::Mapping { name, value, .. }) = &view.editor else {
                            panic!("mapping form")
                        };
                        name.update(cx, |input, cx| input.set_value("简洁语气", window, cx));
                        value.update(cx, |input, cx| input.set_value("尽量简洁。", window, cx));
                        view.confirm(window, cx);
                        assert!(
                            view.settings
                                .additions
                                .iter()
                                .any(|item| item.name == "简洁语气")
                        );
                        assert!(
                            view.settings
                                .additions
                                .iter()
                                .any(|item| item.id == "none" && item.value.is_empty())
                        );
                        view.set_diagnostics(false, cx);
                        assert!(!view.store.directory().join(LOG_FILE).exists());
                        assert!(
                            view.store
                                .load()
                                .unwrap()
                                .settings
                                .general
                                .shortcuts
                                .show_window
                                .is_none()
                        );
                    })
                    .expect("settings view");
                println!("Settings smoke test passed");
                cx.quit();
            })
            .expect("settings window");
        })
        .detach();
    }
}
