//! openhuman-copilot adapter — entrypoint.

mod config;
mod copilot;
mod error;
mod openai;
mod server;

use anyhow::Context;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    init_tracing();

    let cfg = config::Config::from_env().context("loading config from environment")?;
    tracing::info!(
        bind = %cfg.bind,
        default_model = %cfg.default_model,
        request_timeout_secs = cfg.request_timeout_secs,
        auth_enabled = cfg.api_key.is_some(),
        "starting openhuman-copilot adapter"
    );

    let copilot_client = copilot::Client::start(&cfg)
        .await
        .context("starting GitHub Copilot SDK client")?;

    let state = server::AppState {
        cfg: cfg.clone(),
        copilot: std::sync::Arc::new(copilot_client),
    };

    let app = server::router(state);
    let listener = tokio::net::TcpListener::bind(&cfg.bind)
        .await
        .with_context(|| format!("binding {}", cfg.bind))?;

    tracing::info!("listening on http://{}", cfg.bind);
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("axum serve")?;

    tracing::info!("shutdown complete");
    Ok(())
}

fn init_tracing() {
    let filter = EnvFilter::try_from_env("OPENHUMAN_COPILOT_LOG")
        .or_else(|_| EnvFilter::try_new("openhuman_copilot=info,tower_http=info,axum=info,warn"))
        .expect("valid default filter");

    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .compact()
        .init();
}

async fn shutdown_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    let mut term = signal(SignalKind::terminate()).expect("install SIGTERM handler");
    let mut intr = signal(SignalKind::interrupt()).expect("install SIGINT handler");
    tokio::select! {
        _ = term.recv() => tracing::info!("SIGTERM received"),
        _ = intr.recv() => tracing::info!("SIGINT received"),
    }
}
