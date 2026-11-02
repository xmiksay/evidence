use sea_orm::{ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, Set};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Ctx, audit, namespaces::check_slug, trimmed, users::check_role};
use crate::entity::identity_provider;
use crate::error::{AppError, AppResult};

#[derive(Serialize)]
pub struct IdpDto {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub issuer_url: String,
    pub client_id: String,
    pub has_secret: bool,
    pub scopes: String,
    pub username_claim: String,
    pub auto_provision: bool,
    pub default_role: String,
    pub require_mfa: bool,
    pub enabled: bool,
}

impl From<identity_provider::Model> for IdpDto {
    fn from(m: identity_provider::Model) -> Self {
        Self {
            id: m.id,
            has_secret: m.client_secret.as_deref().is_some_and(|s| !s.is_empty()),
            slug: m.slug,
            name: m.name,
            issuer_url: m.issuer_url,
            client_id: m.client_id,
            scopes: m.scopes,
            username_claim: m.username_claim,
            auto_provision: m.auto_provision,
            default_role: m.default_role,
            require_mfa: m.require_mfa,
            enabled: m.enabled,
        }
    }
}

#[derive(Deserialize)]
pub struct IdpInput {
    pub slug: String,
    pub name: String,
    pub issuer_url: String,
    pub client_id: String,
    /// Write-only. `None` keeps the stored secret, `""` clears it.
    pub client_secret: Option<String>,
    #[serde(default = "default_scopes")]
    pub scopes: String,
    #[serde(default = "default_claim")]
    pub username_claim: String,
    #[serde(default)]
    pub auto_provision: bool,
    #[serde(default = "default_role")]
    pub default_role: String,
    #[serde(default)]
    pub require_mfa: bool,
    #[serde(default = "yes")]
    pub enabled: bool,
}

fn default_scopes() -> String {
    "openid email profile".into()
}
fn default_claim() -> String {
    "preferred_username".into()
}
fn default_role() -> String {
    "viewer".into()
}
fn yes() -> bool {
    true
}

fn check(input: &IdpInput) -> AppResult<()> {
    check_slug(&input.slug, "slug")?;
    check_role(&input.default_role, "default_role")?;
    url::Url::parse(&input.issuer_url).map_err(|_| AppError::field("issuer_url", "neplatná URL"))?;
    if !input.scopes.split_whitespace().any(|s| s == "openid") {
        return Err(AppError::field("scopes", "scope musí obsahovat openid"));
    }
    Ok(())
}

pub async fn find<C: ConnectionTrait>(db: &C, ctx: &Ctx, id: Uuid) -> AppResult<identity_provider::Model> {
    identity_provider::Entity::find_by_id(id)
        .filter(identity_provider::Column::NamespaceId.eq(ctx.ns_id()))
        .one(db)
        .await?
        .ok_or_else(|| AppError::not_found("poskytovatel identity"))
}

pub async fn list(ctx: &Ctx) -> AppResult<Vec<IdpDto>> {
    Ok(identity_provider::Entity::find()
        .filter(identity_provider::Column::NamespaceId.eq(ctx.ns_id()))
        .order_by_asc(identity_provider::Column::Slug)
        .all(&ctx.db)
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
}

pub async fn get(ctx: &Ctx, id: Uuid) -> AppResult<IdpDto> {
    Ok(find(&ctx.db, ctx, id).await?.into())
}

fn secret(s: Option<String>) -> Option<String> {
    s.filter(|s| !s.is_empty())
}

pub async fn create(ctx: &Ctx, input: IdpInput) -> AppResult<IdpDto> {
    check(&input)?;
    let m = identity_provider::ActiveModel {
        namespace_id: Set(ctx.ns_id()),
        slug: Set(input.slug),
        name: Set(trimmed(&input.name, "name")?),
        issuer_url: Set(input.issuer_url.trim().to_string()),
        client_id: Set(trimmed(&input.client_id, "client_id")?),
        client_secret: Set(secret(input.client_secret)),
        scopes: Set(input.scopes),
        username_claim: Set(input.username_claim),
        auto_provision: Set(input.auto_provision),
        default_role: Set(input.default_role),
        require_mfa: Set(input.require_mfa),
        enabled: Set(input.enabled),
        created_at: Set(chrono::Utc::now().into()),
        ..Default::default()
    }
    .insert(&ctx.db)
    .await?;
    audit::record(
        &ctx.db,
        ctx,
        "idp",
        m.id,
        "create",
        None,
        audit::snapshot(&IdpDto::from(m.clone())),
    )
    .await?;
    Ok(m.into())
}

pub async fn update(ctx: &Ctx, id: Uuid, input: IdpInput) -> AppResult<IdpDto> {
    check(&input)?;
    let before = find(&ctx.db, ctx, id).await?;
    let mut am: identity_provider::ActiveModel = before.clone().into();
    am.slug = Set(input.slug);
    am.name = Set(trimmed(&input.name, "name")?);
    am.issuer_url = Set(input.issuer_url.trim().to_string());
    am.client_id = Set(trimmed(&input.client_id, "client_id")?);
    if input.client_secret.is_some() {
        am.client_secret = Set(secret(input.client_secret));
    }
    am.scopes = Set(input.scopes);
    am.username_claim = Set(input.username_claim);
    am.auto_provision = Set(input.auto_provision);
    am.default_role = Set(input.default_role);
    am.require_mfa = Set(input.require_mfa);
    am.enabled = Set(input.enabled);
    let m = am.update(&ctx.db).await?;
    audit::record(
        &ctx.db,
        ctx,
        "idp",
        id,
        "update",
        audit::snapshot(&IdpDto::from(before)),
        audit::snapshot(&IdpDto::from(m.clone())),
    )
    .await?;
    Ok(m.into())
}

pub async fn delete(ctx: &Ctx, id: Uuid) -> AppResult<()> {
    let m = find(&ctx.db, ctx, id).await?;
    identity_provider::Entity::delete_by_id(id).exec(&ctx.db).await?;
    audit::record(
        &ctx.db,
        ctx,
        "idp",
        id,
        "delete",
        audit::snapshot(&IdpDto::from(m)),
        None,
    )
    .await?;
    Ok(())
}
