use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, Set,
    TransactionTrait,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{Ctx, audit, trimmed};
use crate::auth::password;
use crate::entity::{identity_provider, recovery_code, user, user_identity, user_totp, webauthn_credential};
use crate::error::{AppError, AppResult};

pub const ROLES: [&str; 3] = ["viewer", "editor", "admin"];

pub fn check_role(role: &str, field: &str) -> AppResult<()> {
    if ROLES.contains(&role) {
        Ok(())
    } else {
        Err(AppError::field(field, "povolené role: viewer, editor, admin"))
    }
}

/// viewer < editor < admin
pub fn role_level(role: &str) -> u8 {
    ROLES.iter().position(|r| *r == role).map_or(0, |p| p as u8)
}

#[derive(Serialize)]
pub struct IdentityDto {
    pub idp_id: Uuid,
    pub idp_slug: String,
    pub subject: String,
}

#[derive(Serialize)]
pub struct UserDto {
    pub id: Uuid,
    pub username: String,
    pub email: Option<String>,
    pub display_name: String,
    pub role: String,
    pub active: bool,
    pub has_password: bool,
    pub totp_enabled: bool,
    pub passkey_count: u64,
    pub identities: Vec<IdentityDto>,
    pub created_at: String,
}

#[derive(Deserialize)]
pub struct UserInput {
    pub username: String,
    pub email: Option<String>,
    #[serde(default)]
    pub display_name: String,
    pub role: String,
    #[serde(default = "yes")]
    pub active: bool,
    pub password: Option<String>,
}

fn yes() -> bool {
    true
}

pub async fn find<C: ConnectionTrait>(db: &C, ctx: &Ctx, id: Uuid) -> AppResult<user::Model> {
    user::Entity::find_by_id(id)
        .filter(user::Column::NamespaceId.eq(ctx.ns_id()))
        .one(db)
        .await?
        .ok_or_else(|| AppError::not_found("uživatel"))
}

pub async fn by_username<C: ConnectionTrait>(db: &C, ns_id: Uuid, username: &str) -> AppResult<Option<user::Model>> {
    Ok(user::Entity::find()
        .filter(user::Column::NamespaceId.eq(ns_id))
        .filter(user::Column::Username.eq(username))
        .one(db)
        .await?)
}

pub async fn totp_enabled<C: ConnectionTrait>(db: &C, user_id: Uuid) -> AppResult<bool> {
    Ok(user_totp::Entity::find_by_id(user_id)
        .one(db)
        .await?
        .is_some_and(|t| t.confirmed))
}

pub async fn passkey_count<C: ConnectionTrait>(db: &C, user_id: Uuid) -> AppResult<u64> {
    Ok(webauthn_credential::Entity::find()
        .filter(webauthn_credential::Column::UserId.eq(user_id))
        .count(db)
        .await?)
}

pub async fn dto<C: ConnectionTrait>(db: &C, u: user::Model) -> AppResult<UserDto> {
    let links = user_identity::Entity::find()
        .filter(user_identity::Column::UserId.eq(u.id))
        .all(db)
        .await?;
    let mut identities = Vec::with_capacity(links.len());
    for l in links {
        let slug = identity_provider::Entity::find_by_id(l.idp_id)
            .one(db)
            .await?
            .map_or_else(String::new, |i| i.slug);
        identities.push(IdentityDto {
            idp_id: l.idp_id,
            idp_slug: slug,
            subject: l.subject,
        });
    }
    Ok(UserDto {
        totp_enabled: totp_enabled(db, u.id).await?,
        passkey_count: passkey_count(db, u.id).await?,
        has_password: u.password_hash.is_some(),
        id: u.id,
        username: u.username,
        email: u.email,
        display_name: u.display_name,
        role: u.role,
        active: u.active,
        identities,
        created_at: u.created_at.to_rfc3339(),
    })
}

pub async fn list(ctx: &Ctx) -> AppResult<Vec<UserDto>> {
    let rows = user::Entity::find()
        .filter(user::Column::NamespaceId.eq(ctx.ns_id()))
        .order_by_asc(user::Column::Username)
        .all(&ctx.db)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for u in rows {
        out.push(dto(&ctx.db, u).await?);
    }
    Ok(out)
}

pub async fn get(ctx: &Ctx, id: Uuid) -> AppResult<UserDto> {
    dto(&ctx.db, find(&ctx.db, ctx, id).await?).await
}

fn clean_email(e: Option<String>) -> Option<String> {
    e.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

pub async fn create(ctx: &Ctx, input: UserInput) -> AppResult<UserDto> {
    check_role(&input.role, "role")?;
    let hash = match input.password.as_deref().filter(|p| !p.is_empty()) {
        Some(p) => Some(password::hash(p)?),
        None => None,
    };
    let m = user::ActiveModel {
        namespace_id: Set(ctx.ns_id()),
        username: Set(trimmed(&input.username, "username")?),
        email: Set(clean_email(input.email)),
        display_name: Set(input.display_name.trim().to_string()),
        password_hash: Set(hash),
        role: Set(input.role),
        active: Set(input.active),
        created_at: Set(chrono::Utc::now().into()),
        ..Default::default()
    }
    .insert(&ctx.db)
    .await?;
    audit::record(&ctx.db, ctx, "user", m.id, "create", None, audit::snapshot(&m)).await?;
    dto(&ctx.db, m).await
}

/// Refuses changes that would leave the namespace without an active admin.
async fn keep_an_admin<C: ConnectionTrait>(db: &C, ctx: &Ctx, user_id: Uuid) -> AppResult<()> {
    let others = user::Entity::find()
        .filter(user::Column::NamespaceId.eq(ctx.ns_id()))
        .filter(user::Column::Role.eq("admin"))
        .filter(user::Column::Active.eq(true))
        .filter(user::Column::Id.ne(user_id))
        .count(db)
        .await?;
    if others == 0 {
        Err(AppError::Conflict(
            "namespace musí mít alespoň jednoho aktivního administrátora".into(),
        ))
    } else {
        Ok(())
    }
}

pub async fn update(ctx: &Ctx, id: Uuid, input: UserInput) -> AppResult<UserDto> {
    check_role(&input.role, "role")?;
    let txn = ctx.db.begin().await?;
    let before = find(&txn, ctx, id).await?;
    if before.role == "admin" && before.active && (input.role != "admin" || !input.active) {
        keep_an_admin(&txn, ctx, id).await?;
    }
    let mut am: user::ActiveModel = before.clone().into();
    am.username = Set(trimmed(&input.username, "username")?);
    am.email = Set(clean_email(input.email));
    am.display_name = Set(input.display_name.trim().to_string());
    am.role = Set(input.role);
    am.active = Set(input.active);
    if let Some(p) = input.password.as_deref().filter(|p| !p.is_empty()) {
        am.password_hash = Set(Some(password::hash(p)?));
    }
    let m = am.update(&txn).await?;
    if !m.active {
        crate::auth::session::revoke_user(&txn, id).await?;
    }
    audit::record(
        &txn,
        ctx,
        "user",
        id,
        "update",
        audit::snapshot(&before),
        audit::snapshot(&m),
    )
    .await?;
    txn.commit().await?;
    dto(&ctx.db, m).await
}

pub async fn delete(ctx: &Ctx, id: Uuid) -> AppResult<()> {
    let txn = ctx.db.begin().await?;
    let m = find(&txn, ctx, id).await?;
    if m.role == "admin" && m.active {
        keep_an_admin(&txn, ctx, id).await?;
    }
    user::Entity::delete_by_id(id).exec(&txn).await?;
    audit::record(&txn, ctx, "user", id, "delete", audit::snapshot(&m), None).await?;
    txn.commit().await?;
    Ok(())
}

pub async fn reset_mfa(ctx: &Ctx, id: Uuid) -> AppResult<()> {
    let txn = ctx.db.begin().await?;
    find(&txn, ctx, id).await?;
    user_totp::Entity::delete_by_id(id).exec(&txn).await?;
    recovery_code::Entity::delete_many()
        .filter(recovery_code::Column::UserId.eq(id))
        .exec(&txn)
        .await?;
    webauthn_credential::Entity::delete_many()
        .filter(webauthn_credential::Column::UserId.eq(id))
        .exec(&txn)
        .await?;
    crate::auth::session::revoke_user(&txn, id).await?;
    audit::record(
        &txn,
        ctx,
        "user",
        id,
        "update",
        None,
        Some(serde_json::json!({ "mfa": "reset" })),
    )
    .await?;
    txn.commit().await?;
    Ok(())
}

pub async fn link_identity(ctx: &Ctx, user_id: Uuid, idp_id: Uuid, subject: &str) -> AppResult<()> {
    find(&ctx.db, ctx, user_id).await?;
    super::idps::find(&ctx.db, ctx, idp_id).await?;
    user_identity::ActiveModel {
        user_id: Set(user_id),
        idp_id: Set(idp_id),
        subject: Set(trimmed(subject, "subject")?),
        created_at: Set(chrono::Utc::now().into()),
        ..Default::default()
    }
    .insert(&ctx.db)
    .await?;
    audit::record(
        &ctx.db,
        ctx,
        "user",
        user_id,
        "update",
        None,
        Some(serde_json::json!({ "linked_idp": idp_id, "subject": subject })),
    )
    .await?;
    Ok(())
}
