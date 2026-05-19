//! axum routing + handlers.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use futures::stream::Stream;
use serde_json::json;

use crate::config::Config;
use crate::copilot::Client as CopilotClient;
use crate::copilot::session::StreamItem;
use crate::error::AppError;
use crate::openai::response::{ChatCompletionChunk, ChunkChoice, ChunkDelta};
use crate::openai::{ChatCompletionRequest, ChatCompletionResponse};

#[derive(Clone)]
pub struct AppState {
    pub cfg: Config,
    pub copilot: Arc<CopilotClient>,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/v1/models", get(list_models))
        .route("/v1/chat/completions", post(chat_completions))
        .with_state(state)
}

async fn health(State(state): State<AppState>) -> impl IntoResponse {
    match state.copilot.ping().await {
        Ok(()) => (StatusCode::OK, Json(json!({"status": "ok"}))).into_response(),
        Err(e) => {
            tracing::warn!("health: copilot ping failed: {e:#}");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"status": "degraded", "error": format!("{e:#}")})),
            )
                .into_response()
        }
    }
}

/// Static model list. The real list is constrained by the user's Copilot
/// subscription; this is purely informational for any UI that introspects.
async fn list_models() -> Json<serde_json::Value> {
    Json(json!({
        "object": "list",
        "data": [
            {"id": "gpt-4o",                "object": "model", "owned_by": "openai"},
            {"id": "gpt-4.1",               "object": "model", "owned_by": "openai"},
            {"id": "gpt-5",                 "object": "model", "owned_by": "openai"},
            {"id": "gpt-5-mini",            "object": "model", "owned_by": "openai"},
            {"id": "gpt-5.3-codex",         "object": "model", "owned_by": "openai"},
            {"id": "claude-sonnet-4.5",     "object": "model", "owned_by": "anthropic"},
            {"id": "claude-opus-4.7",       "object": "model", "owned_by": "anthropic"},
        ]
    }))
}

async fn chat_completions(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<ChatCompletionRequest>,
) -> Result<axum::response::Response, AppError> {
    if let Some(expected) = state.cfg.api_key.as_deref() {
        check_auth(&headers, expected)?;
    }

    if req.messages.is_empty() {
        return Err(AppError::BadRequest("messages must not be empty".into()));
    }
    if req.tools.is_some() {
        tracing::warn!(
            "request included tools[]; v1 always uses openhuman's prompt-guided fallback. tools field ignored."
        );
    }

    let model = state.cfg.resolve_model(req.model.as_str()).to_string();
    let request_id = format!("chatcmpl-{}", uuid::Uuid::new_v4().simple());
    let timeout = Duration::from_secs(state.cfg.request_timeout_secs);

    tracing::info!(
        request_id = %request_id,
        model_requested = %req.model,
        model_resolved = %model,
        msgs = req.messages.len(),
        stream = req.stream,
        "chat.completions"
    );

    if req.stream {
        return chat_completions_stream(state, model, request_id, req, timeout).await;
    }

    let started = std::time::Instant::now();
    let result = state
        .copilot
        .chat(&model, &req.messages, timeout)
        .await
        .map_err(|e| {
            let msg = format!("{e:#}");
            if msg.contains("timed out") {
                AppError::Timeout(state.cfg.request_timeout_secs)
            } else {
                AppError::Copilot(msg)
            }
        })?;
    let elapsed_ms = started.elapsed().as_millis();

    tracing::info!(
        request_id = %request_id,
        latency_ms = elapsed_ms as u64,
        chars = result.text.len(),
        "chat.completions ok"
    );

    let body = ChatCompletionResponse::new(request_id, model, result.text);
    Ok(Json(body).into_response())
}

async fn chat_completions_stream(
    state: AppState,
    model: String,
    request_id: String,
    req: ChatCompletionRequest,
    timeout: Duration,
) -> Result<axum::response::Response, AppError> {
    let rx = state
        .copilot
        .chat_stream(&model, &req.messages, timeout)
        .await
        .map_err(|e| AppError::Copilot(format!("{e:#}")))?;

    let model_for_stream = model.clone();
    let request_id_for_stream = request_id.clone();
    let started = std::time::Instant::now();

    // Prepend a role=assistant chunk (OpenAI convention) and append [DONE].
    let role_chunk = ChatCompletionChunk {
        id: request_id_for_stream.clone(),
        object: "chat.completion.chunk",
        created: now_secs(),
        model: model_for_stream.clone(),
        choices: vec![ChunkChoice {
            index: 0,
            delta: ChunkDelta {
                role: Some("assistant"),
                content: None,
            },
            finish_reason: None,
        }],
    };

    let stream = build_sse_stream(
        rx,
        request_id_for_stream,
        model_for_stream,
        role_chunk,
        started,
    );

    Ok(Sse::new(stream)
        .keep_alive(KeepAlive::default())
        .into_response())
}

fn build_sse_stream(
    mut rx: tokio::sync::mpsc::UnboundedReceiver<StreamItem>,
    request_id: String,
    model: String,
    initial: ChatCompletionChunk,
    started: std::time::Instant,
) -> impl Stream<Item = Result<Event, Infallible>> {
    async_stream::stream! {
        // Initial role chunk.
        if let Ok(json) = serde_json::to_string(&initial) {
            yield Ok(Event::default().data(json));
        }

        let mut total = 0usize;
        let mut had_error = false;
        while let Some(item) = rx.recv().await {
            match item {
                StreamItem::Delta(text) => {
                    total += text.len();
                    let chunk = ChatCompletionChunk {
                        id: request_id.clone(),
                        object: "chat.completion.chunk",
                        created: now_secs(),
                        model: model.clone(),
                        choices: vec![ChunkChoice {
                            index: 0,
                            delta: ChunkDelta {
                                role: None,
                                content: Some(text),
                            },
                            finish_reason: None,
                        }],
                    };
                    if let Ok(json) = serde_json::to_string(&chunk) {
                        yield Ok(Event::default().data(json));
                    }
                }
                StreamItem::Done => break,
                StreamItem::Error(e) => {
                    had_error = true;
                    let payload = json!({
                        "error": {
                            "type": "copilot_error",
                            "message": e,
                        }
                    });
                    yield Ok(Event::default().data(payload.to_string()));
                    break;
                }
            }
        }

        // Final chunk with finish_reason, unless we already sent an error frame.
        if !had_error {
            let final_chunk = ChatCompletionChunk {
                id: request_id.clone(),
                object: "chat.completion.chunk",
                created: now_secs(),
                model: model.clone(),
                choices: vec![ChunkChoice {
                    index: 0,
                    delta: ChunkDelta::default(),
                    finish_reason: Some("stop"),
                }],
            };
            if let Ok(json) = serde_json::to_string(&final_chunk) {
                yield Ok(Event::default().data(json));
            }
        }

        // OpenAI sentinel.
        yield Ok(Event::default().data("[DONE]"));

        tracing::info!(
            request_id = %request_id,
            latency_ms = started.elapsed().as_millis() as u64,
            chars = total,
            "chat.completions stream end"
        );
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn check_auth(headers: &HeaderMap, expected: &str) -> Result<(), AppError> {
    let Some(val) = headers.get(header::AUTHORIZATION) else {
        return Err(AppError::Unauthorized);
    };
    let Ok(s) = val.to_str() else {
        return Err(AppError::Unauthorized);
    };
    let Some(token) = s.strip_prefix("Bearer ") else {
        return Err(AppError::Unauthorized);
    };
    // Constant-time-ish equality. Plain == is fine for a single-user adapter,
    // but use a length check first to short-circuit obvious mismatches without
    // leaking timing via the comparison loop.
    if token.len() != expected.len() {
        return Err(AppError::Unauthorized);
    }
    let eq = token
        .as_bytes()
        .iter()
        .zip(expected.as_bytes().iter())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b));
    if eq == 0 {
        Ok(())
    } else {
        Err(AppError::Unauthorized)
    }
}
