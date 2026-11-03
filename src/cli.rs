use std::io::Read;
use std::path::PathBuf;
use uuid::Uuid;

use clap::{Args, Parser, Subcommand};
use sea_orm::DatabaseConnection;
use sea_orm_migration::MigratorTrait;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::auth::pat;
use crate::config::{DbArgs, ServeArgs, StorageArgs};
use crate::error::{AppError, AppResult};
use crate::migration::Migrator;
use crate::service::{
    self, Ctx, attachments, comments, counters, customers, device_types, devices, idps, namespaces, tags, templates,
    users,
};
use crate::storage::Storage;

#[derive(Parser)]
#[command(
    name = "evidence",
    version = crate::VERSION,
    about = "Evidence výroby – zařízení, typy, počítadla, štítky"
)]
pub struct Cli {
    #[command(flatten)]
    pub db: DbArgs,
    #[command(flatten)]
    pub storage: StorageArgs,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Start the HTTP server (REST API + embedded web UI)
    Serve(ServeArgs),
    /// Database migrations
    #[command(subcommand)]
    Migrate(MigrateCmd),
    /// Namespaces (tenants)
    #[command(subcommand)]
    Ns(NsCmd),
    /// Users of a namespace
    User(Scoped<UserCmd>),
    /// OIDC identity providers of a namespace
    Idp(Scoped<IdpCmd>),
    /// Customers
    Customer(Scoped<CustomerCmd>),
    /// Tags
    Tag(Scoped<TagCmd>),
    /// Personal access tokens (Bearer for the REST API and MCP)
    Token(Scoped<TokenCmd>),
    /// Counters that number devices (shared by device types)
    Counter(Scoped<CounterCmd>),
    /// Device types
    Type(Scoped<TypeCmd>),
    /// Label templates
    Template(Scoped<TemplateCmd>),
    /// Devices
    Device(Scoped<DeviceCmd>),
    /// Comments of devices (markdown)
    Comment(Scoped<CommentCmd>),
    /// Attachments of devices (stored in S3)
    Attachment(Scoped<AttachmentCmd>),
    /// Audit log
    Audit {
        #[arg(long, env = "EVIDENCE_NS")]
        ns: String,
        #[arg(long)]
        entity: Option<String>,
        #[arg(long)]
        id: Option<Uuid>,
        #[arg(long, default_value_t = 50)]
        limit: u64,
    },
}

#[derive(Args)]
pub struct Scoped<T: Subcommand> {
    /// Namespace slug
    #[arg(long, env = "EVIDENCE_NS")]
    ns: String,
    #[command(subcommand)]
    cmd: T,
}

#[derive(Subcommand)]
pub enum MigrateCmd {
    /// Apply pending migrations
    Up,
    /// Roll back migrations
    Down {
        #[arg(short, default_value_t = 1)]
        n: u32,
    },
    /// Show migration status
    Status,
    /// Drop everything and migrate from scratch
    Fresh {
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
pub enum NsCmd {
    List,
    Create {
        slug: String,
        name: String,
        /// Domain of the namespace, e.g. https://vyroba.acme.cz (http://localhost:8080 for dev)
        #[arg(long)]
        url: String,
    },
    /// Change namespace settings
    Set {
        slug: String,
        /// Domain of the namespace. Changing it invalidates passkeys and IdP redirect URIs.
        #[arg(long)]
        url: Option<String>,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        local_login: Option<bool>,
        #[arg(long)]
        local_require_mfa: Option<bool>,
    },
    /// Back up the namespace's data (devices, types, counters, … and attachment files) to a zip;
    /// users, IdPs and credentials are not included
    Export {
        slug: String,
        /// Output file
        #[arg(short, long)]
        output: PathBuf,
        /// Also write the audit log (archive only, a restore ignores it)
        #[arg(long)]
        with_audit: bool,
    },
    /// Restore a backup into the namespace: its current data is REPLACED by the backup
    /// (users, settings and the audit log stay); prints a report of the checks
    Import {
        slug: String,
        /// Backup zip
        file: PathBuf,
        /// Only check the backup and print what would change
        #[arg(long)]
        dry_run: bool,
        /// Confirm replacing the namespace's data
        #[arg(long)]
        yes: bool,
        /// Give every row a fresh id (needed to restore next to the source namespace on the
        /// same instance)
        #[arg(long)]
        new_ids: bool,
    },
}

#[derive(Subcommand)]
pub enum UserCmd {
    List,
    /// Create a user; without --password-stdin a random password is generated and printed
    Create {
        username: String,
        #[arg(long, default_value = "viewer")]
        role: String,
        #[arg(long)]
        email: Option<String>,
        #[arg(long, default_value = "")]
        display_name: String,
        /// Read the password from stdin
        #[arg(long)]
        password_stdin: bool,
        /// Create without a password (IdP-only account)
        #[arg(long, conflicts_with = "password_stdin")]
        no_password: bool,
    },
    /// Set a new password (random when --password-stdin is not given)
    Passwd {
        username: String,
        #[arg(long)]
        password_stdin: bool,
    },
    SetRole {
        username: String,
        role: String,
    },
    Disable {
        username: String,
    },
    Enable {
        username: String,
    },
    /// Remove TOTP, recovery codes and passkeys
    ResetMfa {
        username: String,
    },
    /// Link an IdP subject (`sub` claim) to a user
    LinkIdp {
        username: String,
        idp: String,
        subject: String,
    },
    Delete {
        username: String,
    },
}

#[derive(Subcommand)]
pub enum IdpCmd {
    List,
    Add {
        #[arg(long)]
        slug: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        issuer: String,
        #[arg(long)]
        client_id: String,
        #[arg(long, env = "EVIDENCE_IDP_SECRET")]
        client_secret: Option<String>,
        #[arg(long, default_value = "openid email profile")]
        scopes: String,
        #[arg(long, default_value = "preferred_username")]
        username_claim: String,
        #[arg(long)]
        auto_provision: bool,
        #[arg(long, default_value = "viewer")]
        default_role: String,
        #[arg(long)]
        require_mfa: bool,
    },
    Enable {
        slug: String,
    },
    Disable {
        slug: String,
    },
    Rm {
        slug: String,
    },
}

#[derive(Subcommand)]
pub enum CustomerCmd {
    List {
        #[arg(long)]
        q: Option<String>,
    },
    /// Create or update a customer (by code)
    Put {
        #[arg(long)]
        code: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        ico: Option<String>,
        #[arg(long)]
        dic: Option<String>,
        #[arg(long, default_value = "")]
        address: String,
        #[arg(long)]
        contact_person: Option<String>,
        #[arg(long)]
        email: Option<String>,
        #[arg(long)]
        phone: Option<String>,
        #[arg(long, default_value = "")]
        note: String,
        #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
        active: bool,
    },
    Delete {
        code: String,
    },
}

#[derive(Subcommand)]
pub enum TagCmd {
    List,
    /// Create or update a tag (by name)
    Put {
        name: String,
        #[arg(long, default_value = "#64748b")]
        color: String,
    },
    Delete {
        name: String,
    },
}

#[derive(Subcommand)]
pub enum TokenCmd {
    List,
    /// Create a token for a user; the secret is printed once
    Create {
        #[arg(long)]
        user: String,
        #[arg(long)]
        name: String,
        /// read | write
        #[arg(long, default_value = "read")]
        scope: String,
        /// Expiry in days (default: no expiry)
        #[arg(long)]
        days: Option<i64>,
    },
    Revoke {
        id: Uuid,
    },
}

#[derive(Subcommand)]
pub enum CounterCmd {
    List,
    Create {
        name: String,
        /// Restart numbering every year
        #[arg(long)]
        yearly: bool,
        /// Restart numbering for every customer
        #[arg(long)]
        per_customer: bool,
    },
    /// Set the last issued number of a counter period (0 = restart from 1)
    SetValue {
        /// Counter name
        name: String,
        value: i64,
        /// Year (yearly counters)
        #[arg(long)]
        year: Option<i32>,
        /// Customer code (per-customer counters)
        #[arg(long)]
        customer: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum TypeCmd {
    List,
    Show {
        code: String,
    },
    /// Create or replace a device type
    Put {
        #[arg(long)]
        code: String,
        #[arg(long)]
        name: String,
        #[arg(long, default_value = "")]
        description: String,
        /// Number pattern, e.g. "A{YYYY}{seq:03}"
        #[arg(long)]
        pattern: String,
        /// Counter (by name); without it the type gets a new counter named after it
        #[arg(long)]
        counter: Option<String>,
        /// The new counter restarts every year
        #[arg(long, conflicts_with = "counter")]
        yearly: bool,
        /// The new counter numbers every customer separately
        #[arg(long, conflicts_with = "counter")]
        per_customer: bool,
        /// JSON file with the params schema (array of param definitions)
        #[arg(long)]
        params: Option<PathBuf>,
        /// Allowed parent type codes (comma separated)
        #[arg(long, value_delimiter = ',')]
        parents: Vec<String>,
        /// Template names (comma separated), the first one is the default
        #[arg(long, value_delimiter = ',')]
        templates: Vec<String>,
    },
    /// Number the next device of the type would get (nothing is consumed)
    Next {
        code: String,
        /// Customer code
        #[arg(long)]
        customer: Option<String>,
    },
    Delete {
        code: String,
    },
}

#[derive(Subcommand)]
pub enum TemplateCmd {
    List,
    /// Create or replace a template from a file
    Put {
        #[arg(long)]
        name: String,
        /// svg | html
        #[arg(long, default_value = "svg")]
        format: String,
        #[arg(long)]
        file: PathBuf,
        #[arg(long)]
        width_mm: Option<f64>,
        #[arg(long)]
        height_mm: Option<f64>,
    },
    Delete {
        name: String,
    },
}

#[derive(Subcommand)]
pub enum DeviceCmd {
    List {
        #[arg(long)]
        q: Option<String>,
        /// Type code
        #[arg(long = "type")]
        type_code: Option<String>,
        #[arg(long, default_value_t = 100)]
        limit: u64,
    },
    Show {
        number: String,
    },
    Create {
        /// Type code
        #[arg(long = "type")]
        type_code: String,
        /// Parent device number
        #[arg(long)]
        parent: Option<String>,
        /// Customer code (default: the parent's customer, "" = none)
        #[arg(long)]
        customer: Option<String>,
        /// Tag name (repeatable)
        #[arg(long = "tag")]
        tags: Vec<String>,
        #[arg(long, default_value = "")]
        description: String,
        /// key=value (value parsed as JSON when possible)
        #[arg(long = "param", short = 'p')]
        params: Vec<String>,
    },
    Update {
        number: String,
        /// Override the device number (must stay unique)
        #[arg(long)]
        new_number: Option<String>,
        /// Parent device number ("" = no parent)
        #[arg(long)]
        parent: Option<String>,
        /// Customer code ("" = none)
        #[arg(long)]
        customer: Option<String>,
        /// Add a tag (repeatable)
        #[arg(long = "tag")]
        tags: Vec<String>,
        /// Remove a tag (repeatable)
        #[arg(long = "untag")]
        untags: Vec<String>,
        #[arg(long)]
        description: Option<String>,
        /// key=value, key= removes the value
        #[arg(long = "param", short = 'p')]
        params: Vec<String>,
    },
    Delete {
        number: String,
    },
    /// Render the label
    Label {
        number: String,
        /// Template name (default: the type's default template)
        #[arg(long)]
        template: Option<String>,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Device tree as mermaid source or SVG
    Graph {
        number: String,
        #[arg(long)]
        tree: bool,
        #[arg(long)]
        svg: bool,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
pub enum CommentCmd {
    /// Comments of a device with their attachments
    List { number: String },
    /// Add a comment; without TEXT it is read from stdin
    Add { number: String, text: Option<String> },
    /// Replace the text of a comment; without TEXT it is read from stdin
    Edit { id: Uuid, text: Option<String> },
    /// Delete a comment together with its attachments
    Delete { id: Uuid },
}

#[derive(Subcommand)]
pub enum AttachmentCmd {
    /// All attachments of a device (also those of its comments)
    List {
        number: String,
    },
    /// Upload files to a device
    Upload {
        number: String,
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Attach to this comment of the device
        #[arg(long)]
        comment: Option<Uuid>,
    },
    /// Download an attachment (stdout without --output)
    Download {
        id: Uuid,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    Delete {
        id: Uuid,
    },
}

fn print<T: Serialize>(v: &T) {
    println!("{}", serde_json::to_string_pretty(v).expect("serializable"));
}

fn actor() -> String {
    format!("cli:{}", std::env::var("USER").unwrap_or_else(|_| "unknown".into()))
}

async fn ctx(db: &DatabaseConnection, storage: &Option<Storage>, ns: &str) -> AppResult<Ctx> {
    Ok(Ctx {
        db: db.clone(),
        ns: namespaces::by_slug(db, ns).await?,
        actor: actor(),
        user_id: None,
        storage: storage.clone(),
    })
}

fn read_password(from_stdin: bool) -> anyhow::Result<(String, bool)> {
    if from_stdin {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s)?;
        Ok((s.trim_end_matches(['\r', '\n']).to_string(), false))
    } else {
        Ok((crate::auth::session::random_token()[..20].to_string(), true))
    }
}

fn parse_params(items: &[String], base: Map<String, Value>) -> anyhow::Result<Value> {
    let mut m = base;
    for it in items {
        let (k, v) = it
            .split_once('=')
            .ok_or_else(|| anyhow::anyhow!("parametr musí být ve tvaru klíč=hodnota: {it}"))?;
        if v.is_empty() {
            m.remove(k);
        } else {
            m.insert(
                k.to_string(),
                serde_json::from_str(v).unwrap_or_else(|_| Value::String(v.into())),
            );
        }
    }
    Ok(Value::Object(m))
}

fn write_out(path: Option<PathBuf>, s: &str) -> anyhow::Result<()> {
    match path {
        Some(p) => Ok(std::fs::write(p, s)?),
        None => {
            println!("{s}");
            Ok(())
        }
    }
}

async fn user_by_name(ctx: &Ctx, username: &str) -> AppResult<crate::entity::user::Model> {
    users::by_username(&ctx.db, ctx.ns_id(), username)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("uživatel {username} nenalezen")))
}

fn user_input(u: &crate::entity::user::Model) -> users::UserInput {
    users::UserInput {
        username: u.username.clone(),
        email: u.email.clone(),
        display_name: u.display_name.clone(),
        role: u.role.clone(),
        active: u.active,
        password: None,
    }
}

async fn type_by_code(ctx: &Ctx, code: &str) -> AppResult<device_types::DeviceTypeDto> {
    device_types::list(ctx)
        .await?
        .into_iter()
        .find(|t| t.code == code)
        .ok_or_else(|| AppError::NotFound(format!("typ {code} nenalezen")))
}

async fn template_by_name(ctx: &Ctx, name: &str) -> AppResult<templates::TemplateDto> {
    templates::list(ctx)
        .await?
        .into_iter()
        .find(|t| t.name == name)
        .ok_or_else(|| AppError::NotFound(format!("šablona {name} nenalezena")))
}

async fn idp_by_slug(ctx: &Ctx, slug: &str) -> AppResult<crate::entity::identity_provider::Model> {
    let dto = idps::list(ctx)
        .await?
        .into_iter()
        .find(|i| i.slug == slug)
        .ok_or_else(|| AppError::NotFound(format!("IdP {slug} nenalezen")))?;
    idps::find(&ctx.db, ctx, dto.id).await
}

fn idp_input(m: &crate::entity::identity_provider::Model) -> idps::IdpInput {
    idps::IdpInput {
        slug: m.slug.clone(),
        name: m.name.clone(),
        issuer_url: m.issuer_url.clone(),
        client_id: m.client_id.clone(),
        client_secret: None,
        scopes: m.scopes.clone(),
        username_claim: m.username_claim.clone(),
        auto_provision: m.auto_provision,
        default_role: m.default_role.clone(),
        require_mfa: m.require_mfa,
        enabled: m.enabled,
    }
}

/// Turns an AppError into a readable CLI error, including field details.
fn cli_err(e: AppError) -> anyhow::Error {
    match e {
        AppError::Validation { message, fields } if !fields.values().all(|v| message.contains(v.as_str())) => {
            let details: Vec<String> = fields.iter().map(|(k, v)| format!("  {k}: {v}")).collect();
            anyhow::anyhow!("{message}\n{}", details.join("\n"))
        }
        AppError::Db(e) => anyhow::anyhow!("databáze: {e}"),
        AppError::Internal(e) => e,
        e => anyhow::anyhow!("{e}"),
    }
}

pub async fn run(db: DatabaseConnection, storage: Option<Storage>, command: Command) -> anyhow::Result<()> {
    run_inner(db, storage, command).await.map_err(cli_err)
}

async fn run_inner(db: DatabaseConnection, storage: Option<Storage>, command: Command) -> AppResult<()> {
    match command {
        Command::Serve(_) => unreachable!("handled in main"),
        Command::Migrate(cmd) => match cmd {
            MigrateCmd::Up => Migrator::up(&db, None).await?,
            MigrateCmd::Down { n } => Migrator::down(&db, Some(n)).await?,
            MigrateCmd::Status => Migrator::status(&db).await?,
            MigrateCmd::Fresh { yes } => {
                if !yes {
                    return Err(AppError::BadRequest(
                        "smaže všechna data – potvrďte přepínačem --yes".into(),
                    ));
                }
                Migrator::fresh(&db).await?
            }
        },
        Command::Ns(cmd) => match cmd {
            NsCmd::List => print(&namespaces::list(&db).await?),
            NsCmd::Create { slug, name, url } => print(&namespaces::create(&db, &slug, &name, &url).await?),
            NsCmd::Set {
                slug,
                url,
                name,
                local_login,
                local_require_mfa,
            } => {
                if let Some(u) = url.as_deref() {
                    namespaces::set_public_url(&db, &slug, u).await?;
                }
                let ctx = ctx(&db, &storage, &slug).await?;
                let cur = namespaces::Settings::from(&ctx.ns);
                let s = namespaces::Settings {
                    name: name.unwrap_or(cur.name),
                    local_login_enabled: local_login.unwrap_or(cur.local_login_enabled),
                    local_require_mfa: local_require_mfa.unwrap_or(cur.local_require_mfa),
                    public_url: String::new(),
                };
                print(&namespaces::update_settings(&ctx, s).await?);
            }
            NsCmd::Export {
                slug,
                output,
                with_audit,
            } => {
                let ctx = ctx(&db, &storage, &slug).await?;
                // written next to the target and renamed, so a failed export leaves no partial file
                let dir = output
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or(std::path::Path::new("."));
                let tmp =
                    tempfile::NamedTempFile::new_in(dir).map_err(|e| anyhow::anyhow!("{}: {e}", dir.display()))?;
                let manifest = service::backup::export(&ctx, with_audit, tmp.as_file()).await?;
                tmp.persist(&output)
                    .map_err(|e| anyhow::anyhow!("{}: {e}", output.display()))?;
                if !manifest.missing_files.is_empty() {
                    eprintln!(
                        "varování: {} příloh chybí v úložišti a v záloze nejsou",
                        manifest.missing_files.len()
                    );
                }
                print(&manifest);
            }
            NsCmd::Import {
                slug,
                file,
                dry_run,
                yes,
                new_ids,
            } => {
                let ctx = ctx(&db, &storage, &slug).await?;
                let dry_run = dry_run || !yes;
                let report = service::backup::restore(
                    &ctx,
                    std::fs::File::open(&file).map_err(|e| anyhow::anyhow!("{}: {e}", file.display()))?,
                    dry_run,
                    new_ids,
                )
                .await?;
                print(&report);
                if !report.problems.is_empty() {
                    return Err(AppError::validation(format!(
                        "záloha nejde obnovit: {}",
                        report.problems.join("; ")
                    )));
                }
                if !yes && !report.restored {
                    eprintln!("jen kontrola – data namespace {slug} nahradíte přidáním --yes");
                }
            }
        },
        Command::User(Scoped { ns, cmd }) => {
            let ctx = ctx(&db, &storage, &ns).await?;
            match cmd {
                UserCmd::List => print(&users::list(&ctx).await?),
                UserCmd::Create {
                    username,
                    role,
                    email,
                    display_name,
                    password_stdin,
                    no_password,
                } => {
                    let (password, generated) = if no_password {
                        (String::new(), false)
                    } else {
                        read_password(password_stdin)?
                    };
                    let u = users::create(
                        &ctx,
                        users::UserInput {
                            username,
                            email,
                            display_name,
                            role,
                            active: true,
                            password: Some(password.clone()).filter(|p| !p.is_empty()),
                        },
                    )
                    .await?;
                    print(&u);
                    if generated {
                        eprintln!("vygenerované heslo: {password}");
                    }
                }
                UserCmd::Passwd {
                    username,
                    password_stdin,
                } => {
                    let u = user_by_name(&ctx, &username).await?;
                    let (password, generated) = read_password(password_stdin)?;
                    let mut input = user_input(&u);
                    input.password = Some(password.clone());
                    users::update(&ctx, u.id, input).await?;
                    if generated {
                        eprintln!("vygenerované heslo: {password}");
                    }
                }
                UserCmd::SetRole { username, role } => {
                    let u = user_by_name(&ctx, &username).await?;
                    print(&users::update(&ctx, u.id, users::UserInput { role, ..user_input(&u) }).await?);
                }
                UserCmd::Disable { username } => {
                    let u = user_by_name(&ctx, &username).await?;
                    print(
                        &users::update(
                            &ctx,
                            u.id,
                            users::UserInput {
                                active: false,
                                ..user_input(&u)
                            },
                        )
                        .await?,
                    );
                }
                UserCmd::Enable { username } => {
                    let u = user_by_name(&ctx, &username).await?;
                    print(
                        &users::update(
                            &ctx,
                            u.id,
                            users::UserInput {
                                active: true,
                                ..user_input(&u)
                            },
                        )
                        .await?,
                    );
                }
                UserCmd::ResetMfa { username } => {
                    let u = user_by_name(&ctx, &username).await?;
                    users::reset_mfa(&ctx, u.id).await?;
                }
                UserCmd::LinkIdp { username, idp, subject } => {
                    let u = user_by_name(&ctx, &username).await?;
                    let i = idp_by_slug(&ctx, &idp).await?;
                    users::link_identity(&ctx, u.id, i.id, &subject).await?;
                }
                UserCmd::Delete { username } => {
                    let u = user_by_name(&ctx, &username).await?;
                    users::delete(&ctx, u.id).await?;
                }
            }
        }
        Command::Idp(Scoped { ns, cmd }) => {
            let ctx = ctx(&db, &storage, &ns).await?;
            match cmd {
                IdpCmd::List => print(&idps::list(&ctx).await?),
                IdpCmd::Add {
                    slug,
                    name,
                    issuer,
                    client_id,
                    client_secret,
                    scopes,
                    username_claim,
                    auto_provision,
                    default_role,
                    require_mfa,
                } => print(
                    &idps::create(
                        &ctx,
                        idps::IdpInput {
                            slug,
                            name,
                            issuer_url: issuer,
                            client_id,
                            client_secret,
                            scopes,
                            username_claim,
                            auto_provision,
                            default_role,
                            require_mfa,
                            enabled: true,
                        },
                    )
                    .await?,
                ),
                IdpCmd::Enable { slug } => {
                    let i = idp_by_slug(&ctx, &slug).await?;
                    print(
                        &idps::update(
                            &ctx,
                            i.id,
                            idps::IdpInput {
                                enabled: true,
                                ..idp_input(&i)
                            },
                        )
                        .await?,
                    );
                }
                IdpCmd::Disable { slug } => {
                    let i = idp_by_slug(&ctx, &slug).await?;
                    print(
                        &idps::update(
                            &ctx,
                            i.id,
                            idps::IdpInput {
                                enabled: false,
                                ..idp_input(&i)
                            },
                        )
                        .await?,
                    );
                }
                IdpCmd::Rm { slug } => {
                    let i = idp_by_slug(&ctx, &slug).await?;
                    idps::delete(&ctx, i.id).await?;
                }
            }
        }
        Command::Customer(Scoped { ns, cmd }) => {
            let ctx = ctx(&db, &storage, &ns).await?;
            match cmd {
                CustomerCmd::List { q } => {
                    print(&customers::list(&ctx, customers::ListQuery { q, active: None }).await?)
                }
                CustomerCmd::Put {
                    code,
                    name,
                    ico,
                    dic,
                    address,
                    contact_person,
                    email,
                    phone,
                    note,
                    active,
                } => {
                    let input = customers::CustomerInput {
                        code: code.clone(),
                        name,
                        ico,
                        dic,
                        address,
                        contact_person,
                        email,
                        phone,
                        note,
                        active,
                    };
                    let out = match customers::find_by_code(&ctx, &code).await {
                        Ok(c) => customers::update(&ctx, c.id, input).await?,
                        Err(_) => customers::create(&ctx, input).await?,
                    };
                    print(&out);
                }
                CustomerCmd::Delete { code } => {
                    let c = customers::find_by_code(&ctx, &code).await?;
                    customers::delete(&ctx, c.id).await?;
                }
            }
        }
        Command::Tag(Scoped { ns, cmd }) => {
            let ctx = ctx(&db, &storage, &ns).await?;
            match cmd {
                TagCmd::List => print(&tags::list(&ctx).await?),
                TagCmd::Put { name, color } => {
                    let input = tags::TagInput {
                        name: name.clone(),
                        color,
                    };
                    let out = match tags::find_by_name(&ctx, &name).await {
                        Ok(t) => tags::update(&ctx, t.id, input).await?,
                        Err(_) => tags::create(&ctx, input).await?,
                    };
                    print(&out);
                }
                TagCmd::Delete { name } => {
                    let t = tags::find_by_name(&ctx, &name).await?;
                    tags::delete(&ctx, t.id).await?;
                }
            }
        }
        Command::Token(Scoped { ns, cmd }) => {
            let ctx = ctx(&db, &storage, &ns).await?;
            match cmd {
                TokenCmd::List => print(&pat::list_for_namespace(&db, ctx.ns_id()).await?),
                TokenCmd::Create {
                    user,
                    name,
                    scope,
                    days,
                } => {
                    let u = user_by_name(&ctx, &user).await?;
                    let created = pat::create(
                        &db,
                        &u,
                        pat::CreateInput {
                            name,
                            scope,
                            expires_in_days: days,
                        },
                    )
                    .await?;
                    print(&created.token);
                    eprintln!("token (zobrazí se jen jednou): {}", created.secret);
                }
                TokenCmd::Revoke { id } => pat::revoke(&db, ctx.ns_id(), None, id).await?,
            }
        }
        Command::Counter(Scoped { ns, cmd }) => {
            let ctx = ctx(&db, &storage, &ns).await?;
            match cmd {
                CounterCmd::List => print(&counters::list(&ctx).await?),
                CounterCmd::Create {
                    name,
                    yearly,
                    per_customer,
                } => print(
                    &counters::create(
                        &ctx,
                        counters::CounterInput {
                            name,
                            reset_yearly: yearly,
                            reset_per_customer: per_customer,
                        },
                    )
                    .await?,
                ),
                CounterCmd::SetValue {
                    name,
                    value,
                    year,
                    customer,
                } => {
                    let c = counters::list(&ctx)
                        .await?
                        .into_iter()
                        .find(|c| c.name == name)
                        .ok_or_else(|| anyhow::anyhow!("counter {name} not found"))?;
                    let customer_id = match customer {
                        Some(code) => Some(customers::find_by_code(&ctx, &code).await?.id),
                        None => None,
                    };
                    print(
                        &counters::set_value(
                            &ctx,
                            c.id,
                            counters::CounterValueInput {
                                year: year.unwrap_or(0),
                                customer_id,
                                value,
                            },
                        )
                        .await?,
                    )
                }
            }
        }
        Command::Type(Scoped { ns, cmd }) => {
            let ctx = ctx(&db, &storage, &ns).await?;
            match cmd {
                TypeCmd::List => print(&device_types::list(&ctx).await?),
                TypeCmd::Show { code } => print(&type_by_code(&ctx, &code).await?),
                TypeCmd::Put {
                    code,
                    name,
                    description,
                    pattern,
                    counter,
                    yearly,
                    per_customer,
                    params,
                    parents,
                    templates: tpl_names,
                } => {
                    let existing = type_by_code(&ctx, &code).await.ok();
                    let counter_id = match counter {
                        Some(n) => Some(
                            counters::list(&ctx)
                                .await?
                                .into_iter()
                                .find(|c| c.name == n)
                                .ok_or_else(|| AppError::NotFound(format!("počítadlo {n} nenalezeno")))?
                                .id,
                        ),
                        // replacing a type keeps its counter unless resets are given
                        None if !yearly && !per_customer => existing.as_ref().map(|t| t.counter_id),
                        None => None,
                    };
                    let params = match params {
                        Some(p) => serde_json::from_str(&std::fs::read_to_string(p).map_err(anyhow::Error::from)?)
                            .map_err(|e| AppError::field("params", e.to_string()))?,
                        None => existing
                            .as_ref()
                            .map_or(Value::Array(vec![]), |t| serde_json::to_value(&t.params).unwrap()),
                    };
                    let mut allowed_parent_type_ids = Vec::new();
                    for p in &parents {
                        if *p == code {
                            if let Some(t) = &existing {
                                allowed_parent_type_ids.push(t.id);
                            }
                            continue;
                        }
                        allowed_parent_type_ids.push(type_by_code(&ctx, p).await?.id);
                    }
                    let mut template_ids = Vec::new();
                    for t in &tpl_names {
                        template_ids.push(template_by_name(&ctx, t).await?.id);
                    }
                    let input = device_types::DeviceTypeInput {
                        code: code.clone(),
                        name,
                        description,
                        number_pattern: pattern,
                        counter_id,
                        counter_reset_yearly: yearly,
                        counter_reset_per_customer: per_customer,
                        params,
                        allowed_parent_type_ids,
                        default_template_id: template_ids.first().copied(),
                        template_ids,
                    };
                    let mut out = match existing {
                        Some(t) => device_types::update(&ctx, t.id, input).await?,
                        None => device_types::create(&ctx, input).await?,
                    };
                    // a type that may nest in itself can only reference itself once it exists
                    if parents.contains(&code) && !out.allowed_parent_type_ids.contains(&out.id) {
                        let mut ids = out.allowed_parent_type_ids.clone();
                        ids.push(out.id);
                        out = device_types::update(
                            &ctx,
                            out.id,
                            device_types::DeviceTypeInput {
                                code: out.code.clone(),
                                name: out.name.clone(),
                                description: out.description.clone(),
                                number_pattern: out.number_pattern.clone(),
                                counter_id: Some(out.counter_id),
                                counter_reset_yearly: false,
                                counter_reset_per_customer: false,
                                params: serde_json::to_value(&out.params).unwrap(),
                                allowed_parent_type_ids: ids,
                                template_ids: out.template_ids.clone(),
                                default_template_id: out.default_template_id,
                            },
                        )
                        .await?;
                    }
                    print(&out);
                }
                TypeCmd::Next { code, customer } => {
                    let t = type_by_code(&ctx, &code).await?;
                    let customer_id = match customer {
                        Some(c) => Some(customers::find_by_code(&ctx, &c).await?.id),
                        None => None,
                    };
                    println!("{}", device_types::next_number(&ctx, t.id, customer_id).await?);
                }
                TypeCmd::Delete { code } => {
                    let t = type_by_code(&ctx, &code).await?;
                    device_types::delete(&ctx, t.id).await?;
                }
            }
        }
        Command::Template(Scoped { ns, cmd }) => {
            let ctx = ctx(&db, &storage, &ns).await?;
            match cmd {
                TemplateCmd::List => print(&templates::list(&ctx).await?),
                TemplateCmd::Put {
                    name,
                    format,
                    file,
                    width_mm,
                    height_mm,
                } => {
                    let body = std::fs::read_to_string(file).map_err(anyhow::Error::from)?;
                    let input = templates::TemplateInput {
                        name: name.clone(),
                        format,
                        body,
                        width_mm,
                        height_mm,
                    };
                    let out = match template_by_name(&ctx, &name).await {
                        Ok(t) => templates::update(&ctx, t.id, input).await?,
                        Err(_) => templates::create(&ctx, input).await?,
                    };
                    print(&out);
                }
                TemplateCmd::Delete { name } => {
                    let t = template_by_name(&ctx, &name).await?;
                    templates::delete(&ctx, t.id).await?;
                }
            }
        }
        Command::Device(Scoped { ns, cmd }) => {
            let ctx = ctx(&db, &storage, &ns).await?;
            device_cmd(&ctx, cmd).await?;
        }
        Command::Comment(Scoped { ns, cmd }) => {
            let ctx = ctx(&db, &storage, &ns).await?;
            comment_cmd(&ctx, cmd).await?;
        }
        Command::Attachment(Scoped { ns, cmd }) => {
            let ctx = ctx(&db, &storage, &ns).await?;
            attachment_cmd(&ctx, cmd).await?;
        }
        Command::Audit { ns, entity, id, limit } => {
            let ctx = ctx(&db, &storage, &ns).await?;
            print(&service::audit::list(&ctx, entity.as_deref(), id, limit).await?);
        }
    }
    Ok(())
}

async fn device_cmd(ctx: &Ctx, cmd: DeviceCmd) -> AppResult<()> {
    match cmd {
        DeviceCmd::List { q, type_code, limit } => {
            let type_id = match type_code {
                Some(c) => Some(type_by_code(ctx, &c).await?.id),
                None => None,
            };
            let page = devices::list(
                ctx,
                devices::ListQuery {
                    q,
                    type_id,
                    per_page: Some(limit),
                    ..Default::default()
                },
            )
            .await?;
            for d in &page.items {
                println!(
                    "{:<16} {:<10} {:<16} {}",
                    d.number,
                    d.device_type.code,
                    d.parent.as_ref().map_or("-", |p| p.number.as_str()),
                    d.description
                );
            }
            eprintln!("celkem {}", page.total);
        }
        DeviceCmd::Show { number } => {
            let d = devices::find_by_number(ctx, &number).await?;
            print(&devices::get(ctx, d.id).await?);
        }
        DeviceCmd::Create {
            type_code,
            parent,
            customer,
            tags: tag_names,
            description,
            params,
        } => {
            let t = type_by_code(ctx, &type_code).await?;
            let parent_id = match parent {
                Some(n) => Some(devices::find_by_number(ctx, &n).await?.id),
                None => None,
            };
            let customer_id = match customer.as_deref() {
                None => None,
                Some("") => Some(None),
                Some(c) => Some(Some(customers::find_by_code(ctx, c).await?.id)),
            };
            let mut tag_ids = Vec::new();
            for n in &tag_names {
                tag_ids.push(tags::find_by_name(ctx, n).await?.id);
            }
            let params = parse_params(&params, Map::new())?;
            print(
                &devices::create(
                    ctx,
                    devices::CreateInput {
                        device_type_id: t.id,
                        parent_id,
                        customer_id,
                        tag_ids,
                        description,
                        params,
                    },
                )
                .await?,
            );
        }
        DeviceCmd::Update {
            number,
            new_number,
            parent,
            customer,
            tags: add,
            untags: remove,
            description,
            params,
        } => {
            let d = devices::find_by_number(ctx, &number).await?;
            let parent_id = match parent.as_deref() {
                Some("") => None,
                Some(n) => Some(devices::find_by_number(ctx, n).await?.id),
                None => d.parent_id,
            };
            let customer_id = match customer.as_deref() {
                None => d.customer_id,
                Some("") => None,
                Some(c) => Some(customers::find_by_code(ctx, c).await?.id),
            };
            let tag_ids = if add.is_empty() && remove.is_empty() {
                None
            } else {
                let mut ids: Vec<Uuid> = devices::get(ctx, d.id).await?.tags.iter().map(|t| t.id).collect();
                for n in &add {
                    ids.push(tags::find_by_name(ctx, n).await?.id);
                }
                for n in &remove {
                    let id = tags::find_by_name(ctx, n).await?.id;
                    ids.retain(|t| *t != id);
                }
                Some(ids)
            };
            let base = d.params.as_object().cloned().unwrap_or_default();
            let params = parse_params(&params, base)?;
            print(
                &devices::update(
                    ctx,
                    d.id,
                    devices::UpdateInput {
                        number: new_number,
                        parent_id,
                        customer_id,
                        tag_ids,
                        description: description.unwrap_or(d.description),
                        params,
                    },
                )
                .await?,
            );
        }
        DeviceCmd::Delete { number } => {
            let d = devices::find_by_number(ctx, &number).await?;
            devices::delete(ctx, d.id).await?;
        }
        DeviceCmd::Label {
            number,
            template,
            output,
        } => {
            let d = devices::find_by_number(ctx, &number).await?;
            let template_id = match template {
                Some(n) => Some(template_by_name(ctx, &n).await?.id),
                None => None,
            };
            let r = templates::render_device(ctx, d.id, template_id).await?;
            write_out(output, &r.document())?;
        }
        DeviceCmd::Graph {
            number,
            tree,
            svg,
            output,
        } => {
            let d = devices::find_by_number(ctx, &number).await?;
            let scope = if tree {
                devices::GraphScope::Tree
            } else {
                devices::GraphScope::Subtree
            };
            let src = devices::graph_mermaid(ctx, d.id, scope).await?;
            let out = if svg { crate::labels::mermaid_to_svg(&src)? } else { src };
            write_out(output, &out)?;
        }
    }
    Ok(())
}

fn text_or_stdin(text: Option<String>) -> anyhow::Result<String> {
    match text {
        Some(t) => Ok(t),
        None => {
            let mut s = String::new();
            std::io::stdin().read_to_string(&mut s)?;
            Ok(s)
        }
    }
}

async fn comment_cmd(ctx: &Ctx, cmd: CommentCmd) -> AppResult<()> {
    match cmd {
        CommentCmd::List { number } => {
            let d = devices::find_by_number(ctx, &number).await?;
            print(&comments::list(ctx, d.id).await?);
        }
        CommentCmd::Add { number, text } => {
            let d = devices::find_by_number(ctx, &number).await?;
            let body = text_or_stdin(text)?;
            print(&comments::create(ctx, d.id, comments::CommentInput { body }).await?);
        }
        CommentCmd::Edit { id, text } => {
            let body = text_or_stdin(text)?;
            print(&comments::update(ctx, id, comments::CommentInput { body }, true).await?);
        }
        CommentCmd::Delete { id } => comments::delete(ctx, id, true).await?,
    }
    Ok(())
}

async fn attachment_cmd(ctx: &Ctx, cmd: AttachmentCmd) -> AppResult<()> {
    match cmd {
        AttachmentCmd::List { number } => {
            let d = devices::find_by_number(ctx, &number).await?;
            print(&attachments::list(ctx, d.id).await?);
        }
        AttachmentCmd::Upload { number, files, comment } => {
            let d = devices::find_by_number(ctx, &number).await?;
            let mut uploads = Vec::with_capacity(files.len());
            for f in files {
                let data = tokio::fs::read(&f)
                    .await
                    .map_err(|e| anyhow::anyhow!("{}: {e}", f.display()))?;
                uploads.push(attachments::Upload {
                    file_name: f
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    content_type: None,
                    data: data.into(),
                });
            }
            print(&attachments::upload(ctx, d.id, comment, uploads, true).await?);
        }
        AttachmentCmd::Download { id, output } => {
            use futures::StreamExt;
            use tokio::io::AsyncWriteExt;
            let (_, mut stream) = attachments::download(ctx, id).await?;
            let mut out: Box<dyn tokio::io::AsyncWrite + Unpin> = match &output {
                Some(p) => Box::new(tokio::fs::File::create(p).await.map_err(anyhow::Error::from)?),
                None => Box::new(tokio::io::stdout()),
            };
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(|e| anyhow::anyhow!("S3: {e}"))?;
                out.write_all(&chunk).await.map_err(anyhow::Error::from)?;
            }
            out.flush().await.map_err(anyhow::Error::from)?;
        }
        AttachmentCmd::Delete { id } => attachments::delete(ctx, id, true).await?,
    }
    Ok(())
}
