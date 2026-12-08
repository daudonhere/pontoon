//! Shared runtime state and request accounting.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::core::Core;

pub struct AppState {
    core: tokio::sync::RwLock<Arc<Core>>,
    pub key: tokio::sync::RwLock<String>,
    pub metrics: Metrics,
}

impl AppState {
    pub fn new(core: Core) -> Self {
        let key = core.key.clone();
        Self {
            core: tokio::sync::RwLock::new(Arc::new(core)),
            key: tokio::sync::RwLock::new(key),
            metrics: Metrics::new(),
        }
    }

    pub async fn core(&self) -> Arc<Core> {
        self.core.read().await.clone()
    }

    /// Swap in a freshly detected Core, used by `POST /api/detect`.
    pub async fn replace_core(&self, core: Core) {
        *self.core.write().await = Arc::new(core);
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct RequestRecord {
    pub at: u64,
    pub model: String,
    pub driver: String,
    pub status: u16,
    pub duration_ms: u64,
    pub tokens: u64,
    pub stream: bool,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct UsageStats {
    pub requests: u64,
    pub tokens: u64,
}

#[derive(Serialize)]
pub struct MetricsSnapshot {
    pub uptime_secs: u64,
    pub requests: u64,
    pub errors: u64,
    pub active: u64,
    pub average_ms: u64,
    pub tokens: u64,
    pub today: String,
    pub recent: Vec<RequestRecord>,
    pub by_model: BTreeMap<String, UsageStats>,
    pub by_day: BTreeMap<String, UsageStats>,
}

pub struct Metrics {
    started: Instant,
    requests: AtomicU64,
    errors: AtomicU64,
    active: AtomicU64,
    total_ms: AtomicU64,
    tokens: AtomicU64,
    recent: Mutex<VecDeque<RequestRecord>>,
    by_model: Mutex<BTreeMap<String, UsageStats>>,
    by_day: Mutex<BTreeMap<String, UsageStats>>,
}

impl Metrics {
    pub fn new() -> Self {
        Self {
            started: Instant::now(),
            requests: AtomicU64::new(0),
            errors: AtomicU64::new(0),
            active: AtomicU64::new(0),
            total_ms: AtomicU64::new(0),
            tokens: AtomicU64::new(0),
            recent: Mutex::new(VecDeque::with_capacity(50)),
            by_model: Mutex::new(BTreeMap::new()),
            by_day: Mutex::new(BTreeMap::new()),
        }
    }

    pub fn begin(&self) -> Instant {
        self.requests.fetch_add(1, Ordering::Relaxed);
        self.active.fetch_add(1, Ordering::Relaxed);
        Instant::now()
    }

    pub fn finish(
        &self,
        started: Instant,
        model: &str,
        driver: &str,
        status: u16,
        stream: bool,
        tokens: u64,
    ) {
        self.active.fetch_sub(1, Ordering::Relaxed);
        if status >= 400 && status != 499 {
            self.errors.fetch_add(1, Ordering::Relaxed);
        }
        self.tokens.fetch_add(tokens, Ordering::Relaxed);
        let duration = started.elapsed();
        self.total_ms
            .fetch_add(duration.as_millis() as u64, Ordering::Relaxed);
        let at = crate::prompt::now_unix();

        if let Ok(mut recent) = self.recent.lock() {
            if recent.len() == 50 {
                recent.pop_front();
            }
            recent.push_back(RequestRecord {
                at,
                model: model.to_string(),
                driver: driver.to_string(),
                status,
                duration_ms: duration.as_millis() as u64,
                tokens,
                stream,
            });
        }
        record(&self.by_model, model, tokens);
        record(&self.by_day, &day_key(at), tokens);
    }

    pub fn active(&self) -> u64 {
        self.active.load(Ordering::Relaxed)
    }

    pub fn snapshot(&self) -> MetricsSnapshot {
        let requests = self.requests.load(Ordering::Relaxed);
        let total = self.total_ms.load(Ordering::Relaxed);
        let recent = self
            .recent
            .lock()
            .map(|recent| recent.iter().cloned().collect())
            .unwrap_or_default();
        let by_model = self
            .by_model
            .lock()
            .map(|stats| stats.clone())
            .unwrap_or_default();
        let by_day = self
            .by_day
            .lock()
            .map(|stats| stats.clone())
            .unwrap_or_default();
        MetricsSnapshot {
            uptime_secs: self.started.elapsed().as_secs(),
            requests,
            errors: self.errors.load(Ordering::Relaxed),
            active: self.active.load(Ordering::Relaxed),
            average_ms: total.checked_div(requests).unwrap_or(0),
            tokens: self.tokens.load(Ordering::Relaxed),
            today: day_key(crate::prompt::now_unix()),
            recent,
            by_model,
            by_day,
        }
    }
}

fn record(map: &Mutex<BTreeMap<String, UsageStats>>, key: &str, tokens: u64) {
    if let Ok(mut map) = map.lock() {
        let entry = map.entry(key.to_string()).or_default();
        entry.requests += 1;
        entry.tokens += tokens;
    }
}

impl Default for Metrics {
    fn default() -> Self {
        Self::new()
    }
}

/// UTC calendar date for a Unix timestamp, used to group daily usage.
fn day_key(unix: u64) -> String {
    let days = (unix / 86_400) as i64;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds < 60 {
        return format!("{seconds}s");
    }
    let minutes = seconds / 60;
    format!("{}h {}m", minutes / 60, minutes % 60)
}
