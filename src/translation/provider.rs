use serde_json::{Value, json};

use crate::settings::{Optimization, Protocol};

#[derive(Clone, Copy)]
pub(super) enum Parameter {
    ResponsesEffort(&'static str),
    ChatEffort(&'static str),
    EnableThinking,
    ThinkingType,
}

impl Parameter {
    pub(super) fn choose(preset: Optimization, protocol: Protocol, model: &str) -> Option<Self> {
        let model = model.to_ascii_lowercase();
        match (preset, protocol) {
            (Optimization::Generic, _) | (Optimization::Zhipu, Protocol::Responses) => None,
            (Optimization::OpenAi, protocol) => {
                let effort = openai_effort(&model)?;
                Some(match protocol {
                    Protocol::Responses => Self::ResponsesEffort(effort),
                    Protocol::ChatCompletions => Self::ChatEffort(effort),
                })
            }
            (Optimization::AlibabaCloud, Protocol::Responses) if model.starts_with("qwen") => {
                Some(Self::ResponsesEffort("none"))
            }
            (Optimization::AlibabaCloud, Protocol::ChatCompletions)
                if model.starts_with("qwen") && !family(&model, "qwen3.7-plus") =>
            {
                Some(Self::EnableThinking)
            }
            (Optimization::Zhipu, Protocol::ChatCompletions)
                if model.starts_with("glm-5.3") || model.starts_with("glm-5.4") =>
            {
                Some(Self::ChatEffort("low"))
            }
            (Optimization::Zhipu, Protocol::ChatCompletions)
                if model.starts_with("glm-4.5")
                    || model.starts_with("glm-4.6")
                    || model.starts_with("glm-4.7")
                    || family(&model, "glm-5")
                    || model.starts_with("glm-5.1")
                    || model.starts_with("glm-5.2") =>
            {
                Some(Self::ThinkingType)
            }
            (Optimization::XiaomiMimo, Protocol::Responses) if model.starts_with("mimo-") => {
                Some(Self::ResponsesEffort("none"))
            }
            (Optimization::XiaomiMimo, Protocol::ChatCompletions) if model.starts_with("mimo-") => {
                Some(Self::ThinkingType)
            }
            _ => None,
        }
    }

    pub(super) fn add_to(self, body: &mut Value) {
        match self {
            Self::ResponsesEffort(effort) => body["reasoning"] = json!({ "effort": effort }),
            Self::ChatEffort(effort) => body["reasoning_effort"] = json!(effort),
            Self::EnableThinking => body["enable_thinking"] = json!(false),
            Self::ThinkingType => body["thinking"] = json!({ "type": "disabled" }),
        }
    }

    fn field_names(self) -> &'static [&'static str] {
        match self {
            Self::ResponsesEffort(_) => &["reasoning", "reasoning.effort", "reasoning_effort"],
            Self::ChatEffort(_) => &["reasoning_effort"],
            Self::EnableThinking => &["enable_thinking"],
            Self::ThinkingType => &["thinking", "thinking.type"],
        }
    }

    pub(super) fn rejected(self, status: reqwest::StatusCode, body: &[u8]) -> bool {
        if !matches!(status.as_u16(), 400 | 422) {
            return false;
        }
        let parsed = serde_json::from_slice::<Value>(body).ok();
        let error = parsed
            .as_ref()
            .map(|json| json.get("error").unwrap_or(json));
        let code = error
            .and_then(|value| value["code"].as_str())
            .unwrap_or_default();
        let param = error
            .and_then(|value| value["param"].as_str())
            .unwrap_or_default();
        let message = error
            .and_then(|value| value["message"].as_str())
            .or_else(|| std::str::from_utf8(body).ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let named_field = self.field_names().iter().any(|field| {
            param.eq_ignore_ascii_case(field)
                || message
                    .split(|character: char| {
                        !character.is_ascii_alphanumeric() && !matches!(character, '_' | '.')
                    })
                    .any(|word| word == *field)
        });
        let rejection = matches!(
            code,
            "unsupported_parameter" | "unsupported_value" | "unknown_parameter"
        ) || [
            "not supported",
            "does not support",
            "unsupported",
            "unknown parameter",
            "unrecognized",
            "not allowed",
            "invalid value",
            "only supports",
            "restricted to",
            "不支持",
            "只支持",
            "只能",
            "不允许",
        ]
        .iter()
        .any(|hint| message.contains(hint));
        named_field && rejection
    }
}

fn family(model: &str, prefix: &str) -> bool {
    model
        .strip_prefix(prefix)
        .is_some_and(|suffix| suffix.is_empty() || suffix.starts_with('-'))
}

fn openai_effort(model: &str) -> Option<&'static str> {
    if ["gpt-5.1", "gpt-5.2"].iter().any(|prefix| {
        model.strip_prefix(prefix).is_some_and(|suffix| {
            suffix.is_empty()
                || suffix
                    .strip_prefix('-')
                    .is_some_and(|date| date.starts_with("20"))
        })
    }) {
        Some("none")
    } else if ["gpt-5", "gpt-5-mini", "gpt-5-nano", "o3", "o4-mini"]
        .iter()
        .any(|prefix| {
            model.strip_prefix(prefix).is_some_and(|suffix| {
                suffix.is_empty()
                    || suffix
                        .strip_prefix('-')
                        .is_some_and(|date| date.starts_with("20"))
            })
        })
    {
        Some("low")
    } else {
        None
    }
}
