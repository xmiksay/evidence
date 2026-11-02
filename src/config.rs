use clap::Args;

#[derive(Args, Clone, Debug)]
pub struct DbArgs {
    /// PostgreSQL connection string
    #[arg(
        long,
        env = "DATABASE_URL",
        global = true,
        default_value = "postgres://evidence:evidence@localhost:5432/evidence"
    )]
    pub database_url: String,
}

#[derive(Args, Clone, Debug)]
pub struct ServeArgs {
    /// Address to listen on
    #[arg(long, env = "EVIDENCE_BIND", default_value = "0.0.0.0:8080")]
    pub bind: String,
    /// Session lifetime in hours
    #[arg(long, env = "EVIDENCE_SESSION_HOURS", default_value_t = 12)]
    pub session_hours: i64,
    /// Take the request host from X-Forwarded-Host (only behind a trusted reverse proxy)
    #[arg(long, env = "EVIDENCE_TRUST_FORWARDED_HOST", default_value_t = false, action = clap::ArgAction::Set)]
    pub trust_forwarded_host: bool,
    /// Run pending migrations on start
    #[arg(long, env = "EVIDENCE_AUTO_MIGRATE", default_value_t = true, action = clap::ArgAction::Set)]
    pub auto_migrate: bool,
}

impl ServeArgs {}
