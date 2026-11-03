//! Comments of devices (markdown). Anyone in the namespace may comment; the author edits and
//! deletes their own comments, an admin (or the CLI) any comment.

use std::collections::HashMap;
use uuid::Uuid;

use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, Set, TransactionTrait,
};
use serde::{Deserialize, Serialize};

use super::attachments::{self, AttachmentDto};
use super::{Ctx, audit, devices};
use crate::entity::comment;
use crate::error::{AppError, AppResult};

/// Upper bound of a comment body in characters.
const MAX_BODY: usize = 20_000;

#[derive(Serialize)]
pub struct CommentDto {
    pub id: Uuid,
    pub device_id: Uuid,
    /// Author, `null` for the CLI or a deleted user.
    pub user_id: Option<Uuid>,
    pub author: String,
    /// Markdown.
    pub body: String,
    pub attachments: Vec<AttachmentDto>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Deserialize)]
pub struct CommentInput {
    pub body: String,
}

fn dto(c: comment::Model, attachments: Vec<AttachmentDto>) -> CommentDto {
    CommentDto {
        id: c.id,
        device_id: c.device_id,
        user_id: c.user_id,
        author: c.author,
        body: c.body,
        attachments,
        created_at: c.created_at.to_rfc3339(),
        updated_at: c.updated_at.to_rfc3339(),
    }
}

fn check_body(body: &str) -> AppResult<String> {
    let body = body.trim();
    if body.is_empty() {
        return Err(AppError::field("body", "nesmí být prázdné"));
    }
    if body.chars().count() > MAX_BODY {
        return Err(AppError::field("body", format!("nejvýše {MAX_BODY} znaků")));
    }
    Ok(body.to_string())
}

/// The author or a moderator (admin, CLI) may change a comment or an attachment.
pub fn check_owner(ctx: &Ctx, owner: Option<Uuid>, moderator: bool) -> AppResult<()> {
    if moderator || (owner.is_some() && owner == ctx.user_id) {
        Ok(())
    } else {
        Err(AppError::Forbidden(
            "upravit nebo smazat může jen autor nebo administrátor".into(),
        ))
    }
}

pub async fn find<C: ConnectionTrait>(db: &C, ctx: &Ctx, id: Uuid) -> AppResult<comment::Model> {
    comment::Entity::find_by_id(id)
        .filter(comment::Column::NamespaceId.eq(ctx.ns_id()))
        .one(db)
        .await?
        .ok_or_else(|| AppError::not_found("komentář"))
}

/// Comments of a device, oldest first, each with its attachments.
pub async fn list(ctx: &Ctx, device_id: Uuid) -> AppResult<Vec<CommentDto>> {
    devices::find(&ctx.db, ctx, device_id).await?;
    let rows = comment::Entity::find()
        .filter(comment::Column::DeviceId.eq(device_id))
        .order_by_asc(comment::Column::CreatedAt)
        .order_by_asc(comment::Column::Id)
        .all(&ctx.db)
        .await?;
    let mut by_comment: HashMap<Uuid, Vec<AttachmentDto>> = HashMap::new();
    for a in attachments::list(ctx, device_id).await? {
        if let Some(c) = a.comment_id {
            by_comment.entry(c).or_default().push(a);
        }
    }
    Ok(rows
        .into_iter()
        .map(|c| {
            let a = by_comment.remove(&c.id).unwrap_or_default();
            dto(c, a)
        })
        .collect())
}

pub async fn get(ctx: &Ctx, id: Uuid) -> AppResult<CommentDto> {
    let c = find(&ctx.db, ctx, id).await?;
    let a = attachments::of_comment(ctx, c.id).await?;
    Ok(dto(c, a))
}

pub async fn create(ctx: &Ctx, device_id: Uuid, input: CommentInput) -> AppResult<CommentDto> {
    devices::find(&ctx.db, ctx, device_id).await?;
    let now = chrono::Utc::now();
    let m = comment::ActiveModel {
        namespace_id: Set(ctx.ns_id()),
        device_id: Set(device_id),
        user_id: Set(ctx.user_id),
        author: Set(ctx.actor.clone()),
        body: Set(check_body(&input.body)?),
        created_at: Set(now.into()),
        updated_at: Set(now.into()),
        ..Default::default()
    }
    .insert(&ctx.db)
    .await?;
    audit::record(&ctx.db, ctx, "comment", m.id, "create", None, audit::snapshot(&m)).await?;
    Ok(dto(m, vec![]))
}

pub async fn update(ctx: &Ctx, id: Uuid, input: CommentInput, moderator: bool) -> AppResult<CommentDto> {
    let before = find(&ctx.db, ctx, id).await?;
    check_owner(ctx, before.user_id, moderator)?;
    let mut am: comment::ActiveModel = before.clone().into();
    am.body = Set(check_body(&input.body)?);
    am.updated_at = Set(chrono::Utc::now().into());
    let m = am.update(&ctx.db).await?;
    audit::record(
        &ctx.db,
        ctx,
        "comment",
        id,
        "update",
        audit::snapshot(&before),
        audit::snapshot(&m),
    )
    .await?;
    get(ctx, id).await
}

/// Deletes the comment together with its attachments.
pub async fn delete(ctx: &Ctx, id: Uuid, moderator: bool) -> AppResult<()> {
    let txn = ctx.db.begin().await?;
    let m = find(&txn, ctx, id).await?;
    check_owner(ctx, m.user_id, moderator)?;
    let removed = attachments::delete_rows(&txn, ctx, attachments::Scope::Comment(id)).await?;
    comment::Entity::delete_by_id(id).exec(&txn).await?;
    audit::record(&txn, ctx, "comment", id, "delete", audit::snapshot(&m), None).await?;
    txn.commit().await?;
    attachments::purge(ctx, &removed).await;
    Ok(())
}
