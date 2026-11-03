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
    /// mdcast server rendering label PDFs, e.g. http://mdcast.services (unset = no PDF export)
    #[arg(long, env = "EVIDENCE_MDCAST_URL")]
    pub mdcast_url: Option<String>,
    /// Maximum size of a backup uploaded for restore through the web UI, in MiB (larger
    /// backups can be restored with `evidence ns import`)
    #[arg(long, env = "EVIDENCE_MAX_RESTORE_MB", default_value_t = 2048)]
    pub max_restore_mb: u64,
    /// Bearer token of the mdcast server
    #[arg(long, env = "EVIDENCE_MDCAST_TOKEN", hide_env_values = true)]
    pub mdcast_token: Option<String>,
}

impl ServeArgs {}

/// S3 bucket for attachments – Garage by default (region `garage`, path-style requests),
/// any S3-compatible storage works.
/// Without a bucket the attachments are disabled.
#[derive(Args, Clone, Debug)]
pub struct StorageArgs {
    /// Bucket name
    #[arg(long, env = "EVIDENCE_S3_BUCKET", global = true)]
    pub s3_bucket: Option<String>,
    /// Endpoint URL of an S3-compatible service (empty = AWS)
    #[arg(long, env = "EVIDENCE_S3_ENDPOINT", global = true)]
    pub s3_endpoint: Option<String>,
    #[arg(long, env = "EVIDENCE_S3_REGION", global = true, default_value = "garage")]
    pub s3_region: String,
    /// Access key (falls back to AWS_ACCESS_KEY_ID)
    #[arg(long, env = "EVIDENCE_S3_ACCESS_KEY_ID", global = true, hide_env_values = true)]
    pub s3_access_key_id: Option<String>,
    /// Secret key (falls back to AWS_SECRET_ACCESS_KEY)
    #[arg(long, env = "EVIDENCE_S3_SECRET_ACCESS_KEY", global = true, hide_env_values = true)]
    pub s3_secret_access_key: Option<String>,
    /// Key prefix inside the bucket (objects are stored as `<prefix>/<namespace>/devices/<id>/<uuid>`)
    #[arg(long, env = "EVIDENCE_S3_PREFIX", global = true, default_value = "")]
    pub s3_prefix: String,
    /// Virtual-hosted style requests (`bucket.endpoint`) instead of path style
    #[arg(long, env = "EVIDENCE_S3_VIRTUAL_HOSTED", global = true, default_value_t = false, action = clap::ArgAction::Set)]
    pub s3_virtual_hosted: bool,
    /// Maximum size of one uploaded file in MiB
    #[arg(long, env = "EVIDENCE_MAX_UPLOAD_MB", global = true, default_value_t = 50)]
    pub max_upload_mb: u64,
}
