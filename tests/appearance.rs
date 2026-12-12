use std::fs;

use ai_translator::settings::{Appearance, Material, RecoveryNotice, SettingsStore};
use serde_json::json;

#[test]
fn loads_optional_appearance_and_recovers_each_invalid_font_setting() {
    let directory = tempfile::tempdir().unwrap();
    let store = SettingsStore::new(directory.path());
    let path = directory.path().join("settings.json");
    let document = json!({
        "version": 2,
        "appearance": {
            "material": "solid",
            "interface": { "family": "Example Sans", "size": 42 },
            "original": { "family": " Invalid Family ", "size": 21 },
            "translation": { "size": 23 }
        }
    });
    fs::write(&path, document.to_string()).unwrap();
    let recovered = store.load().unwrap();
    let appearance = &recovered.settings.appearance;
    assert_eq!(appearance.material, Material::Solid);
    assert_eq!(appearance.interface.family.as_deref(), Some("Example Sans"));
    assert_eq!(appearance.interface.size, None);
    assert_eq!(appearance.original.family, None);
    assert_eq!(appearance.original.size, Some(21));
    assert_eq!(appearance.translation.size, Some(23));
    assert!(
        recovered
            .notices
            .contains(&RecoveryNotice::InvalidField("font size"))
    );
    assert!(
        recovered
            .notices
            .contains(&RecoveryNotice::InvalidField("font family"))
    );

    store.save(&recovered.settings).unwrap();
    let saved = store.load().unwrap();
    assert!(saved.notices.is_empty());
    assert_eq!(saved.settings.appearance, *appearance);
    fs::write(path, r#"{"version":2}"#).unwrap();
    assert_eq!(
        store.load().unwrap().settings.appearance,
        Appearance::default()
    );
}
