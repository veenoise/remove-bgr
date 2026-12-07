use clap::Parser;
use removebgr_api::config::Config;
use removebgr_api::http::{build_router, AppState};
use removebgr_api::inference::OnnxRemover;
use removebgr_api::limiter::ConcurrencyGate;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() {
    let config = Config::parse().effective();
    init_tracing(config.log_json);

    tracing::info!(
        mode = if config.demo { "demo" } else { "production" },
        max_concurrent_jobs = config.max_concurrent_jobs,
        max_upload_bytes = config.max_upload_bytes,
        max_dimension = config.max_dimension,
        max_pixels = config.max_pixels,
        rate_limit_enabled = !config.disable_rate_limit,
        model_path = %config.model_path.display(),
        "starting removebgr-api"
    );

    let remover = OnnxRemover::load(
        &config.model_path,
        config.max_concurrent_jobs,
        config.ort_intra_threads,
        config.ort_inter_threads,
    )
    .expect("failed to initialize ONNX background remover");

    let gate = ConcurrencyGate::new(
        config.max_concurrent_jobs,
        config.max_queue_depth,
        config.queue_wait(),
    );

    let state = AppState::new(Arc::new(remover), Arc::new(gate), config.clone());
    let app = build_router(state, !config.disable_rate_limit);

    let addr: SocketAddr = format!("{}:{}", config.host, config.port)
        .parse()
        .expect("invalid host:port bind address");

    let listener = TcpListener::bind(addr)
        .await
        .expect("failed to bind TCP listener");
    tracing::info!(%addr, "listening");

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    .expect("server exited with error");
}

fn init_tracing(json: bool) {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    if json {
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .json()
            .init();
    } else {
        tracing_subscriber::fmt().with_env_filter(filter).init();
    }
}

async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }

    tracing::info!("shutdown signal received, draining active requests");
}
