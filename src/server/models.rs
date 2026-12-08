//! `GET /v1/models` and `GET /v1/models/{id}`.

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use serde_json::{Value, json};

use crate::app::AppState;
use crate::error::BridgeError;
use crate::model::PublicModel;
use crate::prompt::now_unix;

pub async fn list(State(state): State<Arc<AppState>>) -> Json<Value> {
    let created = now_unix();
    let core = state.core().await;
    let models = core.registry.list().await;
    let data: Vec<Value> = models.iter().map(|model| entry(model, created)).collect();
    Json(json!({ "object": "list", "data": data }))
}

pub async fn get(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
) -> Result<Json<Value>, BridgeError> {
    let core = state.core().await;
    let model = core.registry.resolve(&id).await.ok_or_else(|| {
        BridgeError::not_found(
            "model_not_found",
            format!("No model matches \"{id}\". Run `pontoon list` to see available ids."),
        )
    })?;
    let created = now_unix();
    Ok(Json(json!({
        "id": model.public_id,
        "object": "model",
        "created": created,
        "owned_by": model.provider.clone().unwrap_or_else(|| model.driver.clone()),
        "name": model.display,
        "status": model.status.as_str(),
        "driver": model.driver,
    })))
}

fn entry(model: &PublicModel, created: u64) -> Value {
    json!({
        "id": model.id,
        "object": "model",
        "created": created,
        "owned_by": model.owned_by(),
        "name": model.display,
        "status": model.status.as_str(),
        "driver": model.driver,
        "provider": model.provider,
        "pontoon": {
            "driver": model.driver,
            "short_id": model.short_id,
            "long_id": model.long_id,
            "status": model.status.as_str(),
        },
    })
}
