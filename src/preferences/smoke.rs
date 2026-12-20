use std::time::{Duration, Instant};

use ai_translator::{
    diagnostics::LOG_FILE,
    prompt::DEFAULT_TEMPLATE,
    secrets::SecretStore,
    settings::{Mapping, Model, SETTINGS_FILE},
};
use gpui::{
    App, Context, Keystroke, PlatformInput, ScrollDelta, ScrollEvent, ScrollHandle, Window, point,
    px,
};
use gpui_kit_assets::IconName;

use crate::shortcuts::Kind;

use super::{
    Page, Preferences, SAVE_DELAY,
    forms::{Editor, MappingKind},
};

impl Preferences {
    pub(super) fn run_smoke(window: &Window, cx: &Context<Self>) {
        cx.spawn_in(window, async move |entity, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            cx.update(|window, cx| {
                for icon in [
                    IconName::Check,
                    IconName::LoaderCircle,
                    IconName::Play,
                    IconName::Square,
                ] {
                    let path = icon.path();
                    assert!(
                        cx.asset_source().load(&path).unwrap().is_some(),
                        "missing {path}"
                    );
                }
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
                        view.change_page(Page::Models, window, cx);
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
                        view.change_page(Page::Prompts, window, cx);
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
                            .update(cx, |input, cx| input.replace_all("无效模板", window, cx));
                        view.mapping_form(MappingKind::Addition, window, cx);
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
                        let id = view.addition_mapping.clone().expect("selected addition");
                        let draft = &view.mapping_drafts[&(MappingKind::Addition, id)];
                        draft
                            .name
                            .update(cx, |input, cx| input.replace_all("精简语气", window, cx));
                        draft.value.update(cx, |input, cx| {
                            input.replace_all("译文简洁自然。", window, cx)
                        });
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
            })
            .expect("settings window");

            cx.background_executor()
                .timer(SAVE_DELAY + Duration::from_millis(100))
                .await;
            cx.update(|window, cx| {
                entity
                    .update(cx, |view, cx| {
                        assert!(view.prompt_error.is_some());
                        assert_eq!(
                            view.store.load().unwrap().settings.prompt_template,
                            DEFAULT_TEMPLATE
                        );
                        view.prompt.update(cx, |input, cx| {
                            input.replace_all(
                                format!("{DEFAULT_TEMPLATE}\n阶段性修改。"),
                                window,
                                cx,
                            );
                            input.replace_all(
                                format!("{DEFAULT_TEMPLATE}\n保持术语一致。"),
                                window,
                                cx,
                            );
                        });
                    })
                    .expect("settings view");
            })
            .expect("settings window");
            cx.update(|_, cx| {
                entity
                    .update(cx, |view, _| {
                        assert!(view.prompt_pending.is_some());
                        assert_eq!(
                            view.store.load().unwrap().settings.prompt_template,
                            DEFAULT_TEMPLATE
                        );
                    })
                    .expect("settings view");
            })
            .expect("settings window");
            cx.background_executor()
                .timer(SAVE_DELAY + Duration::from_millis(100))
                .await;
            cx.update(|_, cx| {
                entity
                    .update(cx, |view, _| {
                        assert!(view.prompt_error.is_none());
                        assert_eq!(
                            view.store.load().unwrap().settings.prompt_template,
                            format!("{DEFAULT_TEMPLATE}\n保持术语一致。")
                        );
                    })
                    .expect("settings view");
            })
            .expect("settings window");

            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                let saved = cx
                    .update(|_, cx| {
                        entity.update(cx, |view, _| {
                            view.store
                                .load()
                                .unwrap()
                                .settings
                                .additions
                                .iter()
                                .any(|item| {
                                    item.name == "精简语气" && item.value == "译文简洁自然。"
                                })
                        })
                    })
                    .expect("settings window")
                    .expect("settings view");
                if saved {
                    break;
                }
                assert!(Instant::now() < deadline, "inline edits were not saved");
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
            cx.update(|window, cx| {
                entity
                    .update(cx, |view, cx| {
                        let id = view.addition_mapping.clone().expect("selected addition");
                        let draft = &view.mapping_drafts[&(MappingKind::Addition, id)];
                        draft.value.update(cx, |input, cx| {
                            input.replace_all("保留术语，译文简洁。", window, cx)
                        });
                    })
                    .expect("settings view");
            })
            .expect("settings window");
            cx.background_executor()
                .timer(Duration::from_millis(30))
                .await;
            cx.update(|window, cx| {
                entity
                    .update(cx, |view, cx| {
                        let id = view.addition_mapping.clone().expect("selected addition");
                        view.select_mapping(MappingKind::Addition, "none".to_owned(), window, cx);
                        assert!(
                            !view
                                .mapping_drafts
                                .contains_key(&(MappingKind::Addition, "none".to_owned()))
                        );
                        let saved = view.store.load().unwrap().settings;
                        assert_eq!(
                            saved
                                .additions
                                .iter()
                                .find(|item| item.id == id)
                                .unwrap()
                                .value,
                            "保留术语，译文简洁。"
                        );
                        assert!(
                            saved
                                .additions
                                .iter()
                                .find(|item| item.id == "none")
                                .unwrap()
                                .value
                                .is_empty()
                        );
                        view.settings
                            .target_languages
                            .extend((0..25).map(|index| Mapping {
                                id: format!("smoke-language-{index}"),
                                name: format!("测试语言 {index}"),
                                value: format!("Language {index}"),
                            }));
                        view.settings.providers[0]
                            .models
                            .extend((0..25).map(|index| Model {
                                name: format!("local-model-{index}"),
                                alias: None,
                            }));
                        cx.notify();
                    })
                    .expect("settings view");
            })
            .expect("settings window");

            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            cx.update(|window, cx| {
                let (list, page) = entity
                    .update(cx, |view, _| {
                        (view.targets_scroll.clone(), view.page_scroll.clone())
                    })
                    .expect("settings view");
                assert_list_scroll(&list, &page, window, cx);
                entity
                    .update(cx, |view, cx| {
                        view.prompt.update(cx, |input, cx| {
                            input.replace_all(
                                format!("{DEFAULT_TEMPLATE}\n请保持术语一致。"),
                                window,
                                cx,
                            );
                        });
                    })
                    .expect("settings view");
            })
            .expect("settings window");
            cx.update(|window, cx| {
                entity
                    .update(cx, |view, cx| {
                        view.change_page(Page::Models, window, cx);
                        assert_eq!(
                            view.store.load().unwrap().settings.prompt_template,
                            format!("{DEFAULT_TEMPLATE}\n请保持术语一致。")
                        );
                    })
                    .expect("settings view");
            })
            .expect("settings window");

            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            cx.update(|window, cx| {
                let (list, page) = entity
                    .update(cx, |view, _| {
                        (view.models_scroll.clone(), view.page_scroll.clone())
                    })
                    .expect("settings view");
                assert_list_scroll(&list, &page, window, cx);
                println!("Settings smoke test passed");
                cx.quit();
            })
            .expect("settings window");
        })
        .detach();
    }
}

fn assert_list_scroll(list: &ScrollHandle, page: &ScrollHandle, window: &mut Window, cx: &mut App) {
    let visible = list.bounds().intersect(&page.bounds());
    assert!(visible.size.height > px(0.), "list is visible");
    assert!(list.max_offset().y > px(0.), "list has hidden rows");
    let list_start = list.offset().y;
    let page_start = page.offset().y;
    window.dispatch_event(
        PlatformInput::Scroll(ScrollEvent {
            position: visible.center(),
            delta: ScrollDelta::Lines(point(0., -3.)),
            ..Default::default()
        }),
        cx,
    );
    assert!(list.offset().y < list_start, "wheel scrolled the list");
    assert_eq!(page.offset().y, page_start, "wheel left the page in place");
}
