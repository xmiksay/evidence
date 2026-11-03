use std::collections::HashMap;
use uuid::Uuid;

use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, EntityTrait, PaginatorTrait, QueryFilter, QueryOrder, Set,
};
use serde::{Deserialize, Serialize};

use super::{Ctx, audit, trimmed};
use crate::entity::{device_tag, tag};
use crate::error::{AppError, AppResult};

#[derive(Clone, Serialize)]
pub struct TagRef {
    pub id: Uuid,
    pub name: String,
    pub color: String,
}

impl From<&tag::Model> for TagRef {
    fn from(t: &tag::Model) -> Self {
        Self {
            id: t.id,
            name: t.name.clone(),
            color: t.color.clone(),
        }
    }
}

#[derive(Serialize)]
pub struct TagDto {
    pub id: Uuid,
    pub name: String,
    pub color: String,
    pub device_count: u64,
}

#[derive(Deserialize)]
pub struct TagInput {
    pub name: String,
    #[serde(default = "default_color")]
    pub color: String,
}

fn default_color() -> String {
    "#64748b".into()
}

fn check_color(c: &str) -> AppResult<String> {
    let ok = c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|c| c.is_ascii_hexdigit());
    if ok {
        Ok(c.to_ascii_lowercase())
    } else {
        Err(AppError::field("color", "barva ve tvaru #rrggbb"))
    }
}

pub async fn find<C: ConnectionTrait>(db: &C, ctx: &Ctx, id: Uuid) -> AppResult<tag::Model> {
    tag::Entity::find_by_id(id)
        .filter(tag::Column::NamespaceId.eq(ctx.ns_id()))
        .one(db)
        .await?
        .ok_or_else(|| AppError::not_found("tag"))
}

pub async fn find_by_name(ctx: &Ctx, name: &str) -> AppResult<tag::Model> {
    tag::Entity::find()
        .filter(tag::Column::NamespaceId.eq(ctx.ns_id()))
        .filter(tag::Column::Name.eq(name))
        .one(&ctx.db)
        .await?
        .ok_or_else(|| AppError::NotFound(format!("tag {name} nenalezen")))
}

async fn dto<C: ConnectionTrait>(db: &C, t: tag::Model) -> AppResult<TagDto> {
    let device_count = device_tag::Entity::find()
        .filter(device_tag::Column::TagId.eq(t.id))
        .count(db)
        .await?;
    Ok(TagDto {
        id: t.id,
        name: t.name,
        color: t.color,
        device_count,
    })
}

pub async fn list(ctx: &Ctx) -> AppResult<Vec<TagDto>> {
    let rows = tag::Entity::find()
        .filter(tag::Column::NamespaceId.eq(ctx.ns_id()))
        .order_by_asc(tag::Column::Name)
        .all(&ctx.db)
        .await?;
    let mut out = Vec::with_capacity(rows.len());
    for t in rows {
        out.push(dto(&ctx.db, t).await?);
    }
    Ok(out)
}

pub async fn get(ctx: &Ctx, id: Uuid) -> AppResult<TagDto> {
    dto(&ctx.db, find(&ctx.db, ctx, id).await?).await
}

pub async fn create(ctx: &Ctx, input: TagInput) -> AppResult<TagDto> {
    let m = tag::ActiveModel {
        namespace_id: Set(ctx.ns_id()),
        name: Set(trimmed(&input.name, "name")?),
        color: Set(check_color(&input.color)?),
        created_at: Set(chrono::Utc::now().into()),
        ..Default::default()
    }
    .insert(&ctx.db)
    .await?;
    audit::record(&ctx.db, ctx, "tag", m.id, "create", None, audit::snapshot(&m)).await?;
    dto(&ctx.db, m).await
}

pub async fn update(ctx: &Ctx, id: Uuid, input: TagInput) -> AppResult<TagDto> {
    let before = find(&ctx.db, ctx, id).await?;
    let mut am: tag::ActiveModel = before.clone().into();
    am.name = Set(trimmed(&input.name, "name")?);
    am.color = Set(check_color(&input.color)?);
    let m = am.update(&ctx.db).await?;
    audit::record(
        &ctx.db,
        ctx,
        "tag",
        id,
        "update",
        audit::snapshot(&before),
        audit::snapshot(&m),
    )
    .await?;
    dto(&ctx.db, m).await
}

pub async fn delete(ctx: &Ctx, id: Uuid) -> AppResult<()> {
    let m = find(&ctx.db, ctx, id).await?;
    tag::Entity::delete_by_id(id).exec(&ctx.db).await?;
    audit::record(&ctx.db, ctx, "tag", id, "delete", audit::snapshot(&m), None).await?;
    Ok(())
}

/// Tags of the given devices.
pub async fn of_devices<C: ConnectionTrait>(db: &C, device_ids: &[Uuid]) -> AppResult<HashMap<Uuid, Vec<TagRef>>> {
    if device_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let links = device_tag::Entity::find()
        .filter(device_tag::Column::DeviceId.is_in(device_ids.iter().copied()))
        .all(db)
        .await?;
    let tags: HashMap<Uuid, TagRef> = tag::Entity::find()
        .filter(tag::Column::Id.is_in(links.iter().map(|l| l.tag_id)))
        .all(db)
        .await?
        .iter()
        .map(|t| (t.id, t.into()))
        .collect();
    let mut out: HashMap<Uuid, Vec<TagRef>> = HashMap::new();
    for l in links {
        if let Some(t) = tags.get(&l.tag_id) {
            out.entry(l.device_id).or_default().push(t.clone());
        }
    }
    for v in out.values_mut() {
        v.sort_by(|a, b| a.name.cmp(&b.name));
    }
    Ok(out)
}

/// Replaces the tags of a device (tags must belong to the namespace).
pub async fn set_for_device<C: ConnectionTrait>(db: &C, ctx: &Ctx, device_id: Uuid, tag_ids: &[Uuid]) -> AppResult<()> {
    let mut ids = tag_ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    for &t in &ids {
        find(db, ctx, t)
            .await
            .map_err(|_| AppError::field("tag_ids", format!("tag {t} neexistuje")))?;
    }
    device_tag::Entity::delete_many()
        .filter(device_tag::Column::DeviceId.eq(device_id))
        .exec(db)
        .await?;
    for t in ids {
        device_tag::ActiveModel {
            device_id: Set(device_id),
            tag_id: Set(t),
        }
        .insert(db)
        .await?;
    }
    Ok(())
}
