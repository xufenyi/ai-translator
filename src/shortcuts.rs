use std::rc::Rc;

use ai_translator::settings::Shortcuts;
use global_hotkey::hotkey::HotKey;
use gpui::{Action, App, KeyBinding, KeyBindingContextPredicate, Keystroke, OperatingSystem};

use crate::{CopyResult, HideWindow, KEY_CONTEXT, OpenSettings, StopTranslation, Translate};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    ShowWindow,
    Settings,
    Translate,
    Stop,
    Copy,
    Hide,
}

impl Kind {
    pub(crate) const ALL: [Self; 6] = [
        Self::ShowWindow,
        Self::Settings,
        Self::Translate,
        Self::Stop,
        Self::Copy,
        Self::Hide,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::ShowWindow => "全局呼出",
            Self::Settings => "打开设置",
            Self::Translate => "提交翻译",
            Self::Stop => "停止翻译",
            Self::Copy => "复制译文",
            Self::Hide => "隐藏窗口",
        }
    }

    pub(crate) fn get(self, shortcuts: &Shortcuts) -> Option<&str> {
        match self {
            Self::ShowWindow => &shortcuts.show_window,
            Self::Settings => &shortcuts.show_settings,
            Self::Translate => &shortcuts.translate,
            Self::Stop => &shortcuts.stop,
            Self::Copy => &shortcuts.copy_result,
            Self::Hide => &shortcuts.hide_window,
        }
        .as_deref()
    }

    pub(crate) fn set(self, shortcuts: &mut Shortcuts, value: Option<String>) {
        *match self {
            Self::ShowWindow => &mut shortcuts.show_window,
            Self::Settings => &mut shortcuts.show_settings,
            Self::Translate => &mut shortcuts.translate,
            Self::Stop => &mut shortcuts.stop,
            Self::Copy => &mut shortcuts.copy_result,
            Self::Hide => &mut shortcuts.hide_window,
        } = value;
    }

    fn action(self) -> Option<Box<dyn Action>> {
        Some(match self {
            Self::ShowWindow => return None,
            Self::Settings => OpenSettings.boxed_clone(),
            Self::Translate => Translate.boxed_clone(),
            Self::Stop => StopTranslation.boxed_clone(),
            Self::Copy => CopyResult.boxed_clone(),
            Self::Hide => HideWindow.boxed_clone(),
        })
    }
}

pub(crate) fn validate(
    kind: Kind,
    value: &str,
    shortcuts: &Shortcuts,
    os: OperatingSystem,
) -> Result<(), String> {
    let key = Keystroke::parse_with_os(value, os).map_err(|_| "无法识别这个快捷键")?;
    let modifiers = key.modifiers;
    let function_key = key
        .key
        .strip_prefix('f')
        .and_then(|key| key.parse::<u8>().ok())
        .is_some_and(|number| (1..=24).contains(&number));
    if key.is_modifier_key()
        || !(modifiers.control
            || modifiers.alt
            || modifiers.platform
            || function_key
            || kind == Kind::Hide && key.key == "escape")
    {
        return Err("请使用 Ctrl、Alt 或系统键组合，或使用功能键".into());
    }
    if kind == Kind::ShowWindow && native(value, os).is_none() {
        return Err("系统全局热键无法使用这个组合".into());
    }
    for other in Kind::ALL {
        if other != kind
            && let Some(bound) = other.get(shortcuts)
            && let Ok(bound) = Keystroke::parse_with_os(bound, os)
            && bound.key == key.key
            && bound.modifiers == key.modifiers
        {
            return Err(format!("与「{}」重复", other.label()));
        }
    }
    Ok(())
}

pub(crate) fn native(value: &str, os: OperatingSystem) -> Option<HotKey> {
    let key = Keystroke::parse_with_os(value, os).ok()?;
    if key.modifiers.function {
        return None;
    }
    let mut parts = modifier_names(&key);
    parts.push(match key.key.as_str() {
        "-" => "Minus",
        "+" => "Equal",
        key => key,
    });
    parts.join("+").parse().ok()
}

fn modifier_names(key: &Keystroke) -> Vec<&'static str> {
    [
        ("CTRL", key.modifiers.control),
        ("ALT", key.modifiers.alt),
        ("SHIFT", key.modifiers.shift),
        ("SUPER", key.modifiers.platform),
    ]
    .into_iter()
    .filter_map(|(name, set)| set.then_some(name))
    .collect()
}

pub(crate) fn rebind(shortcuts: &Shortcuts, cx: &mut App) -> bool {
    let actions: Vec<_> = Kind::ALL.iter().filter_map(|kind| kind.action()).collect();
    let previous: Vec<_> = cx
        .key_bindings()
        .borrow()
        .bindings()
        .filter(|binding| {
            !actions
                .iter()
                .any(|action| action.name() == binding.action().name())
        })
        .cloned()
        .collect();
    let os = cx.platform_info().os;
    let root = Rc::new(KeyBindingContextPredicate::parse(KEY_CONTEXT).expect("translator context"));
    let editor = Rc::new(
        KeyBindingContextPredicate::parse("Translator > Input").expect("translator editor context"),
    );
    let mut bindings = previous;
    let mut valid = true;
    for kind in Kind::ALL {
        let (Some(key), Some(action)) = (kind.get(shortcuts), kind.action()) else {
            continue;
        };
        if validate(kind, key, shortcuts, os).is_err() {
            valid = false;
            continue;
        }
        for context in
            std::iter::once(root.clone()).chain((kind != Kind::Hide).then(|| editor.clone()))
        {
            match KeyBinding::load(key, action.boxed_clone(), Some(context), false, None, cx) {
                Ok(binding) => bindings.push(binding),
                Err(_) => valid = false,
            }
        }
    }
    cx.clear_key_bindings();
    cx.bind_keys(bindings);
    valid
}

pub(crate) fn bind_editor_navigation(cx: &mut App) {
    let mut bindings = Vec::new();
    for scope in ["Translator > Input", "TranslatorPreferences > Input"] {
        let context = Rc::new(KeyBindingContextPredicate::parse(scope).expect("editor context"));
        // The text component binds Tab to indentation. Use the root actions for
        // these plain-language editors so an open dialog still traps focus.
        for (keys, name) in [("tab", "root::Tab"), ("shift-tab", "root::TabPrev")] {
            let action = cx
                .build_action(name, None)
                .expect("GPUI root navigation action");
            let binding = KeyBinding::load(keys, action, Some(context.clone()), false, None, cx)
                .expect("editor navigation keystroke");
            bindings.push(binding);
        }
    }
    cx.bind_keys(bindings);
}
