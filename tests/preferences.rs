use std::{
    fs,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use ai_translator::{
    diagnostics::{self, Event, LOG_FILE},
    secrets::{ApiKey, SecretStore},
    settings::{EditError, KeyEdit, Optimization, Protocol, Provider, SettingsStore},
    translation::{HttpFailure, TranslationError},
};

#[test]
fn provider_edit_keeps_the_key_and_old_preferences_cannot_overwrite_new_values() {
    let directory = tempfile::tempdir().unwrap();
    let store = SettingsStore::new(directory.path());
    let secrets = SecretStore::new(directory.path());
    let defaults = store.load().unwrap().settings;
    let mut next = defaults.clone();
    next.providers.push(Provider {
        id: "stable".into(),
        name: "原名称".into(),
        base_url: "http://127.0.0.1/v1".into(),
        protocol: Protocol::ChatCompletions,
        optimization: Optimization::Generic,
        optimize: false,
        models: vec![],
    });
    let first = store
        .edit(
            &defaults,
            next,
            Some(KeyEdit::Replace {
                provider: "stable".into(),
                key: ApiKey::new("provider-test-key".into()).unwrap(),
            }),
        )
        .unwrap();
    let mut next = first.clone();
    next.providers[0].name = "新名称".into();
    let renamed = store.edit(&first, next, None).unwrap();
    assert_eq!(renamed.providers[0].id, "stable");
    assert!(secrets.get("stable").unwrap().is_some());
    let mut old = first.clone();
    old.general.watch_clipboard = false;
    assert!(matches!(
        store.edit(&first, old, None),
        Err(EditError::Conflict)
    ));
    let mut invalid = renamed.clone();
    invalid.providers[0].base_url.clear();
    assert!(
        store
            .edit(
                &renamed,
                invalid,
                Some(KeyEdit::Remove {
                    provider: "stable".into()
                })
            )
            .is_err()
    );
    assert!(secrets.get("stable").unwrap().is_some());
    assert_eq!(store.load().unwrap().settings, renamed);
    let mut deleted = renamed.clone();
    deleted.providers.clear();
    let deleted = store
        .edit(
            &renamed,
            deleted,
            Some(KeyEdit::Remove {
                provider: "stable".into(),
            }),
        )
        .unwrap();
    assert!(deleted.providers.is_empty());
    assert!(secrets.get("stable").unwrap().is_none());
}

#[test]
fn diagnostic_events_are_fixed_and_the_log_can_be_removed_repeatedly() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join(LOG_FILE);
    diagnostics::clear(directory.path()).unwrap();
    let event = Event::for_outcome(&Err(TranslationError::Http {
        status: 429,
        kind: HttpFailure::RateLimit,
    }));
    diagnostics::write(directory.path(), Event::TranslationStarted).unwrap();
    diagnostics::write(directory.path(), event).unwrap();
    let data = fs::read_to_string(&path).unwrap();
    assert_eq!(data.lines().count(), 2);
    assert!(
        data.lines()
            .next()
            .unwrap()
            .ends_with(" TranslationStarted")
    );
    assert!(data.lines().last().unwrap().ends_with(" HttpFailure(429)"));
    diagnostics::clear(directory.path()).unwrap();
    diagnostics::clear(directory.path()).unwrap();
    assert!(!path.exists());
}

#[test]
#[ignore = "opens real windows in the current graphical session"]
fn manages_settings_from_the_desktop() {
    let directory = tempfile::tempdir().unwrap();
    let mut app = Command::new(env!("CARGO_BIN_EXE_ai-translator"))
        .arg("--settings-smoke-test")
        .arg(directory.path())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(15);
    let status = loop {
        if let Some(status) = app.try_wait().unwrap() {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = app.kill();
            let _ = app.wait();
            panic!("settings desktop smoke test timed out");
        }
        thread::sleep(Duration::from_millis(30));
    };
    assert!(status.success(), "{status}");
    let store = SettingsStore::new(directory.path());
    let loaded = store.load().unwrap();
    assert!(loaded.notices.is_empty());
    let settings = loaded.settings;
    assert_eq!(settings.general.shortcuts.show_window, None);
    assert_eq!(
        settings.general.shortcuts.show_settings.as_deref(),
        Some("ctrl-shift-y")
    );
    assert_eq!(settings.general.idle_seconds, 3);
    assert_eq!(settings.appearance.original.size, Some(20));
    assert_eq!(settings.appearance.translation.size, Some(23));
    assert!(!settings.general.diagnostics);
    assert!(!settings.general.launch_at_login);
    assert_eq!(settings.selected_model().unwrap().0.name, "已改名");
    assert!(settings.prompt_template.ends_with("保持术语一致。"));
}
