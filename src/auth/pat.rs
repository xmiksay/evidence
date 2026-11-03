//! Personal access tokens: `Authorization: Bearer evd_…` for the REST API and the MCP server.
//! Only the SHA-256 of a token is stored; the secret is shown once at creation.

use sea_orm::{ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, Set};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::session::{hash_token, random_token};
use crate::entity::{api_token, namespace, user};
use crate::error::{AppError, AppResult};

pub const PREFIX: &str = "evd_";
pub const SCOPE_READ: &str = "read";
pub const SCOPE_WRITE: &str = "write";

#[derive(Serialize)]
pub struct UserRef {
    pub id: Uuid,
    pub username: String,
}

#[derive(Serialize)]
pub struct TokenDto {
    pub id: Uuid,
    pub name: String,
    pub scope: String,
    pub prefix: String,
    pub created_at: String,
    pub expires_at: Option<String>,
    pub last_used_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<UserRef>,
}

impl From<api_token::Model> for TokenDto {
    fn from(m: api_token::Model) -> Self {
        Self {
            id: m.id,
            name: m.name,
            scope: m.scope,
            prefix: m.prefix,
            created_at: m.created_at.to_rfc3339(),
            expires_at: m.expires_at.map(|t| t.to_rfc3339()),
            last_used_at: m.last_used_at.map(|t| t.to_rfc3339()),
            user: None,
        }
    }
}

#[derive(Deserialize)]
pub struct CreateInput {
    pub name: String,
    pub scope: String,
    pub expires_in_days: Option<i64>,
}

#[derive(Serialize)]
pub struct Created {
    pub token: TokenDto,
    pub secret: String,
}

pub async fn create<C: ConnectionTrait>(db: &C, u: &user::Model, input: CreateInput) -> AppResult<Created> {
    let name = input.name.trim();
    if name.is_empty() {
        return Err(AppError::field("name", "nesmí být prázdné"));
    }
    if input.scope != SCOPE_READ && input.scope != SCOPE_WRITE {
        return Err(AppError::field("scope", "povolené hodnoty: read, write"));
    }
    let expires_at = match input.expires_in_days {
        Some(d) if !(1..=3650).contains(&d) => return Err(AppError::field("expires_in_days", "1–3650 dní")),
        Some(d) => Some((chrono::Utc::now() + chrono::Duration::days(d)).into()),
        None => None,
    };
    let secret = format!("{PREFIX}{}", &random_token()[..40]);
    let m = api_token::ActiveModel {
        user_id: Set(u.id),
        namespace_id: Set(u.namespace_id),
        name: Set(name.to_string()),
        scope: Set(input.scope),
        token_hash: Set(hash_token(&secret)),
        prefix: Set(secret[..PREFIX.len() + 6].to_string()),
        created_at: Set(chrono::Utc::now().into()),
        expires_at: Set(expires_at),
        last_used_at: Set(None),
        ..Default::default()
    }
    .insert(db)
    .await?;
    Ok(Created {
        token: m.into(),
        secret,
    })
}

pub async fn list_for_user<C: ConnectionTrait>(db: &C, user_id: Uuid) -> AppResult<Vec<TokenDto>> {
    Ok(api_token::Entity::find()
        .filter(api_token::Column::UserId.eq(user_id))
        .order_by_desc(api_token::Column::Id)
        .all(db)
        .await?
        .into_iter()
        .map(Into::into)
        .collect())
}

pub async fn list_for_namespace<C: ConnectionTrait>(db: &C, ns_id: Uuid) -> AppResult<Vec<TokenDto>> {
    let rows = api_token::Entity::find()
        .filter(api_token::Column::NamespaceId.eq(ns_id))
        .order_by_desc(api_token::Column::Id)
        .all(db)
        .await?;
    let users: std::collections::HashMap<Uuid, String> = user::Entity::find()
        .filter(user::Column::NamespaceId.eq(ns_id))
        .all(db)
        .await?
        .into_iter()
        .map(|u| (u.id, u.username))
        .collect();
    Ok(rows
        .into_iter()
        .map(|m| {
            let user = UserRef {
                id: m.user_id,
                username: users.get(&m.user_id).cloned().unwrap_or_default(),
            };
            TokenDto {
                user: Some(user),
                ..m.into()
            }
        })
        .collect())
}

/// Revokes a token of the user (`user_id`) or any token of the namespace (`user_id = None`).
pub async fn revoke<C: ConnectionTrait>(db: &C, ns_id: Uuid, user_id: Option<Uuid>, id: Uuid) -> AppResult<()> {
    let mut q = api_token::Entity::delete_many()
        .filter(api_token::Column::Id.eq(id))
        .filter(api_token::Column::NamespaceId.eq(ns_id));
    if let Some(u) = user_id {
        q = q.filter(api_token::Column::UserId.eq(u));
    }
    if q.exec(db).await?.rows_affected == 0 {
        return Err(AppError::not_found("token"));
    }
    Ok(())
}

pub struct Authenticated {
    pub token: api_token::Model,
    pub user: user::Model,
    pub namespace: namespace::Model,
}

/// Resolves a Bearer secret; `None` for unknown, expired or inactive-user tokens.
pub async fn verify<C: ConnectionTrait>(db: &C, secret: &str) -> AppResult<Option<Authenticated>> {
    if !secret.starts_with(PREFIX) {
        return Ok(None);
    }
    let Some(t) = api_token::Entity::find()
        .filter(api_token::Column::TokenHash.eq(hash_token(secret)))
        .one(db)
        .await?
    else {
        return Ok(None);
    };
    if t.expires_at.is_some_and(|e| e < chrono::Utc::now()) {
        return Ok(None);
    }
    let Some(u) = user::Entity::find_by_id(t.user_id).one(db).await?.filter(|u| u.active) else {
        return Ok(None);
    };
    let Some(n) = namespace::Entity::find_by_id(t.namespace_id).one(db).await? else {
        return Ok(None);
    };
    // last use with minute granularity is enough and avoids a write per request
    if t.last_used_at
        .is_none_or(|l| chrono::Utc::now() - l.to_utc() > chrono::Duration::minutes(1))
    {
        let mut am: api_token::ActiveModel = t.clone().into();
        am.last_used_at = Set(Some(chrono::Utc::now().into()));
        am.update(db).await?;
    }
    Ok(Some(Authenticated {
        token: t,
        user: u,
        namespace: n,
    }))
}
