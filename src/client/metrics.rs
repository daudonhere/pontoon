//! Usage metrics fetched from `GET /api/metrics`.

use anyhow::Result;
use reqwest::Method;
use serde_json::Value;

use super::Client;

#[derive(Clone, Debug, Default)]
pub struct UsageStat {
    pub requests: u64,
    pub tokens: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ChartPoint {
    pub tokens: u64,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, Default)]
pub struct MetricsView {
    pub requests: u64,
    pub errors: u64,
    pub active: u64,
    pub average_ms: u64,
    pub uptime_secs: u64,
    pub tokens: u64,
    pub today: String,
    pub recent: Vec<ChartPoint>,
    pub by_model: Vec<(String, UsageStat)>,
    pub by_day: Vec<(String, UsageStat)>,
}

impl Client {
    pub async fn metrics(&self) -> Result<MetricsView> {
        let value = self.request(Method::GET, "/api/metrics", None).await?;
        Ok(parse(&value))
    }
}

fn parse(value: &Value) -> MetricsView {
    let recent = value
        .get("recent")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| ChartPoint {
                    tokens: number(item, "tokens"),
                    duration_ms: number(item, "duration_ms"),
                })
                .collect()
        })
        .unwrap_or_default();

    let mut by_model = stats_map(value.get("by_model"));
    by_model.sort_by(|a, b| {
        b.1.requests
            .cmp(&a.1.requests)
            .then(b.1.tokens.cmp(&a.1.tokens))
    });

    let mut by_day = stats_map(value.get("by_day"));
    by_day.sort_by(|a, b| a.0.cmp(&b.0));

    MetricsView {
        requests: number(value, "requests"),
        errors: number(value, "errors"),
        active: number(value, "active"),
        average_ms: number(value, "average_ms"),
        uptime_secs: number(value, "uptime_secs"),
        tokens: number(value, "tokens"),
        today: value
            .get("today")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        recent,
        by_model,
        by_day,
    }
}

fn stats_map(value: Option<&Value>) -> Vec<(String, UsageStat)> {
    value
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(key, value)| {
                    (
                        key.clone(),
                        UsageStat {
                            requests: number(value, "requests"),
                            tokens: number(value, "tokens"),
                        },
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn number(value: &Value, key: &str) -> u64 {
    value.get(key).and_then(Value::as_u64).unwrap_or(0)
}
