//! Incremental parsers for JSON and JSONL chat output.

use std::collections::HashMap;

use serde_json::Value;

use crate::driver::{ChatResult, FinishReason, Usage};

use super::ChatParser;
use super::extract::{find_text, usage_from};
use crate::error::{BridgeError, BridgeResult};

pub struct ChatAccumulator {
    parser: ChatParser,
    text: String,
    final_text: Option<String>,
    usage: Option<Usage>,
    finish: FinishReason,
    error: Option<String>,
    parts: HashMap<String, String>,
    raw: String,
}

impl ChatAccumulator {
    pub fn new(parser: ChatParser) -> Self {
        Self {
            parser,
            text: String::new(),
            final_text: None,
            usage: None,
            finish: FinishReason::Stop,
            error: None,
            parts: HashMap::new(),
            raw: String::new(),
        }
    }

    /// Feed a raw stdout chunk (used for text and single-JSON output).
    pub fn push_chunk(&mut self, chunk: &str, emit: &mut dyn FnMut(&str)) {
        if self.parser == ChatParser::Text {
            self.text.push_str(chunk);
            emit(chunk);
        } else {
            self.raw.push_str(chunk);
        }
    }

    /// Feed one complete stdout line (used for JSONL output).
    pub fn push_line(&mut self, line: &str, emit: &mut dyn FnMut(&str)) {
        if line.trim().is_empty() {
            return;
        }
        if self.parser == ChatParser::Text {
            self.text.push_str(line);
            self.text.push('\n');
            emit(line);
            emit("\n");
            return;
        }
        if self.parser == ChatParser::JsonResult {
            self.raw.push_str(line);
            self.raw.push('\n');
            return;
        }
        let Ok(value) = serde_json::from_str::<Value>(line.trim()) else {
            return;
        };
        match self.parser {
            ChatParser::ClaudeStream => self.claude(&value, emit),
            ChatParser::GeminiStream => self.gemini(&value, emit),
            ChatParser::CodexJsonl => self.codex(&value, emit),
            ChatParser::KiloJsonl => self.kilo(&value, emit),
            ChatParser::JsonlText => self.generic(&value, emit),
            ChatParser::Text | ChatParser::JsonResult => {}
        }
    }

    pub fn finish(mut self, emit: &mut dyn FnMut(&str)) -> BridgeResult<ChatResult> {
        if self.parser == ChatParser::JsonResult {
            self.read_json_result(emit);
        }
        if let Some(final_text) = self.final_text.take() {
            if final_text.len() > self.text.len() && final_text.starts_with(&self.text) {
                emit(&final_text[self.text.len()..]);
                self.text = final_text;
            } else if self.text.is_empty() {
                emit(&final_text);
                self.text = final_text;
            }
        }
        if let Some(message) = self.error.take() {
            return Err(BridgeError::upstream("provider_error", message));
        }
        Ok(ChatResult {
            text: self.text,
            finish_reason: self.finish,
            usage: self.usage,
        })
    }

    fn emit_delta(&mut self, text: &str, emit: &mut dyn FnMut(&str)) {
        if !text.is_empty() {
            self.text.push_str(text);
            emit(text);
        }
    }

    fn emit_full(&mut self, text: &str, emit: &mut dyn FnMut(&str)) {
        if text.is_empty() || text == self.text {
            return;
        }
        if let Some(rest) = text.strip_prefix(self.text.as_str()) {
            self.emit_delta(rest, emit);
        } else {
            self.emit_delta(text, emit);
        }
    }

    fn fail(&mut self, message: impl Into<String>) {
        if self.error.is_none() {
            self.error = Some(message.into());
        }
    }

    fn claude(&mut self, value: &Value, emit: &mut dyn FnMut(&str)) {
        match value.get("type").and_then(Value::as_str) {
            Some("stream_event") => {
                let event = value.get("event").unwrap_or(value);
                if event.get("type").and_then(Value::as_str) == Some("content_block_delta") {
                    let delta = event.get("delta").unwrap_or(&Value::Null);
                    if delta.get("type").and_then(Value::as_str) == Some("text_delta")
                        && let Some(text) = delta.get("text").and_then(Value::as_str)
                    {
                        self.emit_delta(text, emit);
                    }
                }
            }
            Some("result") => {
                if value.get("is_error").and_then(Value::as_bool) == Some(true) {
                    let message = value
                        .get("result")
                        .and_then(Value::as_str)
                        .or_else(|| value.get("subtype").and_then(Value::as_str))
                        .unwrap_or("the model reported an error");
                    self.fail(message);
                } else if let Some(text) = value.get("result").and_then(Value::as_str) {
                    self.final_text = Some(text.to_string());
                }
                if let Some(usage) = usage_from(value) {
                    self.usage = Some(usage);
                }
            }
            Some("error") => {
                let message = value
                    .get("error")
                    .and_then(|error| error.get("message"))
                    .or_else(|| value.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("the model reported an error");
                self.fail(message);
            }
            _ => {}
        }
    }

    fn gemini(&mut self, value: &Value, emit: &mut dyn FnMut(&str)) {
        match value.get("type").and_then(Value::as_str) {
            Some("message") => {
                if value.get("role").and_then(Value::as_str) != Some("assistant") {
                    return;
                }
                let Some(content) = value.get("content").and_then(Value::as_str) else {
                    return;
                };
                if value.get("delta").and_then(Value::as_bool).unwrap_or(false) {
                    self.emit_delta(content, emit);
                } else {
                    self.emit_full(content, emit);
                }
            }
            Some("result") => {
                if value.get("status").and_then(Value::as_str) == Some("error") {
                    let message = value
                        .get("error")
                        .and_then(|error| {
                            error
                                .get("message")
                                .and_then(Value::as_str)
                                .or_else(|| error.as_str())
                        })
                        .unwrap_or("the model reported an error");
                    self.fail(message);
                }
                if let Some(usage) = usage_from(value.get("stats").unwrap_or(value)) {
                    self.usage = Some(usage);
                }
            }
            Some("error") => {
                if value.get("severity").and_then(Value::as_str) != Some("error") {
                    return;
                }
                let message = value
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("the model reported an error");
                self.fail(message);
            }
            _ => {}
        }
    }

    fn codex(&mut self, value: &Value, emit: &mut dyn FnMut(&str)) {
        match value.get("type").and_then(Value::as_str) {
            Some("item.completed") => {
                let item = value.get("item").unwrap_or(&Value::Null);
                if item.get("type").and_then(Value::as_str) == Some("agent_message")
                    && let Some(text) = item.get("text").and_then(Value::as_str)
                {
                    self.final_text = Some(text.to_string());
                    self.emit_full(text, emit);
                }
            }
            Some("turn.completed") => {
                if let Some(usage) = usage_from(value) {
                    self.usage = Some(usage);
                }
            }
            Some("turn.failed") | Some("error") => {
                let message = value
                    .get("error")
                    .and_then(|error| error.get("message"))
                    .or_else(|| value.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("the model reported an error");
                self.fail(message);
            }
            _ => {}
        }
    }

    fn kilo(&mut self, value: &Value, emit: &mut dyn FnMut(&str)) {
        match value.get("type").and_then(Value::as_str) {
            Some("text") => {
                let part = value.get("part").unwrap_or(&Value::Null);
                if part.get("type").and_then(Value::as_str) != Some("text") {
                    return;
                }
                let Some(piece) = part.get("text").and_then(Value::as_str) else {
                    return;
                };
                let key = part
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("part-{}", self.parts.len()));
                let previous = self.parts.get(&key).cloned().unwrap_or_default();
                if piece.len() > previous.len() && piece.starts_with(&previous) {
                    emit(&piece[previous.len()..]);
                    self.parts.insert(key, piece.to_string());
                } else if previous.is_empty() {
                    emit(piece);
                    self.parts.insert(key, piece.to_string());
                }
                self.text = self.parts.values().cloned().collect::<Vec<_>>().join("");
            }
            Some("step_finish") => {
                let part = value.get("part").unwrap_or(&Value::Null);
                if let Some(usage) = usage_from(part) {
                    self.usage = Some(usage);
                }
                if part.get("reason").and_then(Value::as_str) == Some("length") {
                    self.finish = FinishReason::Length;
                }
            }
            Some("error") => {
                let message = value
                    .get("error")
                    .and_then(|error| error.get("message").or_else(|| error.get("name")))
                    .or_else(|| value.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("the model reported an error");
                self.fail(message);
            }
            _ => {}
        }
    }

    fn generic(&mut self, value: &Value, emit: &mut dyn FnMut(&str)) {
        if value.get("type").and_then(Value::as_str) == Some("error") {
            let message = value
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("the model reported an error");
            self.fail(message);
            return;
        }
        let text = find_text(value);
        if let Some(text) = text {
            self.emit_full(&text, emit);
        }
        if let Some(usage) = usage_from(value) {
            self.usage = Some(usage);
        }
    }

    fn read_json_result(&mut self, emit: &mut dyn FnMut(&str)) {
        let raw = self.raw.trim();
        if raw.is_empty() {
            return;
        }
        let Ok(value) = serde_json::from_str::<Value>(raw) else {
            self.text = raw.to_string();
            emit(raw);
            return;
        };
        if value.get("is_error").and_then(Value::as_bool) == Some(true) {
            let message = value
                .get("error")
                .and_then(|error| error.get("message"))
                .or_else(|| value.get("result"))
                .and_then(Value::as_str)
                .unwrap_or("the model reported an error");
            self.fail(message);
            return;
        }
        if let Some(error) = value.get("error").filter(|error| !error.is_null()) {
            let message = error
                .get("message")
                .and_then(Value::as_str)
                .or_else(|| error.as_str())
                .unwrap_or("the model reported an error");
            self.fail(message);
            return;
        }
        let text = find_text(&value).or_else(|| value.as_str().map(str::to_string));
        if let Some(text) = text {
            self.text = text.clone();
            emit(&text);
        }
        if let Some(usage) = usage_from(value.get("stats").unwrap_or(&value)) {
            self.usage = Some(usage);
        }
    }
}
