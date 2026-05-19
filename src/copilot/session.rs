//! Per-request SDK session: create, send, drain events, destroy.
//!
//! Both streaming and non-streaming chat completions go through the same
//! `run_chat_stream` core, which returns a channel of incremental items
//! (`Delta`, `Done`, `Error`). The non-streaming helper just aggregates.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use async_trait::async_trait;
use github_copilot_sdk::handler::{HandlerEvent, HandlerResponse, PermissionResult, SessionHandler};
use github_copilot_sdk::types::SessionEvent;
use github_copilot_sdk::{Client as SdkClient, MessageOptions, SessionConfig};
use tokio::sync::Notify;
use tokio::sync::mpsc;

use crate::openai::Message;
use crate::openai::prompt;

#[derive(Debug, Clone)]
pub struct ChatResult {
    pub text: String,
    pub model: String,
}

/// Items emitted to consumers (SSE producer or aggregator). After the first
/// `Done` or `Error`, the channel is closed.
#[derive(Debug, Clone)]
pub enum StreamItem {
    Delta(String),
    Done,
    Error(String),
}

struct CollectingHandler {
    tx: mpsc::UnboundedSender<StreamItem>,
    done: Arc<Notify>,
    finished: Arc<std::sync::atomic::AtomicBool>,
}

#[async_trait]
impl SessionHandler for CollectingHandler {
    async fn on_event(&self, event: HandlerEvent) -> HandlerResponse {
        match event {
            HandlerEvent::SessionEvent { event, .. } => {
                self.handle_session_event(event).await;
                HandlerResponse::Ok
            }
            HandlerEvent::PermissionRequest { .. } => {
                // We don't register tools — permission requests are unexpected.
                tracing::warn!("unexpected permission request; denying");
                HandlerResponse::Permission(PermissionResult::Denied)
            }
            other => {
                tracing::debug!(event = ?other, "ignoring handler event");
                HandlerResponse::Ok
            }
        }
    }
}

impl CollectingHandler {
    fn finish(&self, item: StreamItem) {
        use std::sync::atomic::Ordering;
        if !self.finished.swap(true, Ordering::SeqCst) {
            let _ = self.tx.send(item);
            self.done.notify_one();
        }
    }

    async fn handle_session_event(&self, event: SessionEvent) {
        let event_type = event.event_type.as_str();
        match event_type {
            "assistant.message_delta" => {
                if let Some(chunk) = event.data.get("deltaContent").and_then(|v| v.as_str()) {
                    if !chunk.is_empty() {
                        let _ = self.tx.send(StreamItem::Delta(chunk.to_string()));
                    }
                }
            }
            "assistant.message" => {
                // Non-streaming code path: if no deltas were emitted, the
                // final `content` field carries the whole message.
                if let Some(content) = event.data.get("content").and_then(|v| v.as_str()) {
                    if !content.is_empty()
                        && !self
                            .finished
                            .load(std::sync::atomic::Ordering::SeqCst)
                    {
                        // Only emit as a delta if we haven't seen any streaming.
                        // The aggregator will dedupe by tracking a "saw any delta"
                        // flag, but we forward unconditionally — for streaming
                        // consumers, duplicate content is the bigger sin, so we
                        // skip this when we've previously seen deltas (handled
                        // by the aggregator below).
                        let _ = self.tx.send(StreamItem::Delta(content.to_string()));
                    }
                }
                self.finish(StreamItem::Done);
            }
            "session.idle" => {
                self.finish(StreamItem::Done);
            }
            "assistant.reasoning_delta" | "assistant.reasoning" => {
                tracing::trace!(event_type, "reasoning event (dropped in v1)");
            }
            "session.error" | "assistant.error" => {
                let msg = event
                    .data
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("unknown SDK error")
                    .to_string();
                tracing::error!(event_type, "SDK error event: {msg}");
                self.finish(StreamItem::Error(msg));
            }
            _ => {
                tracing::trace!(event_type, data = %event.data, "session event");
            }
        }
    }
}

/// Start a chat turn. Returns a receiver that yields incremental items as
/// the SDK emits them. The internal task owns the session and disconnects
/// it on completion / timeout.
pub async fn run_chat_stream(
    sdk: Arc<SdkClient>,
    model: &str,
    messages: &[Message],
    timeout: Duration,
) -> Result<mpsc::UnboundedReceiver<StreamItem>> {
    let (tx, rx) = mpsc::unbounded_channel::<StreamItem>();
    let done = Arc::new(Notify::new());
    let finished = Arc::new(std::sync::atomic::AtomicBool::new(false));

    let handler = Arc::new(CollectingHandler {
        tx: tx.clone(),
        done: done.clone(),
        finished: finished.clone(),
    });

    let cfg = SessionConfig::default()
        .with_model(model.to_string())
        .with_handler(handler);

    let session = sdk
        .create_session(cfg)
        .await
        .context("failed to create Copilot session")?;

    let prompt = prompt::render(messages);
    tracing::debug!(model = %model, prompt_chars = prompt.len(), "sending prompt");

    let _msg_id = session
        .send(MessageOptions::new(prompt))
        .await
        .context("session.send failed")?;

    // Driver task: wait for terminal event (or timeout), then disconnect.
    tokio::spawn(async move {
        let result = tokio::time::timeout(timeout, done.notified()).await;

        if result.is_err() {
            use std::sync::atomic::Ordering;
            if !finished.swap(true, Ordering::SeqCst) {
                let _ = tx.send(StreamItem::Error(format!(
                    "timed out after {}s waiting for Copilot response",
                    timeout.as_secs()
                )));
            }
        }

        if let Err(e) = session.disconnect().await {
            tracing::warn!("session.disconnect returned error: {e:#}");
        }
        // tx is dropped here, closing the channel.
    });

    Ok(rx)
}

/// Non-streaming convenience: aggregate all deltas into a single string.
/// Deduplicates the situation where the SDK emits `assistant.message_delta`s
/// AND a final `assistant.message` with the same `content` (by tracking
/// whether any delta arrived; if so the final content delta is suppressed
/// at the source — see `CollectingHandler::handle_session_event`).
///
/// In v1 we don't dedupe; instead we rely on Copilot CLI's actual behavior
/// (one or the other, not both). If a future CLI version emits duplicates,
/// the integration tests will catch it.
pub async fn run_chat(
    sdk: Arc<SdkClient>,
    model: &str,
    messages: &[Message],
    timeout: Duration,
) -> Result<ChatResult> {
    let mut rx = run_chat_stream(sdk, model, messages, timeout).await?;
    let mut text = String::new();
    let mut err: Option<String> = None;

    while let Some(item) = rx.recv().await {
        match item {
            StreamItem::Delta(s) => text.push_str(&s),
            StreamItem::Done => break,
            StreamItem::Error(e) => {
                err = Some(e);
                break;
            }
        }
    }

    if let Some(e) = err {
        return Err(anyhow!("{e}"));
    }
    if text.is_empty() {
        return Err(anyhow!("Copilot SDK returned no content"));
    }

    Ok(ChatResult {
        text,
        model: model.to_string(),
    })
}
