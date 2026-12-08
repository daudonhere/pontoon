//! `POST /v1/chat/completions`, streaming and non-streaming.

use std::convert::Infallible;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use axum::Json;
use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::stream;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;

use crate::app::AppState;
use crate::driver::{ChatRequest, ChatResult, Driver, Usage};
use crate::error::BridgeError;
use crate::model::ResolvedModel;
use crate::prompt::{ChatMessage, messages_to_prompt, new_completion_id, now_unix};

#[derive(Debug, Deserialize)]
pub struct CompletionRequest {
    pub model: String,
    #[serde(default)]
    pub messages: Vec<ChatMessage>,
    #[serde(default)]
    pub stream: bool,
}

pub async fn completions(
    State(state): State<Arc<AppState>>,
    Json(request): Json<CompletionRequest>,
) -> Result<Response, BridgeError> {
    let prompt = messages_to_prompt(&request.messages);
    if prompt.trim().is_empty() {
        return Err(BridgeError::bad_request(
            "empty_messages",
            "messages must contain at least one non-empty message",
        ));
    }

    let core = state.core().await;
    let resolved = core.registry.resolve(&request.model).await.ok_or_else(|| {
        BridgeError::not_found(
            "model_not_found",
            format!(
                "No model matches \"{}\". Run `pontoon list` to see available ids.",
                request.model
            ),
        )
    })?;
    let driver = core.registry.driver(&resolved.driver).ok_or_else(|| {
        BridgeError::unavailable(
            "driver_unavailable",
            format!("The {} driver is not available", resolved.driver),
        )
    })?;

    let id = new_completion_id();
    let created = now_unix();
    let started = state.metrics.begin();

    if request.stream {
        return Ok(stream_response(
            state, driver, resolved, prompt, id, created, started,
        ));
    }

    match driver
        .chat(ChatRequest {
            target: resolved.target.clone(),
            prompt,
            delta: None,
            cancel: Arc::new(AtomicBool::new(false)),
        })
        .await
    {
        Ok(result) => {
            let tokens = result.usage.map(|usage| usage.total_tokens).unwrap_or(0);
            state.metrics.finish(
                started,
                &resolved.public_id,
                &resolved.driver,
                200,
                false,
                tokens,
            );
            core.registry.mark_ready(&resolved.public_id).await;
            Ok(Json(completion_body(&resolved, &id, created, result)).into_response())
        }
        Err(error) => {
            state.metrics.finish(
                started,
                &resolved.public_id,
                &resolved.driver,
                error.status,
                false,
                0,
            );
            if error.status != 499 {
                core.registry.mark_failed(&resolved.public_id).await;
            }
            Err(error)
        }
    }
}

fn stream_response(
    state: Arc<AppState>,
    driver: Arc<dyn Driver>,
    resolved: ResolvedModel,
    prompt: String,
    id: String,
    created: u64,
    started: Instant,
) -> Response {
    let (sender, receiver) = mpsc::unbounded_channel::<Result<Event, Infallible>>();

    tokio::spawn(async move {
        let public_id = resolved.public_id.clone();
        let driver_id = resolved.driver.clone();
        let model = resolved.public_id.clone();
        let cancel = Arc::new(AtomicBool::new(false));

        let first = text_chunk(
            &id,
            created,
            &model,
            json!({ "role": "assistant" }),
            None,
            None,
        );
        if sender.send(Ok(first)).is_err() {
            cancel.store(true, Ordering::Relaxed);
            state
                .metrics
                .finish(started, &public_id, &driver_id, 499, true, 0);
            return;
        }

        let (delta_tx, mut delta_rx) = mpsc::unbounded_channel::<String>();
        let forward_sender = sender.clone();
        let forward_id = id.clone();
        let forward_model = model.clone();
        let forward_cancel = cancel.clone();
        let forward = tokio::spawn(async move {
            let closed = forward_sender.closed();
            tokio::pin!(closed);
            loop {
                tokio::select! {
                    _ = &mut closed => {
                        forward_cancel.store(true, Ordering::Relaxed);
                        break;
                    }
                    message = delta_rx.recv() => {
                        let Some(text) = message else { break };
                        let chunk = text_chunk(
                            &forward_id,
                            created,
                            &forward_model,
                            json!({ "content": text }),
                            None,
                            None,
                        );
                        if forward_sender.send(Ok(chunk)).is_err() {
                            forward_cancel.store(true, Ordering::Relaxed);
                            break;
                        }
                    }
                }
            }
        });

        let outcome = driver
            .chat(ChatRequest {
                target: resolved.target,
                prompt,
                delta: Some(delta_tx),
                cancel: cancel.clone(),
            })
            .await;
        let _ = forward.await;

        let (finish_reason, usage, tokens) = match &outcome {
            Ok(chat) => (
                chat.finish_reason.as_str(),
                chat.usage.map(usage_json),
                chat.usage.map(|usage| usage.total_tokens).unwrap_or(0),
            ),
            Err(error) => {
                let failed = error.status != 499;
                let body = json!({
                    "error": {
                        "message": error.message,
                        "type": if error.status >= 500 { "server_error" } else { "invalid_request_error" },
                        "code": error.code,
                    }
                });
                let _ = sender.send(Ok(event(body)));
                let _ = sender.send(Ok(done()));
                state
                    .metrics
                    .finish(started, &public_id, &driver_id, error.status, true, 0);
                if failed {
                    state.core().await.registry.mark_failed(&public_id).await;
                }
                return;
            }
        };

        let _ = sender.send(Ok(text_chunk(
            &id,
            created,
            &model,
            json!({}),
            Some(finish_reason),
            usage,
        )));
        let _ = sender.send(Ok(done()));
        drop(sender);
        state
            .metrics
            .finish(started, &public_id, &driver_id, 200, true, tokens);
        let core = state.core().await;
        core.registry.mark_ready(&public_id).await;
    });

    let stream = stream::unfold(receiver, |mut receiver| async move {
        receiver.recv().await.map(|item| (item, receiver))
    });
    Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response()
}

fn text_chunk(
    id: &str,
    created: u64,
    model: &str,
    delta: Value,
    finish_reason: Option<&str>,
    usage: Option<Value>,
) -> Event {
    event(json!({
        "id": id,
        "object": "chat.completion.chunk",
        "created": created,
        "model": model,
        "choices": [{
            "index": 0,
            "delta": delta,
            "finish_reason": finish_reason,
        }],
        "usage": usage,
    }))
}

fn event(value: Value) -> Event {
    Event::default().data(value.to_string())
}

fn done() -> Event {
    Event::default().data("[DONE]")
}

fn completion_body(resolved: &ResolvedModel, id: &str, created: u64, result: ChatResult) -> Value {
    json!({
        "id": id,
        "object": "chat.completion",
        "created": created,
        "model": resolved.public_id,
        "choices": [{
            "index": 0,
            "message": { "role": "assistant", "content": result.text },
            "finish_reason": result.finish_reason.as_str(),
        }],
        "usage": result.usage.map(usage_json).unwrap_or_else(zero_usage),
    })
}

fn usage_json(usage: Usage) -> Value {
    json!({
        "prompt_tokens": usage.prompt_tokens,
        "completion_tokens": usage.completion_tokens,
        "total_tokens": usage.total_tokens,
    })
}

fn zero_usage() -> Value {
    usage_json(Usage::default())
}
