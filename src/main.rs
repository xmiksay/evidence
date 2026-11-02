mod api;
mod auth;
mod cli;
mod config;
mod entity;
mod error;
mod export;
mod labels;
mod mcp;
mod migration;
mod numbering;
mod params;
mod service;
mod state;
mod storage;
mod web;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use clap::Parser;
use sea_orm::{ConnectOptions, ConnectionTrait, Database, DatabaseConnection};
use sea_orm_migration::MigratorTrait;
use tokio::sync::Mutex;
use tower_http::trace::TraceLayer;

use crate::cli::{Cli, Command};
use crate::config::ServeArgs;
use crate::state::AppState;

/// Release version baked in by the image build (`2026.11.1`, `master-20261102-172245-…`),
/// otherwise the crate version.
pub const VERSION: &str = match option_env!("EVIDENCE_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,sqlx=warn,sea_orm=warn".into()),
        )
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();
    let mut opts = ConnectOptions::new(&cli.db.database_url);
    opts.sqlx_logging(false).max_connections(20);
    let db = Database::connect(opts).await?;

    match cli.command {
        Command::Serve(args) => serve(db, args, storage::Storage::from_args(&cli.storage)?).await,
        other => cli::run(db, storage::Storage::from_args(&cli.storage)?, other).await,
    }
}

async fn serve(db: DatabaseConnection, args: ServeArgs, storage: Option<storage::Storage>) -> anyhow::Result<()> {
    if storage.is_none() {
        tracing::warn!("EVIDENCE_S3_BUCKET not set, attachments are disabled");
    }
    if args.auto_migrate {
        migration::Migrator::up(&db, None).await?;
    }
    let http = openidconnect::reqwest::ClientBuilder::new()
        // OIDC: following redirects would open the client to SSRF
        .redirect(openidconnect::reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .build()?;
    let state = AppState {
        db: db.clone(),
        config: Arc::new(args.clone()),
        http,
        oidc_meta: Arc::new(Mutex::new(HashMap::new())),
        storage,
        mdcast: export::Mdcast::from_config(args.mdcast_url.as_deref(), args.mdcast_token.as_deref())?.map(Arc::new),
    };

    // housekeeping: expired sessions and unfinished login flows
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(600));
        loop {
            tick.tick().await;
            if let Err(e) = auth::session::purge_expired(&db).await {
                tracing::warn!(error = %e, "session purge failed");
            }
            if let Err(e) = auth::flows::purge_expired(&db).await {
                tracing::warn!(error = %e, "flow purge failed");
            }
        }
    });

    let app = api::router(state.clone())
        // probes for Kubernetes; outside the domain → namespace resolution
        .route("/healthz", get(|| async { "ok" }))
        .route("/readyz", get(readyz))
        .fallback(web::serve)
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(&args.bind).await?;
    tracing::info!(bind = %args.bind, version = VERSION, "evidence listening");
    axum::serve(listener, app).with_graceful_shutdown(shutdown()).await?;
    Ok(())
}

/// Ready when the database answers (quickly – probes have short timeouts).
async fn readyz(State(state): State<AppState>) -> (StatusCode, &'static str) {
    let check = tokio::time::timeout(Duration::from_secs(2), state.db.execute_unprepared("SELECT 1")).await;
    match check {
        Ok(Ok(_)) => (StatusCode::OK, "ok"),
        Ok(Err(e)) => {
            tracing::warn!(error = %e, "readiness check failed");
            (StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
        }
        Err(_) => {
            tracing::warn!("readiness check timed out");
            (StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
        }
    }
}

/// Ctrl-C locally, SIGTERM from Kubernetes on pod shutdown.
async fn shutdown() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {}
        _ = term => {}
    }
    tracing::info!("shutting down");
}
