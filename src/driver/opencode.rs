//! OpenCode driver: talks to the local `opencode serve` HTTP API.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use reqwest::{Client, Method};
use serde_json::{Value, json};

use super::opencode_body::{DENY_TOOLS, assistant_text, message_from_body, truncate, usage_from};
use super::{ChatRequest, ChatResult, Driver, FinishReason};
use crate::catalog::{Capability, DriverKind};
use crate::config::{Config, OpencodeConfig};
use crate::detect::ToolRuntime;
use crate::error::{BridgeError, BridgeResult};
use crate::model::{Target, UpstreamModel};
use crate::parse::{OpencodeFilter, parse_opencode_models};

pub struct OpencodeDriver {
    id: String,
    name: String,
    client: Client,
    settings: OpencodeConfig,
    cache: Mutex<Option<(Instant, String, String)>>,
}

impl OpencodeDriver {
    pub fn new(runtime: &ToolRuntime, config: &Config) -> Option<Self> {
        if runtime.def.capability != Capability::Drive
            || runtime.def.driver != DriverKind::Opencode
            || runtime.bin.is_none()
        {
            return None;
        }
        Some(Self {
            id: runtime.def.id.clone(),
            name: runtime.def.name.clone(),
            client: Client::builder()
                .user_agent(crate::USER_AGENT)
                .build()
                .ok()?,
            settings: config.opencode.clone(),
            cache: Mutex::new(None),
        })
    }

    async fn connection(&self) -> BridgeResult<(String, String)> {
        if let (Some(url), Some(password)) = (&self.settings.url, &self.settings.password) {
            return Ok((url.trim_end_matches('/').to_string(), password.clone()));
        }
        if let Ok(cache) = self.cache.lock()
            && let Some((at, url, password)) = cache.as_ref()
            && at.elapsed() < Duration::from_secs(5)
        {
            return Ok((url.clone(), password.clone()));
        }
        let path = &self.settings.service_file;
        let text = std::fs::read_to_string(path).map_err(|error| {
            BridgeError::unavailable(
                "opencode_unavailable",
                format!(
                    "OpenCode service is not reachable. Start `opencode serve` or set OPENCODE_URL/OPENCODE_PASSWORD ({}: {error})",
                    path.display()
                ),
            )
        })?;
        let value: Value = serde_json::from_str(&text).map_err(|error| {
            BridgeError::unavailable(
                "opencode_unavailable",
                format!("{} is not valid JSON: {error}", path.display()),
            )
        })?;
        let url = value.get("url").and_then(Value::as_str).ok_or_else(|| {
            BridgeError::unavailable("opencode_unavailable", "service.json has no url")
        })?;
        let password = value
            .get("password")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                BridgeError::unavailable("opencode_unavailable", "service.json has no password")
            })?;
        let url = url.trim_end_matches('/').to_string();
        if let Ok(mut cache) = self.cache.lock() {
            *cache = Some((Instant::now(), url.clone(), password.to_string()));
        }
        Ok((url, password.to_string()))
    }

    async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        timeout: Duration,
    ) -> BridgeResult<Value> {
        let (base, password) = self.connection().await?;
        let mut builder = self
            .client
            .request(method.clone(), format!("{base}{path}"))
            .basic_auth("opencode", Some(password))
            .timeout(timeout);
        if let Some(body) = body {
            builder = builder.json(&body);
        }
        let response = builder.send().await.map_err(|error| {
            BridgeError::upstream(
                "opencode_error",
                format!("OpenCode {method} {path} failed: {error}"),
            )
        })?;
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        let value: Value = if text.trim().is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&text).unwrap_or(Value::String(text.clone()))
        };
        if !status.is_success() {
            let message = message_from_body(&value).unwrap_or_else(|| status.to_string());
            return Err(BridgeError::new(
                if status.as_u16() == 401 {
                    502
                } else {
                    status.as_u16()
                },
                "opencode_error",
                format!(
                    "OpenCode {method} {path} failed ({status}): {}",
                    truncate(&message, 400)
                ),
            ));
        }
        Ok(value)
    }
}

#[async_trait]
impl Driver for OpencodeDriver {
    fn id(&self) -> &str {
        &self.id
    }

    fn name(&self) -> &str {
        &self.name
    }

    fn target(&self, model: &UpstreamModel) -> Target {
        Target::Opencode {
            provider: model.provider.clone().unwrap_or_default(),
            model: model.model.clone(),
        }
    }

    async fn list_models(&self) -> BridgeResult<Vec<UpstreamModel>> {
        let body = self
            .request(Method::GET, "/api/model", None, Duration::from_secs(15))
            .await?;
        let filter = OpencodeFilter {
            exclude_providers: self.settings.exclude_providers.clone(),
            free_only_providers: self.settings.free_only_providers.clone(),
        };
        Ok(parse_opencode_models(&body, &filter))
    }

    async fn chat(&self, request: ChatRequest) -> BridgeResult<ChatResult> {
        let (provider, model) = match &request.target {
            Target::Opencode { provider, model } => (provider.clone(), model.clone()),
            Target::Command(_) => {
                return Err(BridgeError::not_found(
                    "model_not_found",
                    "not an OpenCode model",
                ));
            }
        };

        let mut session_body = json!({
            "title": format!("pontoon {}", uuid::Uuid::new_v4()),
            "model": { "id": model, "providerID": provider },
        });
        if self.settings.deny_tools {
            let permissions: Vec<Value> = DENY_TOOLS
                .iter()
                .map(|action| json!({"action": action, "resource": "*", "effect": "deny"}))
                .collect();
            session_body["permissions"] = Value::Array(permissions);
        }

        let created = self
            .request(
                Method::POST,
                "/api/session",
                Some(session_body),
                Duration::from_secs(30),
            )
            .await?;
        let session = created
            .get("data")
            .and_then(|data| data.get("id"))
            .and_then(Value::as_str)
            .ok_or_else(|| {
                BridgeError::upstream("opencode_error", "OpenCode did not return a session id")
            })?
            .to_string();

        let result = async {
            self.request(
                Method::POST,
                &format!("/api/session/{session}/prompt"),
                Some(json!({ "text": request.prompt })),
                Duration::from_secs(30),
            )
            .await?;
            self.collect(&session, &request).await
        }
        .await;

        let _ = self
            .request(
                Method::DELETE,
                &format!("/api/session/{session}"),
                None,
                Duration::from_secs(10),
            )
            .await;
        result
    }
}

impl OpencodeDriver {
    async fn collect(&self, session: &str, request: &ChatRequest) -> BridgeResult<ChatResult> {
        let started = Instant::now();
        let mut emitted: HashMap<String, String> = HashMap::new();
        let mut last_text = String::new();
        let mut tool_calls_since: Option<Instant> = None;

        loop {
            if request.cancelled() {
                return Err(BridgeError::new(
                    499,
                    "client_closed",
                    "OpenCode request cancelled by the client",
                ));
            }
            if started.elapsed() > self.settings.timeout {
                return Err(BridgeError::timeout(
                    "opencode_timeout",
                    "OpenCode request timed out",
                ));
            }
            if last_text.is_empty() && started.elapsed() > self.settings.first_token_timeout {
                return Err(BridgeError::timeout(
                    "model_stalled",
                    format!(
                        "OpenCode model produced no text for {}s; it may be unavailable",
                        self.settings.first_token_timeout.as_secs()
                    ),
                ));
            }
            let body = self
                .request(
                    Method::GET,
                    &format!("/api/session/{session}/message?order=asc&limit=200"),
                    None,
                    Duration::from_secs(30),
                )
                .await?;
            let messages: Vec<Value> = body
                .get("data")
                .and_then(Value::as_array)
                .map(|items| {
                    items
                        .iter()
                        .filter(|item| {
                            item.get("type").and_then(Value::as_str) == Some("assistant")
                        })
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();

            for message in &messages {
                let id = message.get("id").and_then(Value::as_str).unwrap_or("");
                let text = assistant_text(message);
                let previous = emitted.get(id).cloned().unwrap_or_default();
                if text.len() > previous.len() && text.starts_with(&previous) {
                    request.emit(&text[previous.len()..]);
                    emitted.insert(id.to_string(), text.clone());
                }
                if !text.is_empty() {
                    last_text = text;
                }
            }

            if let Some(last) = messages.last() {
                if let Some(error) = last.get("error").filter(|error| !error.is_null()) {
                    let message = error
                        .get("message")
                        .and_then(Value::as_str)
                        .or_else(|| error.get("type").and_then(Value::as_str))
                        .unwrap_or("unknown OpenCode error");
                    return Err(BridgeError::upstream(
                        "provider_error",
                        format!("OpenCode model error: {message}"),
                    ));
                }
                let completed = last
                    .get("time")
                    .and_then(|time| time.get("completed"))
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                if completed > 0 {
                    let finish = last.get("finish").and_then(Value::as_str).unwrap_or("");
                    if finish == "tool-calls" {
                        let since = *tool_calls_since.get_or_insert_with(Instant::now);
                        if since.elapsed() > Duration::from_secs(5) {
                            return Ok(ChatResult {
                                text: last_text,
                                finish_reason: FinishReason::Stop,
                                usage: usage_from(last),
                            });
                        }
                    } else {
                        return Ok(ChatResult {
                            text: last_text,
                            finish_reason: if finish == "length" {
                                FinishReason::Length
                            } else {
                                FinishReason::Stop
                            },
                            usage: usage_from(last),
                        });
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
}
