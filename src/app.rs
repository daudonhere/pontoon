//! Shared runtime state and request accounting.

use std::collections::VecDeque;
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
    pub stream: bool,
}

#[derive(Serialize)]
pub struct MetricsSnapshot {
    pub uptime_secs: u64,
    pub requests: u64,
    pub errors: u64,
    pub active: u64,
    pub average_ms: u64,
    pub recent: Vec<RequestRecord>,
}

pub struct Metrics {
    started: Instant,
    requests: AtomicU64,
    errors: AtomicU64,
    active: AtomicU64,
    total_ms: AtomicU64,
    recent: Mutex<VecDeque<RequestRecord>>,
}

impl Metrics {
    pub fn new() -> Self {
        Self {
            started: Instant::now(),
            requests: AtomicU64::new(0),
            errors: AtomicU64::new(0),
            active: AtomicU64::new(0),
            total_ms: AtomicU64::new(0),
            recent: Mutex::new(VecDeque::with_capacity(50)),
        }
    }

    pub fn begin(&self) -> Instant {
        self.requests.fetch_add(1, Ordering::Relaxed);
        self.active.fetch_add(1, Ordering::Relaxed);
        Instant::now()
    }

    pub fn finish(&self, started: Instant, model: &str, driver: &str, status: u16, stream: bool) {
        self.active.fetch_sub(1, Ordering::Relaxed);
        if status >= 400 && status != 499 {
            self.errors.fetch_add(1, Ordering::Relaxed);
        }
        let duration = started.elapsed();
        self.total_ms
            .fetch_add(duration.as_millis() as u64, Ordering::Relaxed);
        if let Ok(mut recent) = self.recent.lock() {
            if recent.len() == 50 {
                recent.pop_front();
            }
            recent.push_back(RequestRecord {
                at: crate::prompt::now_unix(),
                model: model.to_string(),
                driver: driver.to_string(),
                status,
                duration_ms: duration.as_millis() as u64,
                stream,
            });
        }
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
        MetricsSnapshot {
            uptime_secs: self.started.elapsed().as_secs(),
            requests,
            errors: self.errors.load(Ordering::Relaxed),
            active: self.active.load(Ordering::Relaxed),
            average_ms: total.checked_div(requests).unwrap_or(0),
            recent,
        }
    }
}

impl Default for Metrics {
    fn default() -> Self {
        Self::new()
    }
}

pub fn format_duration(duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds < 60 {
        return format!("{seconds}s");
    }
    let minutes = seconds / 60;
    if minutes < 60 {
        return format!("{}h {}m", minutes / 60, minutes % 60);
    }
    format!("{}h {}m", minutes / 60, minutes % 60)
}
