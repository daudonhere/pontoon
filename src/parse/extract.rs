//! Helpers for pulling text and usage out of loosely shaped JSON.

use serde_json::Value;

use crate::driver::Usage;

pub(super) fn find_text(value: &Value) -> Option<String> {
    for key in ["result", "response", "text", "delta", "content", "output"] {
        if let Some(text) = value.get(key).and_then(Value::as_str) {
            return Some(text.to_string());
        }
    }
    if let Some(message) = value.get("message") {
        if let Some(text) = message.as_str() {
            return Some(text.to_string());
        }
        if let Some(text) = message.get("content").and_then(Value::as_str) {
            return Some(text.to_string());
        }
    }
    for key in ["event", "item", "part", "data"] {
        if let Some(nested) = value.get(key)
            && let Some(text) = find_text(nested)
        {
            return Some(text);
        }
    }
    None
}

pub(super) fn usage_from(value: &Value) -> Option<Usage> {
    let usage = value
        .get("usage")
        .or_else(|| value.get("tokens"))
        .unwrap_or(value);
    let prompt = number(usage, &["input_tokens", "prompt_tokens", "input"]);
    let completion = number(usage, &["output_tokens", "completion_tokens", "output"]);
    if prompt.is_none() && completion.is_none() {
        return None;
    }
    let total = number(usage, &["total_tokens", "total"])
        .unwrap_or_else(|| prompt.unwrap_or(0) + completion.unwrap_or(0));
    Some(Usage {
        prompt_tokens: prompt.unwrap_or(0),
        completion_tokens: completion.unwrap_or(0),
        total_tokens: total,
    })
}

fn number(value: &Value, keys: &[&str]) -> Option<u64> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_u64))
}
