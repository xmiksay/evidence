use sea_orm::{ActiveModelTrait, ColumnTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder, Set};
use serde::{Deserialize, Serialize};

use super::{Ctx, audit, trimmed};
use crate::entity::namespace;
use crate::error::{AppError, AppResult};

pub fn check_slug(slug: &str, field: &str) -> AppResult<()> {
    let ok = !slug.is_empty()
        && slug.len() <= 63
        && slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !slug.starts_with('-');
    if ok {
        Ok(())
    } else {
        Err(AppError::field(field, "povoleno jen a-z, 0-9 a pomlčka"))
    }
}

pub async fn by_slug(db: &DatabaseConnection, slug: &str) -> AppResult<namespace::Model> {
    namespace::Entity::find()
        .filter(namespace::Column::Slug.eq(slug))
        .one(db)
        .await?
        .ok_or_else(|| AppError::not_found("namespace"))
}

pub async fn list(db: &DatabaseConnection) -> AppResult<Vec<namespace::Model>> {
    Ok(namespace::Entity::find()
        .order_by_asc(namespace::Column::Slug)
        .all(db)
        .await?)
}

/// Normalizes a namespace URL to its origin (`https://host[:port]`).
pub fn normalize_url(s: &str) -> AppResult<String> {
    let u = url::Url::parse(s.trim()).map_err(|_| AppError::field("public_url", "neplatná URL"))?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
        return Err(AppError::field("public_url", "očekávána URL http(s)://doména"));
    }
    if u.path() != "/" || u.query().is_some() {
        return Err(AppError::field("public_url", "URL namespace nesmí obsahovat cestu"));
    }
    Ok(u.origin().ascii_serialization())
}

/// Namespace whose own domain is `host` (the `Host` header value, `name[:port]`).
pub async fn by_host(db: &DatabaseConnection, host: &str) -> AppResult<Option<namespace::Model>> {
    let host = host.to_ascii_lowercase();
    Ok(namespace::Entity::find()
        .filter(namespace::Column::PublicUrl.is_in([format!("https://{host}"), format!("http://{host}")]))
        .one(db)
        .await?)
}

pub async fn set_public_url(db: &DatabaseConnection, slug: &str, public_url: &str) -> AppResult<namespace::Model> {
    let ns = by_slug(db, slug).await?;
    let mut am: namespace::ActiveModel = ns.into();
    am.public_url = Set(normalize_url(public_url)?);
    Ok(am.update(db).await?)
}

pub async fn create(db: &DatabaseConnection, slug: &str, name: &str, public_url: &str) -> AppResult<namespace::Model> {
    check_slug(slug, "slug")?;
    Ok(namespace::ActiveModel {
        slug: Set(slug.into()),
        name: Set(trimmed(name, "name")?),
        local_login_enabled: Set(true),
        local_require_mfa: Set(false),
        public_url: Set(normalize_url(public_url)?),
        created_at: Set(chrono::Utc::now().into()),
        ..Default::default()
    }
    .insert(db)
    .await?)
}

#[derive(Serialize, Deserialize)]
pub struct Settings {
    pub name: String,
    pub local_login_enabled: bool,
    pub local_require_mfa: bool,
    /// Read-only here (changing the domain invalidates passkeys and IdP redirect URIs);
    /// set with `evidence ns set --url`.
    #[serde(default, skip_deserializing)]
    pub public_url: String,
}

impl From<&namespace::Model> for Settings {
    fn from(n: &namespace::Model) -> Self {
        Self {
            name: n.name.clone(),
            local_login_enabled: n.local_login_enabled,
            local_require_mfa: n.local_require_mfa,
            public_url: n.public_url.clone(),
        }
    }
}

pub async fn update_settings(ctx: &Ctx, s: Settings) -> AppResult<Settings> {
    let before = ctx.ns.clone();
    let mut am: namespace::ActiveModel = before.clone().into();
    am.name = Set(trimmed(&s.name, "name")?);
    am.local_login_enabled = Set(s.local_login_enabled);
    am.local_require_mfa = Set(s.local_require_mfa);
    let m = am.update(&ctx.db).await?;
    audit::record(
        &ctx.db,
        ctx,
        "namespace",
        m.id,
        "update",
        audit::snapshot(&before),
        audit::snapshot(&m),
    )
    .await?;
    Ok((&m).into())
}
