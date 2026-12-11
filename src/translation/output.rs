use std::ops::ControlFlow;

use serde_json::Value;

use crate::settings::Protocol;

use super::{Finish, IncompleteReason, TranslationError, wire::Frame};

pub(super) struct Output {
    protocol: Protocol,
    emitted: bool,
    has_text: bool,
    refused: bool,
}

type Step = Result<ControlFlow<Finish>, TranslationError>;

impl Output {
    pub(super) fn new(protocol: Protocol) -> Self {
        Self {
            protocol,
            emitted: false,
            has_text: false,
            refused: false,
        }
    }

    pub(super) fn has_text(&self) -> bool {
        self.has_text
    }

    pub(super) fn handle(&mut self, frame: Frame, emit: &mut impl FnMut(&str)) -> Step {
        match frame {
            Frame::Done if self.protocol == Protocol::ChatCompletions => self.complete(),
            Frame::Done => Ok(ControlFlow::Break(Finish::Incomplete(
                IncompleteReason::EndWithoutCompletion,
            ))),
            Frame::Plain(value) => {
                ensure_success(&value)?;
                match self.protocol {
                    Protocol::Responses => self.responses_terminal(&value, emit),
                    Protocol::ChatCompletions => self.chat(&value, true, emit),
                }
            }
            Frame::Event { name, value } => {
                ensure_success(&value)?;
                let kind = value["type"]
                    .as_str()
                    .or(name.as_deref())
                    .unwrap_or_default();
                if kind == "error" {
                    return Err(TranslationError::Service);
                }
                match self.protocol {
                    Protocol::Responses => self.responses_event(kind, &value, emit),
                    Protocol::ChatCompletions => self.chat(&value, false, emit),
                }
            }
        }
    }

    fn publish(&mut self, text: &str, emit: &mut impl FnMut(&str)) {
        if !text.is_empty() {
            self.emitted = true;
            self.has_text |= !text.trim().is_empty();
            emit(text);
        }
    }

    fn complete(&self) -> Step {
        if self.refused {
            Ok(ControlFlow::Break(Finish::Incomplete(
                IncompleteReason::ContentFiltered,
            )))
        } else if self.has_text {
            Ok(ControlFlow::Break(Finish::Completed))
        } else {
            Err(TranslationError::EmptyResponse)
        }
    }

    fn responses_event(&mut self, kind: &str, value: &Value, emit: &mut impl FnMut(&str)) -> Step {
        match kind {
            "response.output_text.delta" => {
                let delta = value["delta"]
                    .as_str()
                    .ok_or(TranslationError::MalformedResponse)?;
                self.publish(delta, emit);
            }
            "response.refusal.delta" | "response.refusal.done" => self.refused = true,
            "response.failed" => return Err(TranslationError::Service),
            "response.incomplete" => {
                let response = value.get("response").unwrap_or(value);
                self.responses_final_text(response, emit);
                return incomplete(responses_reason(response));
            }
            "response.completed" => {
                return self.responses_terminal(value.get("response").unwrap_or(value), emit);
            }
            _ => {}
        }
        Ok(ControlFlow::Continue(()))
    }

    fn responses_terminal(&mut self, value: &Value, emit: &mut impl FnMut(&str)) -> Step {
        ensure_success(value)?;
        self.responses_final_text(value, emit);
        match value["status"].as_str() {
            Some("failed") => Err(TranslationError::Service),
            Some("incomplete") => incomplete(responses_reason(value)),
            Some("completed") | None => self.complete(),
            _ => incomplete(IncompleteReason::EndWithoutCompletion),
        }
    }

    fn responses_final_text(&mut self, value: &Value, emit: &mut impl FnMut(&str)) {
        // Some compatible servers send just a completed event containing the entire
        // response. A full response must never repeat text already sent as deltas.
        if self.emitted {
            return;
        }
        if let Some(text) = value["output_text"]
            .as_str()
            .filter(|text| !text.is_empty())
        {
            self.publish(text, emit);
            return;
        }
        if let Some(items) = value["output"].as_array() {
            for item in items
                .iter()
                .filter(|item| item["type"].as_str().is_none_or(|kind| kind == "message"))
            {
                self.publish_content(&item["content"], emit);
            }
        }
    }

    fn chat(&mut self, value: &Value, plain: bool, emit: &mut impl FnMut(&str)) -> Step {
        let choices = match value["choices"].as_array() {
            Some(choices) => choices,
            None if !plain => return Ok(ControlFlow::Continue(())),
            None => return Err(TranslationError::MalformedResponse),
        };
        let choice = choices
            .iter()
            .find(|choice| choice["index"].as_u64() == Some(0))
            .or_else(|| {
                choices
                    .first()
                    .filter(|choice| choice.get("index").is_none())
            });
        let Some(choice) = choice else {
            return if plain {
                self.complete()
            } else {
                Ok(ControlFlow::Continue(()))
            };
        };
        let content = &choice[if plain { "message" } else { "delta" }];
        if content["refusal"]
            .as_str()
            .is_some_and(|text| !text.is_empty())
        {
            self.refused = true;
        }
        self.publish_content(&content["content"], emit);
        match choice["finish_reason"].as_str() {
            Some("stop") => self.complete(),
            Some("length") => incomplete(IncompleteReason::OutputLimit),
            Some("content_filter") => incomplete(IncompleteReason::ContentFiltered),
            Some(_) => incomplete(IncompleteReason::Other),
            None if plain => self.complete(),
            None => Ok(ControlFlow::Continue(())),
        }
    }

    fn publish_content(&mut self, content: &Value, emit: &mut impl FnMut(&str)) {
        if let Some(text) = content.as_str() {
            self.publish(text, emit);
        } else if let Some(parts) = content.as_array() {
            for part in parts {
                match part["type"].as_str() {
                    Some("refusal") => self.refused = true,
                    Some("text" | "output_text") | None => {
                        if let Some(text) = part["text"].as_str() {
                            self.publish(text, emit);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

fn ensure_success(value: &Value) -> Result<(), TranslationError> {
    if !value.is_object() {
        Err(TranslationError::MalformedResponse)
    } else if value.get("error").is_some_and(|error| !error.is_null())
        || (value.get("code").is_some() && value["message"].is_string())
    {
        Err(TranslationError::Service)
    } else {
        Ok(())
    }
}

fn responses_reason(value: &Value) -> IncompleteReason {
    match value["incomplete_details"]["reason"].as_str() {
        Some("max_output_tokens") => IncompleteReason::OutputLimit,
        Some("content_filter") => IncompleteReason::ContentFiltered,
        _ => IncompleteReason::Other,
    }
}

fn incomplete(reason: IncompleteReason) -> Step {
    Ok(ControlFlow::Break(Finish::Incomplete(reason)))
}
