use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use super::*;

type Object = Map<String, Value>;

pub(super) fn read(document: &Object) -> Result<LoadedSettings, SettingsError> {
    let mut result = Settings::default();
    let mut notices = Vec::new();
    let version: u64 = field(document, "version", 1, &mut notices);
    check_version(version)?;

    if let Some(general) = object_field(document, "general", &mut notices) {
        result.general = read_general(general, result.general, &mut notices);
    }
    if let Some(appearance) = object_field(document, "appearance", &mut notices) {
        result.appearance = Appearance {
            material: field(appearance, "material", Material::default(), &mut notices),
            interface: read_font(appearance, "interface", &mut notices),
            original: read_font(appearance, "original", &mut notices),
            translation: read_font(appearance, "translation", &mut notices),
        };
    }
    let template: String = field(
        document,
        "prompt_template",
        result.prompt_template.clone(),
        &mut notices,
    );
    if PromptTemplate::parse(&template).is_ok() {
        result.prompt_template = template;
    } else {
        notices.push(RecoveryNotice::InvalidField("prompt_template"));
    }
    result.providers =
        read_list(document, "providers", &mut notices, read_providers).unwrap_or_default();
    if let Some(languages) = read_list(
        document,
        "target_languages",
        &mut notices,
        |items, notices| read_mappings(items, "target_languages", false, notices),
    ) {
        if languages.is_empty() {
            notices.push(RecoveryNotice::InvalidField("target_languages"));
        } else {
            result.target_languages = languages;
        }
    }
    if let Some(mut additions) = read_list(document, "additions", &mut notices, |items, notices| {
        read_mappings(items, "additions", true, notices)
    }) {
        if !additions.iter().any(|item| item.id == NO_ADDITION) {
            additions.insert(0, no_addition());
            notices.push(RecoveryNotice::InvalidField("additions"));
        }
        result.additions = additions;
    }
    if let Some(selection) = object_field(document, "selection", &mut notices) {
        result.selection = Selection {
            provider: field(selection, "provider", None, &mut notices),
            model: field(selection, "model", None, &mut notices),
            target_language: field(
                selection,
                "target_language",
                result.selection.target_language,
                &mut notices,
            ),
            addition: field(
                selection,
                "addition",
                result.selection.addition,
                &mut notices,
            ),
        };
    }
    if version < VERSION
        && let Some(name) = legacy_model_name(document, &result)
    {
        result.selection.model = Some(name);
    }
    let selection = result.selection.clone();
    result.repair_selection();
    if result.selection != selection {
        notices.push(RecoveryNotice::SelectionRepaired);
    }
    Ok(LoadedSettings {
        settings: result,
        notices,
    })
}

fn legacy_model_name(document: &Object, settings: &Settings) -> Option<String> {
    let provider_id = settings.selection.provider.as_deref()?;
    let model_id = settings.selection.model.as_deref()?;
    let provider = settings
        .providers
        .iter()
        .find(|item| item.id == provider_id)?;
    let raw_provider = document
        .get("providers")?
        .as_array()?
        .iter()
        .filter_map(Value::as_object)
        .find(|item| required_string(item, "id").as_deref() == Some(provider_id))?;
    raw_provider
        .get("models")?
        .as_array()?
        .iter()
        .filter_map(Value::as_object)
        .filter(|item| required_string(item, "id").as_deref() == Some(model_id))
        .filter_map(|item| required_string(item, "name"))
        .find(|name| provider.models.iter().any(|item| &item.name == name))
}

fn field<T: DeserializeOwned>(
    object: &Object,
    key: &'static str,
    default: T,
    notices: &mut Vec<RecoveryNotice>,
) -> T {
    let Some(value) = object.get(key) else {
        return default;
    };
    serde_json::from_value(value.clone()).unwrap_or_else(|_| {
        notices.push(RecoveryNotice::InvalidField(key));
        default
    })
}

fn read_font(
    appearance: &Object,
    key: &'static str,
    notices: &mut Vec<RecoveryNotice>,
) -> FontChoice {
    let Some(font) = object_field(appearance, key, notices) else {
        return FontChoice::default();
    };
    let mut choice = FontChoice {
        family: field(font, "family", None, notices),
        size: field(font, "size", None, notices),
    };
    if !choice.valid_family() {
        notices.push(RecoveryNotice::InvalidField("font family"));
        choice.family = None;
    }
    if !choice.valid_size() {
        notices.push(RecoveryNotice::InvalidField("font size"));
        choice.size = None;
    }
    choice
}

fn object_field<'a>(
    document: &'a Object,
    key: &'static str,
    notices: &mut Vec<RecoveryNotice>,
) -> Option<&'a Object> {
    let value = document.get(key)?;
    if let Some(object) = value.as_object() {
        Some(object)
    } else {
        notices.push(RecoveryNotice::InvalidField(key));
        None
    }
}

fn read_list<T>(
    document: &Object,
    key: &'static str,
    notices: &mut Vec<RecoveryNotice>,
    convert: impl FnOnce(&[Value], &mut Vec<RecoveryNotice>) -> Vec<T>,
) -> Option<Vec<T>> {
    let value = document.get(key)?;
    if let Some(items) = value.as_array() {
        Some(convert(items, notices))
    } else {
        notices.push(RecoveryNotice::InvalidField(key));
        None
    }
}

fn read_general(
    object: &Object,
    default: GeneralSettings,
    notices: &mut Vec<RecoveryNotice>,
) -> GeneralSettings {
    fn seconds(
        object: &Object,
        key: &'static str,
        default: u32,
        min: u32,
        notices: &mut Vec<RecoveryNotice>,
    ) -> u32 {
        let value = field(object, key, default, notices);
        if value >= min {
            value
        } else {
            notices.push(RecoveryNotice::InvalidField(key));
            default
        }
    }

    let shortcuts = match object_field(object, "shortcuts", notices) {
        Some(shortcuts) => read_shortcuts(shortcuts, default.shortcuts, notices),
        None => default.shortcuts,
    };
    GeneralSettings {
        launch_at_login: field(object, "launch_at_login", default.launch_at_login, notices),
        show_at_startup: field(object, "show_at_startup", default.show_at_startup, notices),
        watch_clipboard: field(object, "watch_clipboard", default.watch_clipboard, notices),
        pin_at_startup: field(object, "pin_at_startup", default.pin_at_startup, notices),
        diagnostics: field(object, "diagnostics", default.diagnostics, notices),
        auto_submit: field(object, "auto_submit", default.auto_submit, notices),
        idle_seconds: seconds(object, "idle_seconds", default.idle_seconds, 1, notices),
        countdown_seconds: seconds(
            object,
            "countdown_seconds",
            default.countdown_seconds,
            3,
            notices,
        ),
        shortcuts,
    }
}

fn read_shortcuts(
    object: &Object,
    default: Shortcuts,
    notices: &mut Vec<RecoveryNotice>,
) -> Shortcuts {
    let mut read = |key, default: Option<String>| {
        let value: Option<String> = field(object, key, default.clone(), notices);
        if value.as_deref().is_none_or(valid_shortcut) {
            value
        } else {
            notices.push(RecoveryNotice::InvalidField(key));
            default
        }
    };
    Shortcuts {
        show_window: read("show_window", default.show_window),
        show_settings: read("show_settings", default.show_settings),
        translate: read("translate", default.translate),
        stop: read("stop", default.stop),
        copy_result: read("copy_result", default.copy_result),
        hide_window: read("hide_window", default.hide_window),
    }
}

fn read_providers(items: &[Value], notices: &mut Vec<RecoveryNotice>) -> Vec<Provider> {
    let mut names = UniqueNames::default();
    items
        .iter()
        .enumerate()
        .filter_map(|(index, value)| {
            let provider = value.as_object().and_then(|object| {
                let mut provider = Provider {
                    id: required_string(object, "id")?,
                    name: required_string(object, "name")?,
                    base_url: required_string(object, "base_url")?,
                    protocol: field(object, "protocol", Protocol::default(), notices),
                    optimization: field(object, "optimization", Optimization::default(), notices),
                    optimize: field(object, "optimize", false, notices),
                    models: vec![],
                };
                if !valid_provider(&provider) || !names.insert(&provider.id, &provider.name) {
                    return None;
                }
                provider.models =
                    read_list(object, "models", notices, read_models).unwrap_or_default();
                Some(provider)
            });
            if provider.is_none() {
                notices.push(RecoveryNotice::InvalidEntry {
                    field: "providers",
                    index,
                });
            }
            provider
        })
        .collect()
}

fn read_models(items: &[Value], notices: &mut Vec<RecoveryNotice>) -> Vec<Model> {
    let mut api_names = HashSet::new();
    items
        .iter()
        .enumerate()
        .filter_map(|(index, value)| {
            let result = value.as_object().and_then(|object| {
                let alias: Option<String> = field(object, "alias", None, notices);
                let model = Model {
                    name: required_string(object, "name")?,
                    alias: alias
                        .map(|alias| alias.trim().to_owned())
                        .filter(|alias| !alias.is_empty()),
                };
                if !valid_model(&model) || !api_names.insert(model.name.clone()) {
                    return None;
                }
                Some(model)
            });
            if result.is_none() {
                notices.push(RecoveryNotice::InvalidEntry {
                    field: "models",
                    index,
                });
            }
            result
        })
        .collect()
}

fn read_mappings(
    items: &[Value],
    field: &'static str,
    addition: bool,
    notices: &mut Vec<RecoveryNotice>,
) -> Vec<Mapping> {
    let mut names = UniqueNames::default();
    items
        .iter()
        .enumerate()
        .filter_map(|(index, value)| {
            let mapping: Option<Mapping> =
                serde_json::from_value(value.clone())
                    .ok()
                    .filter(|mapping: &Mapping| {
                        valid_mapping(mapping, addition) && names.insert(&mapping.id, &mapping.name)
                    });
            if mapping.is_none() {
                notices.push(RecoveryNotice::InvalidEntry { field, index });
            }
            mapping
        })
        .collect()
}

fn required_string(object: &Object, key: &str) -> Option<String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(|text| text.trim().to_owned())
}
