//! HTTP client for the local Pontoon daemon, shared by the CLI and the TUI.

use std::time::Duration;

use anyhow::{Context, Result};
use futures_util::StreamExt;
use reqwest::{Client as Http, Method};
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::prompt::ChatMessage;

mod metrics;

pub use metrics::{ChartPoint, MetricsView, UsageStat};

#[derive(Clone, Debug)]
pub struct ModelSummary {
    pub id: String,
    pub name: String,
    pub status: String,
    pub driver: String,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct UsageSummary {
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub total_tokens: u64,
}

#[derive(Debug)]
pub enum ChatEvent {
    Delta(String),
    Done(Option<UsageSummary>),
    Error(String),
}

#[derive(Clone)]
pub struct Client {
    http: Http,
    base: String,
    key: String,
}

impl Client {
    pub fn new(host: &str, port: u16, key: String) -> Result<Self> {
        let display = if host.contains(':') && !host.starts_with('[') {
            format!("[{host}]:{port}")
        } else {
            format!("{host}:{port}")
        };
        Ok(Self {
            http: Http::builder()
                .user_agent(crate::USER_AGENT)
                .timeout(Duration::from_secs(300))
                .build()
                .context("could not build the HTTP client")?,
            base: format!("http://{display}"),
            key,
        })
    }

    pub fn endpoint(&self) -> String {
        format!("{}/v1", self.base)
    }

    pub async fn health(&self) -> Result<()> {
        self.request(Method::GET, "/health", None).await.map(|_| ())
    }

    pub async fn status(&self) -> Result<Value> {
        self.request(Method::GET, "/api/status", None).await
    }

    pub async fn rotate(&self) -> Result<Value> {
        self.request(Method::POST, "/api/key/rotate", Some(json!({})))
            .await
    }

    pub async fn detect(&self) -> Result<Value> {
        self.request(Method::POST, "/api/detect", Some(json!({})))
            .await
    }

    pub async fn models(&self) -> Result<Vec<ModelSummary>> {
        let value = self.request(Method::GET, "/v1/models", None).await?;
        let list = value
            .get("data")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        Ok(list
            .iter()
            .filter_map(|item| {
                Some(ModelSummary {
                    id: item.get("id").and_then(Value::as_str)?.to_string(),
                    name: item
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                    status: item
                        .get("status")
                        .and_then(Value::as_str)
                        .unwrap_or("listed")
                        .to_string(),
                    driver: item
                        .get("driver")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                })
            })
            .collect())
    }

    /// Stream a chat completion, forwarding deltas over `sender`.
    pub async fn chat_stream(
        &self,
        model: &str,
        messages: &[ChatMessage],
        sender: mpsc::UnboundedSender<ChatEvent>,
    ) {
        let response = self
            .http
            .post(format!("{}/v1/chat/completions", self.base))
            .bearer_auth(&self.key)
            .json(&json!({
                "model": model,
                "messages": messages,
                "stream": true,
            }))
            .send()
            .await;

        let response = match response {
            Ok(response) => response,
            Err(error) => {
                let _ = sender.send(ChatEvent::Error(format!("daemon unreachable: {error}")));
                return;
            }
        };

        if !response.status().is_success() {
            let status = response.status();
            let text = response.text().await.unwrap_or_default();
            let _ = sender.send(ChatEvent::Error(format!(
                "{status}: {}",
                error_message(&text)
            )));
            return;
        }

        let mut stream = response.bytes_stream();
        let mut buffer = String::new();
        let mut usage = None;

        let closed = sender.closed();
        tokio::pin!(closed);
        loop {
            let chunk = tokio::select! {
                _ = &mut closed => return,
                next = stream.next() => match next {
                    Some(Ok(chunk)) => chunk,
                    Some(Err(error)) => {
                        let _ =
                            sender.send(ChatEvent::Error(format!("stream interrupted: {error}")));
                        return;
                    }
                    None => break,
                },
            };
            buffer.push_str(&String::from_utf8_lossy(&chunk));

            while let Some(position) = buffer.find('\n') {
                let raw: String = buffer.drain(..=position).collect();
                let line = raw.trim_end_matches(['\r', '\n']);
                let Some(data) = line.strip_prefix("data:") else {
                    continue;
                };
                let data = data.trim();
                if data.is_empty() {
                    continue;
                }
                if data == "[DONE]" {
                    let _ = sender.send(ChatEvent::Done(usage));
                    return;
                }
                let Ok(value) = serde_json::from_str::<Value>(data) else {
                    continue;
                };
                if let Some(error) = value.get("error") {
                    let message = error
                        .get("message")
                        .and_then(Value::as_str)
                        .or_else(|| error.as_str())
                        .unwrap_or("the model reported an error");
                    let _ = sender.send(ChatEvent::Error(message.to_string()));
                    return;
                }
                if let Some(text) = value
                    .pointer("/choices/0/delta/content")
                    .and_then(Value::as_str)
                    && !text.is_empty()
                {
                    let _ = sender.send(ChatEvent::Delta(text.to_string()));
                }
                if let Some(stats) = value.get("usage").filter(|usage| !usage.is_null()) {
                    usage = Some(parse_usage(stats));
                }
            }
        }

        let _ = sender.send(ChatEvent::Done(usage));
    }

    async fn request(&self, method: Method, path: &str, body: Option<Value>) -> Result<Value> {
        let mut builder = self
            .http
            .request(method, format!("{}{}", self.base, path))
            .bearer_auth(&self.key);
        if let Some(body) = body {
            builder = builder.json(&body);
        }
        let response = builder
            .send()
            .await
            .context("request to the daemon failed")?;
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        if !status.is_success() {
            anyhow::bail!("daemon returned {status}: {}", error_message(&text));
        }
        if text.trim().is_empty() {
            Ok(Value::Null)
        } else {
            Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
        }
    }
}

fn parse_usage(value: &Value) -> UsageSummary {
    UsageSummary {
        prompt_tokens: value
            .get("prompt_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        completion_tokens: value
            .get("completion_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        total_tokens: value
            .get("total_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
    }
}

fn error_message(text: &str) -> String {
    if let Ok(value) = serde_json::from_str::<Value>(text)
        && let Some(message) = value
            .pointer("/error/message")
            .and_then(Value::as_str)
            .or_else(|| value.get("error").and_then(Value::as_str))
    {
        return message.to_string();
    }
    text.trim().chars().take(300).collect()
}
