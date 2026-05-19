//! Thin wrapper over a long-lived `github_copilot_sdk::Client`. We spawn the
//! Copilot CLI once at process start and reuse it for every HTTP request.

use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use github_copilot_sdk::{Client as SdkClient, ClientOptions, CliProgram};

use crate::config::Config;
use crate::copilot::session::{ChatResult, StreamItem, run_chat, run_chat_stream};
use crate::openai::Message;

pub struct Client {
    inner: Arc<SdkClient>,
}

impl Client {
    pub async fn start(cfg: &Config) -> Result<Self> {
        let program = match cfg.copilot_cli_path.as_deref() {
            Some(path) => CliProgram::Path(PathBuf::from(path)),
            None => CliProgram::Resolve,
        };

        let mut options = ClientOptions::default();
        options.program = program;

        let sdk = SdkClient::start(options)
            .await
            .context("github_copilot_sdk::Client::start failed (is the copilot CLI installed and signed in?)")?;

        // Ping to confirm the CLI is responsive before we accept HTTP traffic.
        sdk.ping(Some("openhuman-copilot start"))
            .await
            .context("copilot CLI ping failed (sign in with `copilot` first)")?;

        Ok(Self {
            inner: Arc::new(sdk),
        })
    }

    /// One-shot chat completion. Runs a fresh SDK session per call.
    pub async fn chat(
        &self,
        model: &str,
        messages: &[Message],
        timeout: std::time::Duration,
    ) -> Result<ChatResult> {
        run_chat(self.inner.clone(), model, messages, timeout).await
    }

    /// Streaming chat completion. Returns a receiver of incremental events.
    pub async fn chat_stream(
        &self,
        model: &str,
        messages: &[Message],
        timeout: std::time::Duration,
    ) -> Result<tokio::sync::mpsc::UnboundedReceiver<StreamItem>> {
        run_chat_stream(self.inner.clone(), model, messages, timeout).await
    }

    /// Lightweight health check used by `/health`.
    pub async fn ping(&self) -> Result<()> {
        self.inner
            .ping(Some("openhuman-copilot health"))
            .await
            .map(|_| ())
            .context("copilot SDK ping failed")
    }

    /// Used at shutdown.
    pub async fn stop(&self) {
        // Cloning Arc; the underlying SDK client owns the CLI process.
        // stop() returns Result; we log but don't propagate.
        if let Err(e) = self.inner.stop().await {
            tracing::warn!("SDK client stop returned error: {e:#}");
        }
    }
}
