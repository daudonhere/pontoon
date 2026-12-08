//! Model-discovery parsers.

use serde::Deserialize;
use serde_json::Value;

use crate::error::{BridgeError, BridgeResult};
use crate::model::UpstreamModel;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelParser {
    #[default]
    TextLines,
    JsonArray,
    KiloModels,
    OpencodeModels,
}

#[derive(Clone, Debug)]
pub struct OpencodeFilter {
    pub exclude_providers: Vec<String>,
    pub free_only_providers: Vec<String>,
}

pub fn parse_models(
    kind: ModelParser,
    stdout: &str,
    provider_hint: Option<&str>,
) -> BridgeResult<Vec<UpstreamModel>> {
    match kind {
        ModelParser::TextLines => Ok(parse_text_lines(stdout, provider_hint)),
        ModelParser::JsonArray => parse_json_array(stdout, provider_hint),
        ModelParser::KiloModels => Ok(parse_kilo_models(stdout)),
        ModelParser::OpencodeModels => {
            let value: Value = serde_json::from_str(stdout).map_err(|error| {
                BridgeError::upstream(
                    "invalid_model_output",
                    format!("OpenCode model response was not JSON: {error}"),
                )
            })?;
            Ok(parse_opencode_models(
                &value,
                &OpencodeFilter {
                    exclude_providers: Vec::new(),
                    free_only_providers: Vec::new(),
                },
            ))
        }
    }
}

fn parse_text_lines(stdout: &str, provider_hint: Option<&str>) -> Vec<UpstreamModel> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in stdout.lines() {
        let line = raw.trim();
        if line.is_empty() || line.chars().any(char::is_whitespace) {
            continue;
        }
        let (provider, model) = match line.split_once('/') {
            Some((provider, rest)) if !provider.is_empty() && !rest.is_empty() => {
                (Some(provider.to_string()), rest.to_string())
            }
            _ => (provider_hint.map(str::to_string), line.to_string()),
        };
        if !seen.insert((provider.clone(), model.clone())) {
            continue;
        }
        out.push(UpstreamModel::new(provider, model.clone(), model));
    }
    out
}

fn parse_json_array(stdout: &str, provider_hint: Option<&str>) -> BridgeResult<Vec<UpstreamModel>> {
    let value: Value = serde_json::from_str(stdout).map_err(|error| {
        BridgeError::upstream(
            "invalid_model_output",
            format!("model list was not JSON: {error}"),
        )
    })?;
    let list = value
        .get("data")
        .and_then(Value::as_array)
        .or_else(|| value.as_array())
        .ok_or_else(|| {
            BridgeError::upstream(
                "invalid_model_output",
                "model list JSON had no array of models",
            )
        })?;

    let mut out = Vec::new();
    for item in list {
        if let Some(text) = item.as_str() {
            out.push(UpstreamModel::new(
                provider_hint.map(str::to_string),
                text,
                text,
            ));
            continue;
        }
        let Some(object) = item.as_object() else {
            continue;
        };
        let provider = object
            .get("provider")
            .or_else(|| object.get("providerID"))
            .or_else(|| object.get("owned_by"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| provider_hint.map(str::to_string));
        let Some(model) = object
            .get("id")
            .or_else(|| object.get("model"))
            .or_else(|| object.get("slug"))
            .and_then(Value::as_str)
        else {
            continue;
        };
        let display = object
            .get("name")
            .or_else(|| object.get("display_name"))
            .and_then(Value::as_str)
            .unwrap_or(model);
        let mut entry = UpstreamModel::new(provider, model, display);
        entry.free = object
            .get("isFree")
            .or_else(|| object.get("free"))
            .and_then(Value::as_bool);
        out.push(entry);
    }
    Ok(out)
}

/// OpenCode `/api/model` returns `{ data: [{ id, providerID, name, enabled, cost }] }`.
pub fn parse_opencode_models(value: &Value, filter: &OpencodeFilter) -> Vec<UpstreamModel> {
    let list = value
        .get("data")
        .and_then(Value::as_array)
        .cloned()
        .or_else(|| value.as_array().cloned())
        .unwrap_or_default();

    let mut out = Vec::new();
    for item in list {
        let Some(object) = item.as_object() else {
            continue;
        };
        if object.get("enabled").and_then(Value::as_bool) == Some(false) {
            continue;
        }
        let Some(id) = object.get("id").and_then(Value::as_str) else {
            continue;
        };
        let Some(provider) = object.get("providerID").and_then(Value::as_str) else {
            continue;
        };
        if filter.exclude_providers.iter().any(|p| p == provider) {
            continue;
        }
        if filter.free_only_providers.iter().any(|p| p == provider) && !is_free_opencode(object) {
            continue;
        }
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(id)
            .to_string();
        out.push(UpstreamModel::new(Some(provider.to_string()), id, name));
    }
    out
}

fn is_free_opencode(object: &serde_json::Map<String, Value>) -> bool {
    let costs: Vec<&Value> = match object.get("cost") {
        Some(Value::Array(items)) => items.iter().collect(),
        Some(value @ Value::Object(_)) => vec![value],
        _ => Vec::new(),
    };
    if costs.is_empty() {
        return false;
    }
    costs.iter().all(|cost| {
        let input = cost.get("input").and_then(Value::as_f64).unwrap_or(-1.0);
        let output = cost.get("output").and_then(Value::as_f64).unwrap_or(-1.0);
        input == 0.0 && output == 0.0
    })
}

/// Kilo prints either plain `provider/model` lines or an id line followed by a
/// pretty-printed JSON metadata object.
fn parse_kilo_models(stdout: &str) -> Vec<UpstreamModel> {
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut current: Option<String> = None;
    let mut buffer = String::new();

    fn flush(
        current: &mut Option<String>,
        buffer: &mut String,
        out: &mut Vec<UpstreamModel>,
        seen: &mut std::collections::HashSet<String>,
    ) {
        let Some(public_id) = current.take() else {
            return;
        };
        let raw = buffer.trim().to_string();
        buffer.clear();
        let meta: Option<Value> = if raw.is_empty() {
            None
        } else {
            serde_json::from_str(&raw).ok()
        };
        let provider = meta
            .as_ref()
            .and_then(|m| m.get("providerID"))
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| public_id.split_once('/').map(|(p, _)| p.to_string()));
        let display = meta
            .as_ref()
            .and_then(|m| m.get("name"))
            .and_then(Value::as_str)
            .unwrap_or(&public_id)
            .to_string();
        let mut entry = UpstreamModel::new(provider, public_id.clone(), display);
        entry.free = meta
            .as_ref()
            .and_then(|m| m.get("isFree"))
            .and_then(Value::as_bool)
            .or_else(|| is_explicit_free(&public_id).then_some(true));
        if seen.insert(public_id) {
            out.push(entry);
        }
    }

    for raw in stdout.lines() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let trimmed = line.trim();
        if current.is_none() {
            if trimmed.is_empty()
                || trimmed.starts_with('{')
                || trimmed.chars().any(char::is_whitespace)
            {
                continue;
            }
            if !trimmed.contains('/') {
                continue;
            }
            current = Some(trimmed.to_string());
            buffer.clear();
            continue;
        }
        buffer.push_str(line);
        buffer.push('\n');
        if line == "}" {
            flush(&mut current, &mut buffer, &mut out, &mut seen);
        }
    }
    flush(&mut current, &mut buffer, &mut out, &mut seen);
    out
}

pub fn is_explicit_free(public_id: &str) -> bool {
    public_id.ends_with(":free")
        || public_id == "kilo/kilo-auto/free"
        || public_id == "kilo/openrouter/free"
}
