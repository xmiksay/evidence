//! Files attached to devices (optionally to one of their comments). Metadata lives in the
//! database, the bytes in S3 under a random key; the bytes are deleted after the row is gone
//! (best effort).

use bytes::Bytes;
use futures::stream::BoxStream;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, QueryOrder, Set, TransactionTrait,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::comments::{self, check_owner};
use super::{Ctx, audit, devices};
use crate::entity::attachment;
use crate::error::{AppError, AppResult};
use crate::storage::Storage;

#[derive(Clone, Serialize)]
pub struct AttachmentDto {
    pub id: Uuid,
    pub device_id: Uuid,
    /// The comment the file belongs to, `null` = attached to the device itself.
    pub comment_id: Option<Uuid>,
    pub user_id: Option<Uuid>,
    pub author: String,
    pub file_name: String,
    pub content_type: String,
    pub size: i64,
    pub sha256: String,
    /// Download URL (relative to the namespace's domain).
    pub url: String,
    pub created_at: String,
}

impl From<attachment::Model> for AttachmentDto {
    fn from(a: attachment::Model) -> Self {
        Self {
            url: format!("/api/attachments/{}/content", a.id),
            id: a.id,
            device_id: a.device_id,
            comment_id: a.comment_id,
            user_id: a.user_id,
            author: a.author,
            file_name: a.file_name,
            content_type: a.content_type,
            size: a.size,
            sha256: a.sha256,
            created_at: a.created_at.to_rfc3339(),
        }
    }
}

/// A file to upload.
pub struct Upload {
    pub file_name: String,
    /// From the client; guessed from the file name when missing.
    pub content_type: Option<String>,
    pub data: Bytes,
}

pub fn storage(ctx: &Ctx) -> AppResult<&Storage> {
    ctx.storage
        .as_ref()
        .ok_or_else(|| AppError::BadRequest("úložiště příloh není nakonfigurováno (EVIDENCE_S3_BUCKET)".into()))
}

pub async fn find<C: ConnectionTrait>(db: &C, ctx: &Ctx, id: Uuid) -> AppResult<attachment::Model> {
    attachment::Entity::find_by_id(id)
        .filter(attachment::Column::NamespaceId.eq(ctx.ns_id()))
        .one(db)
        .await?
        .ok_or_else(|| AppError::not_found("příloha"))
}

/// All attachments of a device (also those of its comments), oldest first.
pub async fn list(ctx: &Ctx, device_id: Uuid) -> AppResult<Vec<AttachmentDto>> {
    devices::find(&ctx.db, ctx, device_id).await?;
    let rows = attachment::Entity::find()
        .filter(attachment::Column::DeviceId.eq(device_id))
        .order_by_asc(attachment::Column::CreatedAt)
        .order_by_asc(attachment::Column::Id)
        .all(&ctx.db)
        .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

pub async fn of_comment(ctx: &Ctx, comment_id: Uuid) -> AppResult<Vec<AttachmentDto>> {
    let rows = attachment::Entity::find()
        .filter(attachment::Column::NamespaceId.eq(ctx.ns_id()))
        .filter(attachment::Column::CommentId.eq(comment_id))
        .order_by_asc(attachment::Column::Id)
        .all(&ctx.db)
        .await?;
    Ok(rows.into_iter().map(Into::into).collect())
}

pub async fn get(ctx: &Ctx, id: Uuid) -> AppResult<AttachmentDto> {
    Ok(find(&ctx.db, ctx, id).await?.into())
}

/// Base name without control characters and path separators.
fn clean_file_name(name: &str) -> AppResult<String> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let clean: String = base
        .chars()
        .filter(|c| !c.is_control())
        .take(255)
        .collect::<String>()
        .trim()
        .to_string();
    if clean.is_empty() || clean == "." || clean == ".." {
        Err(AppError::field("file", "chybí název souboru"))
    } else {
        Ok(clean)
    }
}

fn content_type(given: Option<&str>, file_name: &str) -> String {
    match given
        .map(str::trim)
        .filter(|t| !t.is_empty() && t.parse::<mime_guess::Mime>().is_ok())
    {
        Some(t) if t != "application/octet-stream" => t.to_ascii_lowercase(),
        _ => mime_guess::from_path(file_name)
            .first_or_octet_stream()
            .essence_str()
            .to_string(),
    }
}

/// Stores the files and attaches them to the device (and the comment when given; the author of
/// a comment or a moderator may add files to it).
pub async fn upload(
    ctx: &Ctx,
    device_id: Uuid,
    comment_id: Option<Uuid>,
    files: Vec<Upload>,
    moderator: bool,
) -> AppResult<Vec<AttachmentDto>> {
    let store = storage(ctx)?;
    devices::find(&ctx.db, ctx, device_id).await?;
    if let Some(c) = comment_id {
        let c = comments::find(&ctx.db, ctx, c)
            .await
            .map_err(|_| AppError::field("comment_id", "komentář neexistuje"))?;
        if c.device_id != device_id {
            return Err(AppError::field("comment_id", "komentář patří jinému zařízení"));
        }
        check_owner(ctx, c.user_id, moderator)?;
    }
    if files.is_empty() {
        return Err(AppError::field("file", "žádný soubor"));
    }
    let mut out = Vec::with_capacity(files.len());
    for f in files {
        let file_name = clean_file_name(&f.file_name)?;
        if f.data.len() as u64 > store.max_size {
            return Err(AppError::field(
                "file",
                format!("{file_name}: soubor je větší než {} MiB", store.max_size / 1024 / 1024),
            ));
        }
        let key = store.new_key(&ctx.ns.slug, device_id);
        let sha256 = hex::encode(Sha256::digest(&f.data));
        let size = f.data.len() as i64;
        store.put(&key, f.data).await?;
        let row = attachment::ActiveModel {
            namespace_id: Set(ctx.ns_id()),
            device_id: Set(device_id),
            comment_id: Set(comment_id),
            user_id: Set(ctx.user_id),
            author: Set(ctx.actor.clone()),
            content_type: Set(content_type(f.content_type.as_deref(), &file_name)),
            file_name: Set(file_name),
            size: Set(size),
            sha256: Set(sha256),
            storage_key: Set(key.clone()),
            created_at: Set(chrono::Utc::now().into()),
            ..Default::default()
        }
        .insert(&ctx.db)
        .await;
        let m = match row {
            Ok(m) => m,
            Err(e) => {
                store.delete(&[key]).await;
                return Err(e.into());
            }
        };
        audit::record(&ctx.db, ctx, "attachment", m.id, "create", None, audit::snapshot(&m)).await?;
        out.push(m.into());
    }
    Ok(out)
}

/// Metadata and the byte stream of an attachment.
pub async fn download(
    ctx: &Ctx,
    id: Uuid,
) -> AppResult<(attachment::Model, BoxStream<'static, object_store::Result<Bytes>>)> {
    let m = find(&ctx.db, ctx, id).await?;
    let stream = storage(ctx)?.get(&m.storage_key).await?;
    Ok((m, stream))
}

pub async fn delete(ctx: &Ctx, id: Uuid, moderator: bool) -> AppResult<()> {
    let m = find(&ctx.db, ctx, id).await?;
    check_owner(ctx, m.user_id, moderator)?;
    let txn = ctx.db.begin().await?;
    let removed = delete_rows(&txn, ctx, Scope::Attachment(id)).await?;
    txn.commit().await?;
    purge(ctx, &removed).await;
    Ok(())
}

pub enum Scope {
    Attachment(Uuid),
    Comment(Uuid),
    Device(Uuid),
}

/// Deletes attachment rows (with audit records) and returns their storage keys; remove the
/// objects with [`purge`] once the transaction is committed.
pub async fn delete_rows<C: ConnectionTrait>(db: &C, ctx: &Ctx, scope: Scope) -> AppResult<Vec<String>> {
    let q = attachment::Entity::find().filter(attachment::Column::NamespaceId.eq(ctx.ns_id()));
    let q = match scope {
        Scope::Attachment(id) => q.filter(attachment::Column::Id.eq(id)),
        Scope::Comment(id) => q.filter(attachment::Column::CommentId.eq(id)),
        Scope::Device(id) => q.filter(attachment::Column::DeviceId.eq(id)),
    };
    let rows = q.all(db).await?;
    let mut keys = Vec::with_capacity(rows.len());
    for m in rows {
        attachment::Entity::delete_by_id(m.id).exec(db).await?;
        audit::record(db, ctx, "attachment", m.id, "delete", audit::snapshot(&m), None).await?;
        keys.push(m.storage_key);
    }
    Ok(keys)
}

/// Removes objects of deleted rows from S3 (best effort).
pub async fn purge(ctx: &Ctx, keys: &[String]) {
    if keys.is_empty() {
        return;
    }
    match &ctx.storage {
        Some(s) => s.delete(keys).await,
        None => tracing::warn!(
            count = keys.len(),
            "storage not configured, attachment objects left behind"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_lose_paths_and_control_chars() {
        assert_eq!(clean_file_name("../../etc/passwd").unwrap(), "passwd");
        assert_eq!(clean_file_name(r"C:\Users\x\foto 1.jpg").unwrap(), "foto 1.jpg");
        assert_eq!(clean_file_name("a\nb\u{0}.txt").unwrap(), "ab.txt");
        assert!(clean_file_name("dir/").is_err());
        assert!(clean_file_name("..").is_err());
    }

    #[test]
    fn content_type_falls_back_to_the_extension() {
        assert_eq!(content_type(Some("image/PNG"), "a.png"), "image/png");
        assert_eq!(
            content_type(Some("application/octet-stream"), "a.pdf"),
            "application/pdf"
        );
        assert_eq!(content_type(None, "a.unknownext"), "application/octet-stream");
        assert_eq!(content_type(Some("not a mime"), "a.txt"), "text/plain");
    }
}
