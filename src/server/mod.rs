//! HTTP server: OpenAI-compatible routes plus a small status API for the TUI.

mod auth;
mod chat;
mod models;
mod status;

use std::sync::Arc;

use axum::Router;
use axum::middleware;
use axum::routing::{get, post};
use tower_http::cors::CorsLayer;

use crate::app::AppState;

pub async fn serve(state: Arc<AppState>, host: &str, port: u16) -> anyhow::Result<()> {
    let address = format!("{host}:{port}");
    let listener = tokio::net::TcpListener::bind(&address).await?;
    let router = router(state);
    tracing::info!("listening on http://{address}/v1");
    let result = axum::serve(listener, router)
        .with_graceful_shutdown(shutdown())
        .await;
    crate::driver::process::kill_all_active();
    result?;
    Ok(())
}

fn router(state: Arc<AppState>) -> Router {
    let protected = Router::new()
        .route("/v1/models", get(models::list))
        .route("/v1/models/{*id}", get(models::get))
        .route("/v1/chat/completions", post(chat::completions))
        .route("/api/status", get(status::snapshot))
        .route("/api/metrics", get(status::metrics))
        .route("/api/detect", post(status::detect))
        .route("/api/key/rotate", post(status::rotate_key))
        .layer(middleware::from_fn_with_state(state.clone(), auth::require));

    Router::new()
        .route("/", get(status::info))
        .route("/health", get(status::health))
        .merge(protected)
        .layer(CorsLayer::permissive())
        .with_state(state)
}

async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            signal.recv().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
    crate::driver::process::kill_all_active();
}
