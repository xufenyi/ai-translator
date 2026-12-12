mod appearance;
mod edit;
mod recovery;

pub use appearance::{Appearance, FontChoice, Material};
pub use edit::{EditError, KeyEdit};

use std::{
    collections::HashSet,
    env, io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

use crate::{
    prompt::{DEFAULT_TEMPLATE, PromptTemplate},
    storage,
};

pub const SETTINGS_FILE: &str = "settings.json";
const VERSION: u64 = 2;
const NO_ADDITION: &str = "none";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    version: u64,
    pub general: GeneralSettings,
    #[serde(default)]
    pub appearance: Appearance,
    pub providers: Vec<Provider>,
    pub prompt_template: String,
    pub target_languages: Vec<Mapping>,
    pub additions: Vec<Mapping>,
    pub selection: Selection,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct GeneralSettings {
    pub launch_at_login: bool,
    pub show_at_startup: bool,
    pub watch_clipboard: bool,
    pub pin_at_startup: bool,
    pub diagnostics: bool,
    pub auto_submit: bool,
    pub idle_seconds: u32,
    pub countdown_seconds: u32,
    pub shortcuts: Shortcuts,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Shortcuts {
    pub show_window: Option<String>,
    pub show_settings: Option<String>,
    pub translate: Option<String>,
    pub stop: Option<String>,
    pub copy_result: Option<String>,
    pub hide_window: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    Responses,
    #[default]
    ChatCompletions,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Optimization {
    #[default]
    Generic,
    OpenAi,
    AlibabaCloud,
    Zhipu,
    XiaomiMimo,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Provider {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub protocol: Protocol,
    pub optimization: Optimization,
    pub optimize: bool,
    pub models: Vec<Model>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Model {
    pub name: String,
    #[serde(default)]
    pub alias: Option<String>,
}

impl Model {
    pub fn display_name(&self) -> &str {
        self.alias.as_deref().unwrap_or(&self.name)
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Mapping {
    pub id: String,
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Selection {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub target_language: String,
    pub addition: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: VERSION,
            general: GeneralSettings {
                launch_at_login: false,
                show_at_startup: true,
                watch_clipboard: true,
                pin_at_startup: false,
                diagnostics: false,
                auto_submit: true,
                idle_seconds: 2,
                countdown_seconds: 5,
                shortcuts: Shortcuts::default(),
            },
            appearance: Appearance::default(),
            providers: vec![],
            prompt_template: DEFAULT_TEMPLATE.into(),
            target_languages: vec![
                mapping("zh-Hans", "🇨🇳 简体中文", "简体中文"),
                mapping("zh-Hant", "🇭🇰 繁體中文", "繁体中文"),
                mapping("en", "🇺🇸 English", "英语"),
                mapping("fr", "🇫🇷 Français", "法语"),
                mapping("de", "🇩🇪 Deutsch", "德语"),
            ],
            additions: vec![
                no_addition(),
                mapping("academic", "学术语言", "请使用学术语言风格。"),
                mapping("formal", "正式语气", "请使用正式语气。"),
                mapping("informal", "非正式语气", "请使用非正式语气。"),
            ],
            selection: Selection {
                provider: None,
                model: None,
                target_language: "zh-Hans".into(),
                addition: NO_ADDITION.into(),
            },
        }
    }
}

impl Default for Shortcuts {
    fn default() -> Self {
        let primary = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        let show_window = if cfg!(target_os = "macos") {
            "ctrl-shift-space"
        } else {
            "ctrl-alt-space"
        };
        Self {
            show_window: Some(show_window.into()),
            show_settings: Some(format!("{primary}-,")),
            translate: Some(format!("{primary}-enter")),
            stop: Some(format!("{primary}-shift-enter")),
            copy_result: Some(format!("{primary}-shift-c")),
            hide_window: Some("escape".into()),
        }
    }
}

impl Settings {
    pub fn selected_model(&self) -> Option<(&Provider, &Model)> {
        let provider = self
            .providers
            .iter()
            .find(|provider| Some(&provider.id) == self.selection.provider.as_ref())?;
        let model = provider
            .models
            .iter()
            .find(|model| Some(&model.name) == self.selection.model.as_ref())?;
        Some((provider, model))
    }

    pub fn selected_mappings(&self) -> Option<(&Mapping, &Mapping)> {
        let target = self
            .target_languages
            .iter()
            .find(|mapping| mapping.id == self.selection.target_language)?;
        let addition = self
            .additions
            .iter()
            .find(|mapping| mapping.id == self.selection.addition)?;
        Some((target, addition))
    }

    pub fn repair_selection(&mut self) {
        self.providers.sort_by(|left, right| {
            descending_label(&left.name, &right.name).then_with(|| left.id.cmp(&right.id))
        });
        for provider in &mut self.providers {
            provider.models.sort_by(|left, right| {
                descending_label(left.display_name(), right.display_name())
                    .then_with(|| left.name.cmp(&right.name))
            });
        }
        let provider = self
            .providers
            .iter()
            .find(|provider| Some(&provider.id) == self.selection.provider.as_ref());
        let model = provider
            .and_then(|provider| {
                provider
                    .models
                    .iter()
                    .find(|model| Some(&model.name) == self.selection.model.as_ref())
                    .or_else(|| provider.models.first())
                    .map(|model| (provider, model))
            })
            .or_else(|| {
                self.providers
                    .iter()
                    .find_map(|provider| provider.models.first().map(|model| (provider, model)))
            });
        (self.selection.provider, self.selection.model) = if let Some((provider, model)) = model {
            (Some(provider.id.clone()), Some(model.name.clone()))
        } else {
            (
                provider
                    .or_else(|| self.providers.first())
                    .map(|provider| provider.id.clone()),
                None,
            )
        };
        if !self
            .target_languages
            .iter()
            .any(|mapping| mapping.id == self.selection.target_language)
            && let Some(first) = self.target_languages.first()
        {
            self.selection.target_language.clone_from(&first.id);
        }
        if !self
            .additions
            .iter()
            .any(|mapping| mapping.id == self.selection.addition)
        {
            self.selection.addition = NO_ADDITION.into();
        }
    }

    pub fn validate(&self) -> Result<(), SettingsError> {
        check_version(self.version)?;
        if !self.appearance.valid() {
            return Err(SettingsError::InvalidField("appearance"));
        }
        if self.general.idle_seconds < 1 || self.general.countdown_seconds < 3 {
            return Err(SettingsError::InvalidField("general timers"));
        }
        if self
            .general
            .shortcuts
            .bindings()
            .flatten()
            .any(|value| !valid_shortcut(value))
        {
            return Err(SettingsError::InvalidField("shortcuts"));
        }
        if PromptTemplate::parse(&self.prompt_template).is_err() {
            return Err(SettingsError::InvalidField("prompt_template"));
        }
        let mut providers = UniqueNames::default();
        for provider in &self.providers {
            if !valid_provider(provider) || !providers.insert(&provider.id, &provider.name) {
                return Err(SettingsError::InvalidField("providers"));
            }
            let mut api_names = HashSet::new();
            for model in &provider.models {
                if !valid_model(model) || !api_names.insert(model.name.as_str()) {
                    return Err(SettingsError::InvalidField("models"));
                }
            }
        }
        if !valid_mappings(&self.target_languages, false) {
            return Err(SettingsError::InvalidField("target_languages"));
        }
        if !valid_mappings(&self.additions, true) {
            return Err(SettingsError::InvalidField("additions"));
        }
        Ok(())
    }
}

impl Shortcuts {
    fn bindings(&self) -> impl Iterator<Item = Option<&str>> {
        [
            &self.show_window,
            &self.show_settings,
            &self.translate,
            &self.stop,
            &self.copy_result,
            &self.hide_window,
        ]
        .into_iter()
        .map(Option::as_deref)
    }
}

#[derive(Debug, Error)]
pub enum SettingsError {
    #[error("找不到当前用户的配置目录")]
    DirectoryUnavailable,
    #[error("配置文件操作失败")]
    Io(#[from] io::Error),
    #[error("配置版本 {0} 需要更高版本的 AI 翻译器")]
    UnsupportedVersion(u64),
    #[error("设置项 {0} 无效")]
    InvalidField(&'static str),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RecoveryNotice {
    InvalidDocument,
    InvalidField(&'static str),
    InvalidEntry { field: &'static str, index: usize },
    SelectionRepaired,
}

#[derive(Debug)]
pub struct LoadedSettings {
    pub settings: Settings,
    pub notices: Vec<RecoveryNotice>,
}

#[derive(Clone)]
pub struct SettingsStore {
    directory: PathBuf,
}

impl SettingsStore {
    pub fn for_current_user() -> Result<Self, SettingsError> {
        let directory = if cfg!(target_os = "windows") {
            env::var_os("LOCALAPPDATA")
                .filter(|path| !path.is_empty())
                .map(|root| PathBuf::from(root).join("AITranslator"))
        } else {
            env::var_os("HOME")
                .filter(|path| !path.is_empty())
                .map(|home| {
                    let home = PathBuf::from(home);
                    if cfg!(target_os = "macos") {
                        home.join("Library")
                            .join("Application Support")
                            .join("AITranslator")
                    } else {
                        home.join(".aitranslator")
                    }
                })
        };
        directory
            .map(Self::new)
            .ok_or(SettingsError::DirectoryUnavailable)
    }

    pub fn new(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: directory.into(),
        }
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    pub fn load(&self) -> Result<LoadedSettings, SettingsError> {
        let Some(bytes) = storage::optional_read(&self.directory.join(SETTINGS_FILE))? else {
            return Ok(LoadedSettings {
                settings: Settings::default(),
                notices: vec![],
            });
        };
        if let Some(Value::Object(document)) = parse_document(&bytes) {
            return recovery::read(&document);
        }
        Ok(LoadedSettings {
            settings: Settings::default(),
            notices: vec![RecoveryNotice::InvalidDocument],
        })
    }

    pub fn save(&self, settings: &Settings) -> Result<(), SettingsError> {
        let _lock = storage::exclusive_lock(&self.directory.join("settings.lock"))?;
        self.save_locked(settings)
    }

    pub fn update(&self, change: impl FnOnce(&mut Settings)) -> Result<Settings, SettingsError> {
        let _lock = storage::exclusive_lock(&self.directory.join("settings.lock"))?;
        let mut settings = self.load()?.settings;
        change(&mut settings);
        settings.repair_selection();
        self.save_locked(&settings)?;
        Ok(settings)
    }

    fn save_locked(&self, settings: &Settings) -> Result<(), SettingsError> {
        settings.validate()?;
        let mut settings = settings.clone();
        settings.repair_selection();
        let path = self.directory.join(SETTINGS_FILE);
        if let Some(bytes) = storage::optional_read(&path)? {
            if let Some(Value::Object(document)) = parse_document(&bytes) {
                check_version(
                    document
                        .get("version")
                        .and_then(Value::as_u64)
                        .unwrap_or(VERSION),
                )?;
            } else {
                use std::io::Write;
                let mut backup = tempfile::Builder::new()
                    .prefix("settings.corrupt-")
                    .suffix(".json")
                    .tempfile_in(&self.directory)?;
                backup.write_all(&bytes)?;
                backup.as_file().sync_all()?;
                backup.keep().map_err(|error| error.error)?;
            }
        }
        let mut encoded = serde_json::to_vec_pretty(&settings).map_err(io::Error::other)?;
        encoded.push(b'\n');
        storage::write_atomic(&path, &encoded)?;
        Ok(())
    }
}

fn parse_document(bytes: &[u8]) -> Option<Value> {
    serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes)).ok()
}

fn check_version(version: u64) -> Result<(), SettingsError> {
    if version > VERSION {
        Err(SettingsError::UnsupportedVersion(version))
    } else {
        Ok(())
    }
}

fn descending_label(left: &str, right: &str) -> std::cmp::Ordering {
    right
        .to_lowercase()
        .cmp(&left.to_lowercase())
        .then_with(|| right.cmp(left))
}

fn mapping(id: &str, name: &str, value: &str) -> Mapping {
    Mapping {
        id: id.into(),
        name: name.into(),
        value: value.into(),
    }
}

fn no_addition() -> Mapping {
    mapping(NO_ADDITION, "无", "")
}

#[derive(Default)]
struct UniqueNames {
    ids: HashSet<String>,
    names: HashSet<String>,
}

impl UniqueNames {
    fn insert(&mut self, id: &str, name: &str) -> bool {
        let name = name.to_lowercase();
        if self.ids.contains(id) || self.names.contains(&name) {
            return false;
        }
        self.ids.insert(id.into());
        self.names.insert(name);
        true
    }
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

fn valid_label(text: &str) -> bool {
    !text.is_empty() && text.trim() == text && !text.chars().any(char::is_control)
}

fn valid_shortcut(value: &str) -> bool {
    valid_label(value) && !value.chars().any(char::is_whitespace)
}

fn valid_provider(provider: &Provider) -> bool {
    valid_id(&provider.id)
        && valid_label(&provider.name)
        && crate::translation::endpoint::resolve(&provider.base_url, provider.protocol).is_ok()
}

pub(crate) fn valid_model(model: &Model) -> bool {
    valid_label(&model.name)
        && !model.name.chars().any(char::is_whitespace)
        && model.alias.as_deref().is_none_or(valid_label)
}

fn valid_mapping(item: &Mapping, addition: bool) -> bool {
    if addition && item.id == NO_ADDITION {
        return item == &no_addition();
    }
    valid_id(&item.id)
        && valid_label(&item.name)
        && (!addition || item.name != "无")
        && !item.value.trim().is_empty()
}

fn valid_mappings(items: &[Mapping], addition: bool) -> bool {
    let mut names = UniqueNames::default();
    !items.is_empty()
        && (!addition || items.iter().any(|item| item.id == NO_ADDITION))
        && items.iter().all(|mapping| {
            valid_mapping(mapping, addition) && names.insert(&mapping.id, &mapping.name)
        })
}
