//! Flatten an OpenAI conversation into the single prompt a CLI can accept.

use serde::Deserialize;
use serde_json::Value;

#[derive(Clone, Debug, serde::Serialize, Deserialize)]
pub struct ChatMessage {
    pub role: String,
    #[serde(default)]
    pub content: Value,
    #[serde(default)]
    pub name: Option<String>,
}

impl ChatMessage {
    pub fn text(&self) -> String {
        content_to_text(&self.content)
    }
}

/// OpenAI content can be a string or an array of typed parts.
pub fn content_to_text(content: &Value) -> String {
    match content {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| match part {
                Value::String(text) => Some(text.clone()),
                Value::Object(object) => ["text", "input_text", "output_text"]
                    .iter()
                    .find_map(|key| object.get(*key).and_then(Value::as_str))
                    .map(str::to_string),
                _ => None,
            })
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Object(object) => object
            .get("text")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(|| content.to_string()),
        other => other.to_string(),
    }
}

fn role_label(role: &str) -> String {
    match role {
        "system" => "System".to_string(),
        "user" => "User".to_string(),
        "assistant" => "Assistant".to_string(),
        "tool" => "Tool".to_string(),
        other => other.to_string(),
    }
}

/// The bridge creates a throwaway session per request, so the whole history
/// has to travel inside the prompt.
pub fn messages_to_prompt(messages: &[ChatMessage]) -> String {
    let usable: Vec<&ChatMessage> = messages
        .iter()
        .filter(|message| !message.role.trim().is_empty())
        .collect();
    if usable.is_empty() {
        return String::new();
    }
    if usable.len() == 1 && matches!(usable[0].role.as_str(), "user" | "system") {
        return usable[0].text();
    }
    let body = usable
        .iter()
        .map(|message| format!("{}: {}", role_label(&message.role), message.text().trim()))
        .collect::<Vec<_>>()
        .join("\n\n");
    format!("{body}\n\nAssistant:")
}

pub fn new_completion_id() -> String {
    format!(
        "chatcmpl-{}",
        &uuid::Uuid::new_v4().simple().to_string()[..24]
    )
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn single_user_message_is_passed_through() {
        let messages = vec![ChatMessage {
            role: "user".into(),
            content: json!("hello"),
            name: None,
        }];
        assert_eq!(messages_to_prompt(&messages), "hello");
    }

    #[test]
    fn history_is_labelled() {
        let messages = vec![
            ChatMessage {
                role: "system".into(),
                content: json!("be brief"),
                name: None,
            },
            ChatMessage {
                role: "user".into(),
                content: json!("hi"),
                name: None,
            },
        ];
        assert_eq!(
            messages_to_prompt(&messages),
            "System: be brief\n\nUser: hi\n\nAssistant:"
        );
    }

    #[test]
    fn content_parts_are_joined() {
        let content = json!([
            {"type": "text", "text": "one"},
            {"type": "input_text", "input_text": "two"}
        ]);
        assert_eq!(content_to_text(&content), "one\ntwo");
    }
}
