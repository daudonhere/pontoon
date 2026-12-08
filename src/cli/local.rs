//! Thin client for the local daemon's management API.

use std::time::Duration;

use anyhow::{Context, Result};
use reqwest::{Client, Method};
use serde_json::Value;

pub struct Local {
    client: Client,
    base: String,
    key: String,
}

impl Local {
    pub fn new(host: &str, port: u16, key: String) -> Result<Self> {
        let display = if host.contains(':') && !host.starts_with('[') {
            format!("[{host}]:{port}")
        } else {
            format!("{host}:{port}")
        };
        Ok(Self {
            client: Client::builder()
                .user_agent(crate::USER_AGENT)
                .timeout(Duration::from_secs(30))
                .build()
                .context("could not build the HTTP client")?,
            base: format!("http://{display}"),
            key,
        })
    }

    pub async fn status(&self) -> Result<Value> {
        self.request(Method::GET, "/api/status", None).await
    }

    pub async fn rotate(&self) -> Result<Value> {
        self.request(Method::POST, "/api/key/rotate", Some(serde_json::json!({})))
            .await
    }

    async fn request(&self, method: Method, path: &str, body: Option<Value>) -> Result<Value> {
        let mut builder = self
            .client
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
            let message = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|value| {
                    value
                        .get("error")
                        .and_then(|error| error.get("message"))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .unwrap_or_else(|| format!("{status}: {}", text.trim()));
            anyhow::bail!("daemon returned {message}");
        }
        if text.trim().is_empty() {
            Ok(Value::Null)
        } else {
            Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
        }
    }
}
