//! Bearer-token check for every API route.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::middleware::Next;
use axum::response::Response;

use crate::app::AppState;
use crate::error::BridgeError;
use crate::key;

pub async fn require(
    State(state): State<Arc<AppState>>,
    request: Request,
    next: Next,
) -> Result<Response, BridgeError> {
    let header = request
        .headers()
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    let bearer = header
        .strip_prefix("Bearer ")
        .or_else(|| header.strip_prefix("bearer "))
        .unwrap_or("")
        .trim()
        .to_string();
    let provided = if !bearer.is_empty() {
        bearer
    } else {
        request
            .headers()
            .get("x-api-key")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .trim()
            .to_string()
    };

    let expected = state.key.read().await.clone();
    if !key::matches(&expected, &provided) {
        return Err(BridgeError::unauthorized(
            "Invalid API key. Send Authorization: Bearer <key> or x-api-key.",
        ));
    }
    Ok(next.run(request).await)
}
