//! Standalone self-hosted HTTP server for Decision Guardrail.

mod app;
mod config_reload;
mod telemetry;

use std::path::PathBuf;
use std::process::ExitCode;
use std::str::FromStr;
use std::sync::Arc;

use guardrail_core::{ApiKey, ProviderKind};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

use crate::app::{build_http_client, build_router, AppState, ServerConfig};
use crate::config_reload::PolicyStore;
use crate::telemetry::LangfuseConfig;

#[tokio::main]
async fn main() -> ExitCode {
    init_tracing();

    if let Err(err) = run().await {
        tracing::error!(error = %err, "guardrail-server exited with error");
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let host = read_non_empty_env("HOST").unwrap_or_else(|| "0.0.0.0".to_owned());
    let port_raw = read_non_empty_env("PORT").unwrap_or_else(|| "8080".to_owned());
    let port: u16 = port_raw
        .parse()
        .map_err(|e| format!("invalid PORT '{port_raw}': {e}"))?;

    let policy_path = PathBuf::from(
        read_non_empty_env("POLICY_PATH").unwrap_or_else(|| "config/policies.toml".to_owned()),
    );
    let static_dir = read_non_empty_env("STATIC_DIR").map(PathBuf::from);

    let default_api_key = read_non_empty_env("DECISION_API_KEY").and_then(ApiKey::new);
    let default_provider = match read_non_empty_env("PROVIDER") {
        Some(raw) => {
            ProviderKind::from_str(&raw).map_err(|e| format!("invalid PROVIDER '{raw}': {e}"))?
        }
        None => {
            if default_api_key.is_some() {
                ProviderKind::SystemOne
            } else {
                ProviderKind::Mock
            }
        }
    };
    let default_model = read_non_empty_env("MODEL");
    let default_base_url = read_non_empty_env("DECISION_BASE_URL");

    let policy_store = PolicyStore::load(&policy_path)?;
    let _watcher = match policy_store.start_watcher() {
        Ok(w) => Some(w),
        Err(err) => {
            tracing::warn!(error = %err, "policy hot-reload watcher disabled");
            None
        }
    };

    let policy_version = policy_store.snapshot().version.clone();
    let http_client = build_http_client()?;
    let langfuse = LangfuseConfig::from_env().map(Arc::new);
    let langfuse_enabled = langfuse.is_some();

    let state = AppState::new(
        policy_store,
        http_client,
        ServerConfig {
            default_provider,
            default_model,
            default_base_url,
            default_api_key,
            ..ServerConfig::default()
        },
        langfuse,
    );

    let router = build_router(state, static_dir.as_deref());
    let addr = format!("{host}:{port}");
    let listener = TcpListener::bind(&addr).await?;

    tracing::info!(
        addr = %addr,
        provider = %default_provider,
        policy_path = %policy_path.display(),
        policy_version = %policy_version,
        static_dir = ?static_dir.as_ref().map(|p| p.display().to_string()),
        langfuse_enabled = langfuse_enabled,
        "listening for Decision Guardrail requests"
    );

    axum::serve(listener, router)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("guardrail_server=info,tower_http=info"));
    let _ = tracing_subscriber::fmt().with_env_filter(filter).try_init();
}

fn read_non_empty_env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };

    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut sig) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            sig.recv().await;
        } else {
            std::future::pending::<()>().await;
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }

    tracing::info!("shutdown signal received, draining connections");
}
