//! Health, service info, status snapshot, re-detect, and key rotation.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use serde_json::{Value, json};

use crate::app::AppState;
use crate::error::BridgeResult;
use crate::key;

pub async fn health() -> Json<Value> {
    Json(json!({ "status": "ok" }))
}

pub async fn info() -> Json<Value> {
    Json(json!({
        "name": "pontoon",
        "version": env!("CARGO_PKG_VERSION"),
        "description": "One OpenAI-compatible endpoint in front of your AI coding CLIs",
        "endpoints": {
            "models": "/v1/models",
            "chat": "/v1/chat/completions",
            "status": "/api/status",
        },
    }))
}

pub async fn snapshot(State(state): State<Arc<AppState>>) -> BridgeResult<Json<Value>> {
    let models = state.core.registry.list().await;
    let mut per_driver: std::collections::BTreeMap<String, usize> = Default::default();
    for model in &models {
        *per_driver.entry(model.driver.clone()).or_default() += 1;
    }

    let drivers: Vec<Value> = state
        .core
        .runtimes
        .iter()
        .map(|runtime| {
            json!({
                "id": runtime.def.id,
                "name": runtime.def.name,
                "capability": runtime.status_label(),
                "installed": runtime.installed(),
                "authenticated": runtime.auth_hint(),
                "bin": runtime.bin.as_ref().map(|path| path.display().to_string()),
                "version": runtime.version,
                "notes": runtime.def.notes,
                "models": per_driver.get(&runtime.def.id).copied().unwrap_or(0),
            })
        })
        .collect();

    let current = state.key.read().await.clone();
    let config = &state.core.config;
    Ok(Json(json!({
        "service": {
            "name": "pontoon",
            "version": env!("CARGO_PKG_VERSION"),
            "pid": std::process::id(),
            "host": config.host,
            "port": config.port,
            "base_url": format!("http://{}:{}/v1", config.host, config.port),
        },
        "key": {
            "masked": key::mask(&current),
            "prefix": "sk-pontoon-",
        },
        "metrics": state.metrics.snapshot(),
        "models": {
            "total": models.len(),
            "drivers": per_driver,
        },
        "drivers": drivers,
        "tools": state.core.catalog.tools().len(),
    })))
}

pub async fn detect(State(state): State<Arc<AppState>>) -> Json<Value> {
    state.core.registry.invalidate().await;
    let models = state.core.registry.list().await;
    Json(json!({
        "models": models.len(),
        "drivers": state.core.drivers.len(),
        "detected_at": crate::prompt::now_unix(),
        "note": "Re-installed CLIs are picked up after `pontoon restart`.",
    }))
}

pub async fn rotate_key(State(state): State<Arc<AppState>>) -> BridgeResult<Json<Value>> {
    let current = state.key.read().await.clone();
    let next = key::rotate(&current)?;
    *state.key.write().await = next.clone();
    Ok(Json(json!({
        "api_key": next,
        "masked": key::mask(&next),
        "note": "Update connected clients; the previous key no longer works.",
    })))
}
