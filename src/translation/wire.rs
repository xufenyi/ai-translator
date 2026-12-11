use std::ops::ControlFlow;

use serde_json::Value;

use super::TranslationError;

const MAX_EVENT: usize = 1024 * 1024;
const MAX_JSON: usize = 10 * MAX_EVENT;

pub(super) enum Frame {
    Event { name: Option<String>, value: Value },
    Plain(Value),
    Done,
}

#[derive(Default)]
enum Mode {
    #[default]
    Unknown,
    Sse,
    JsonLines,
    Json,
}

#[derive(Default)]
pub(super) struct Decoder {
    mode: Mode,
    line: Vec<u8>,
    skip_lf: bool,
    started: bool,
    event_name: Option<String>,
    event: String,
    json: Vec<u8>,
}

type Step<T> = Result<ControlFlow<T>, TranslationError>;

impl Decoder {
    pub(super) fn push<T>(
        &mut self,
        bytes: &[u8],
        handle: &mut impl FnMut(Frame) -> Step<T>,
    ) -> Step<T> {
        for &byte in bytes {
            if self.skip_lf {
                self.skip_lf = false;
                if byte == b'\n' {
                    continue;
                }
            }
            if matches!(byte, b'\n' | b'\r') {
                self.skip_lf = byte == b'\r';
                if let ControlFlow::Break(value) = self.flush_line(handle)? {
                    return Ok(ControlFlow::Break(value));
                }
            } else {
                let limit = if matches!(self.mode, Mode::Sse | Mode::JsonLines) {
                    MAX_EVENT
                } else {
                    MAX_JSON
                };
                if self.line.len() == limit {
                    return Err(TranslationError::ResponseLimit);
                }
                self.line.push(byte);
            }
        }
        Ok(ControlFlow::Continue(()))
    }

    pub(super) fn finish<T>(&mut self, handle: &mut impl FnMut(Frame) -> Step<T>) -> Step<T> {
        if !self.line.is_empty()
            && let ControlFlow::Break(value) = self.flush_line(handle)?
        {
            return Ok(ControlFlow::Break(value));
        }
        match self.mode {
            Mode::Json => handle(Frame::Plain(decode_json(&self.json)?)),
            Mode::Sse if !self.event.is_empty() => self.flush_event(handle),
            _ => Ok(ControlFlow::Continue(())),
        }
    }

    fn flush_line<T>(&mut self, handle: &mut impl FnMut(Frame) -> Step<T>) -> Step<T> {
        let line = std::mem::take(&mut self.line);
        let mut bytes = line.as_slice();
        if !self.started {
            self.started = true;
            bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
        }
        let text = std::str::from_utf8(bytes).map_err(|_| TranslationError::MalformedResponse)?;
        let trimmed = text.trim_ascii();
        if matches!(self.mode, Mode::Unknown) {
            if trimmed.is_empty() {
                return Ok(ControlFlow::Continue(()));
            }
            // Several compatible endpoints return valid SSE with incorrect Content-Type.
            if is_sse_field(trimmed) {
                self.mode = Mode::Sse;
            } else if trimmed == "[DONE]" {
                self.mode = Mode::JsonLines;
            } else if let Ok(value) = serde_json::from_str::<Value>(trimmed)
                && is_stream_event(&value)
            {
                self.mode = Mode::JsonLines;
                return handle(Frame::Event { name: None, value });
            } else {
                self.mode = Mode::Json;
            }
        }
        match self.mode {
            Mode::Json => {
                if self.json.len() + bytes.len() + 1 > MAX_JSON {
                    return Err(TranslationError::ResponseLimit);
                }
                self.json.extend_from_slice(bytes);
                self.json.push(b'\n');
                Ok(ControlFlow::Continue(()))
            }
            Mode::JsonLines => match trimmed {
                "" => Ok(ControlFlow::Continue(())),
                "[DONE]" => handle(Frame::Done),
                _ => handle(Frame::Event {
                    name: None,
                    value: decode_json(bytes)?,
                }),
            },
            Mode::Sse => self.sse_line(text.trim_ascii_start(), handle),
            Mode::Unknown => Ok(ControlFlow::Continue(())),
        }
    }

    fn sse_line<T>(&mut self, line: &str, handle: &mut impl FnMut(Frame) -> Step<T>) -> Step<T> {
        if line.is_empty() {
            return self.flush_event(handle);
        }
        if line.starts_with(':') {
            return Ok(ControlFlow::Continue(()));
        }
        if let Some(name) = line.strip_prefix("event:") {
            self.event_name = Some(name.trim_ascii().to_owned());
            return Ok(ControlFlow::Continue(()));
        }
        let data = line
            .strip_prefix("data:")
            .map(|data| data.strip_prefix(' ').unwrap_or(data))
            .or_else(|| (line.starts_with('{') || line == "[DONE]").then_some(line));
        let Some(data) = data else {
            return Ok(ControlFlow::Continue(()));
        };
        if self.event.len() + data.len() + 1 > MAX_EVENT {
            return Err(TranslationError::ResponseLimit);
        }
        if !self.event.is_empty() {
            self.event.push('\n');
        }
        self.event.push_str(data);

        // Compatible services sometimes omit the blank line between JSON events.
        // A complete object is ready to publish. Partial JSON waits for more data.
        if self.event.trim_ascii() == "[DONE]" {
            return self.flush_event(handle);
        }
        if let Ok(value) = serde_json::from_str(&self.event) {
            self.event.clear();
            return handle(Frame::Event {
                name: self.event_name.take(),
                value,
            });
        }
        Ok(ControlFlow::Continue(()))
    }

    fn flush_event<T>(&mut self, handle: &mut impl FnMut(Frame) -> Step<T>) -> Step<T> {
        let name = self.event_name.take();
        let data = std::mem::take(&mut self.event);
        match data.trim_ascii() {
            "" => Ok(ControlFlow::Continue(())),
            "[DONE]" => handle(Frame::Done),
            _ => handle(Frame::Event {
                name,
                value: decode_json(data.as_bytes())?,
            }),
        }
    }
}

fn is_sse_field(line: &str) -> bool {
    [":", "data:", "event:", "id:", "retry:"]
        .iter()
        .any(|prefix| line.starts_with(prefix))
}

fn is_stream_event(value: &Value) -> bool {
    value["type"]
        .as_str()
        .is_some_and(|name| name.starts_with("response.") || name == "error")
        || value["object"]
            .as_str()
            .is_some_and(|name| name.ends_with(".chunk"))
        || value["choices"]
            .as_array()
            .is_some_and(|choices| choices.iter().any(|choice| choice.get("delta").is_some()))
}

fn decode_json(bytes: &[u8]) -> Result<Value, TranslationError> {
    serde_json::from_slice(bytes).map_err(|_| TranslationError::MalformedResponse)
}
