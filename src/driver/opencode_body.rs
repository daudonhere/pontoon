//! OpenCode payload helpers and the tool deny-list.

use serde_json::Value;

use crate::driver::Usage;

pub(super) const DENY_TOOLS: &[&str] = &[
    "bash",
    "shell",
    "edit",
    "write",
    "multiedit",
    "patch",
    "apply_patch",
    "read",
    "glob",
    "grep",
    "list",
    "webfetch",
    "task",
    "skill",
    "todowrite",
    "todoread",
    "question",
    "notebookedit",
];

pub(super) fn assistant_text(message: &Value) -> String {
    message
        .get("content")
        .and_then(Value::as_array)
        .map(|parts| {
            parts
                .iter()
                .filter(|part| part.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|part| part.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default()
}

pub(super) fn usage_from(message: &Value) -> Option<Usage> {
    let tokens = message.get("tokens")?;
    let prompt = tokens.get("input").and_then(Value::as_u64).unwrap_or(0);
    let completion = tokens.get("output").and_then(Value::as_u64).unwrap_or(0);
    Some(Usage::new(prompt, completion))
}

pub(super) fn message_from_body(body: &Value) -> Option<String> {
    if let Some(message) = body.get("message").and_then(Value::as_str) {
        return Some(message.to_string());
    }
    if let Some(message) = body.get("error").and_then(Value::as_str) {
        return Some(message.to_string());
    }
    if let Some(message) = body
        .get("error")
        .and_then(|error| error.get("message"))
        .and_then(Value::as_str)
    {
        return Some(message.to_string());
    }
    if let Some(message) = body.as_str() {
        return Some(message.to_string());
    }
    None
}

pub(super) fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        text.chars().take(max).collect::<String>() + "…"
    }
}
