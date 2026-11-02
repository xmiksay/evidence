mod api;
mod auth;
mod cli;
mod config;
mod entity;
mod error;
mod labels;
mod mcp;
mod migration;
mod numbering;
mod params;
mod service;
mod state;
mod web;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use clap::Parser;
use sea_orm::{ConnectOptions, Database, DatabaseConnection};
use sea_orm_migration::MigratorTrait;
use tokio::sync::Mutex;
use tower_http::trace::TraceLayer;

use crate::cli::{Cli, Command};
use crate::config::ServeArgs;
use crate::state::AppState;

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
        Command::Serve(args) => serve(db, args).await,
        other => cli::run(db, other).await,
    }
}

async fn serve(db: DatabaseConnection, args: ServeArgs) -> anyhow::Result<()> {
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
        .fallback(web::serve)
        .layer(TraceLayer::new_for_http())
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(&args.bind).await?;
    tracing::info!(bind = %args.bind, "evidence listening");
    axum::serve(listener, app).with_graceful_shutdown(shutdown()).await?;
    Ok(())
}

async fn shutdown() {
    let _ = tokio::signal::ctrl_c().await;
}
