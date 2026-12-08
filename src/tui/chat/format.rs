//! Formatting helpers for chat command output.

use serde_json::Value;

pub fn status(value: &Value, model: &str) -> String {
    let service = value.get("service").unwrap_or(&Value::Null);
    let metrics = value.get("metrics").unwrap_or(&Value::Null);
    let models = value.get("models").unwrap_or(&Value::Null);
    let number = |root: &Value, key: &str| {
        root.get(key)
            .and_then(Value::as_u64)
            .map(|value| value.to_string())
            .unwrap_or_else(|| "-".to_string())
    };
    let text = |root: &Value, key: &str| {
        root.get(key)
            .and_then(Value::as_str)
            .unwrap_or("-")
            .to_string()
    };

    let drivers = models
        .get("drivers")
        .and_then(Value::as_object)
        .map(|drivers| {
            drivers
                .iter()
                .map(|(name, count)| format!("{name}={}", count.as_u64().unwrap_or_default()))
                .collect::<Vec<_>>()
                .join("  ")
        })
        .unwrap_or_default();

    format!(
        "status\n\
         \n\
         endpoint  {}/v1\n\
         version   {}\n\
         pid       {}\n\
         uptime    {}s\n\
         model     {}\n\
         models    {}  ({drivers})\n\
         requests  {}   active {}   errors {}   avg {}ms\n\
         key       {}",
        text(service, "base_url").trim_end_matches("/v1"),
        text(service, "version"),
        number(service, "pid"),
        number(metrics, "uptime_secs"),
        if model.is_empty() { "(none)" } else { model },
        number(models, "total"),
        number(metrics, "requests"),
        number(metrics, "active"),
        number(metrics, "errors"),
        number(metrics, "average_ms"),
        value
            .get("key")
            .and_then(|key| key.get("masked"))
            .and_then(Value::as_str)
            .unwrap_or("-"),
    )
}

pub fn short(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let start: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{start}…")
}
