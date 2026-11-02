//! Short-lived state of multi-step flows (OIDC, WebAuthn challenges), stored in the database so
//! that any instance can finish a flow.

use sea_orm::{ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, Set};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::entity::auth_flow;
use crate::error::{AppError, AppResult};

pub async fn put<C: ConnectionTrait, T: Serialize>(
    db: &C,
    id: &str,
    kind: &str,
    data: &T,
    minutes: i64,
) -> AppResult<()> {
    auth_flow::Entity::delete_by_id(id.to_string()).exec(db).await?;
    auth_flow::ActiveModel {
        id: Set(id.to_string()),
        kind: Set(kind.into()),
        data: Set(serde_json::to_value(data).map_err(anyhow::Error::from)?),
        expires_at: Set((chrono::Utc::now() + chrono::Duration::minutes(minutes)).into()),
    }
    .insert(db)
    .await?;
    Ok(())
}

/// Takes (and deletes) a flow; fails when missing, expired or of another kind.
pub async fn take<C: ConnectionTrait, T: DeserializeOwned>(db: &C, id: &str, kind: &str) -> AppResult<T> {
    let row = auth_flow::Entity::find_by_id(id.to_string()).one(db).await?;
    auth_flow::Entity::delete_by_id(id.to_string()).exec(db).await?;
    let row = row
        .filter(|r| r.kind == kind && r.expires_at > chrono::Utc::now())
        .ok_or_else(|| AppError::BadRequest("platnost přihlašovacího kroku vypršela, zkuste to znovu".into()))?;
    serde_json::from_value(row.data).map_err(|e| AppError::Internal(e.into()))
}

pub async fn purge_expired<C: ConnectionTrait>(db: &C) -> AppResult<()> {
    auth_flow::Entity::delete_many()
        .filter(auth_flow::Column::ExpiresAt.lt(chrono::Utc::now()))
        .exec(db)
        .await?;
    Ok(())
}
